#![forbid(unsafe_code)]

mod analysis_report;
mod diagnostics;
mod inspection;
mod request;
mod wire_report;

use std::sync::Arc;
use std::time::Duration;

use cqc_app::report::{PageRequest, ReportArtifact, ReportPage, ReportStore, Section};
use cqc_app::review::{self, ReviewIo};
use cqc_app::{Discovery, DiscoveryControl, DiscoveryError};
use request::{FIXED_REVIEWS, PageArguments, ReviewJob, ScanArguments, argument, review_arguments};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{ErrorData, ServerHandler, ServiceExt};
use serde_json::{Value, json};

const TARGET: &str = "10 is the desired score.";
const MAX_TOOL_BYTES: usize = 512 * 1024;
const INVALID_PAGE: &str = "Use a supported section and limit between 1 and 200.";
const TIMEOUT: &str =
    "Analysis timed out. No scores were produced; increase timeoutSeconds or reduce scope.";

pub async fn serve_stdio(
    discovery: impl Discovery + Send + Sync + 'static,
    review: impl ReviewIo,
    store: Arc<dyn ReportStore>,
) -> Result<(), Box<dyn std::error::Error>> {
    let server = QualityServer {
        discovery: Arc::new(discovery),
        review: Arc::new(review),
        store,
        tools: load_tools()?,
    };
    server
        .serve(rmcp::transport::stdio())
        .await?
        .waiting()
        .await?;
    Ok(())
}

fn load_tools() -> serde_json::Result<Vec<Tool>> {
    let inspect: Tool = serde_json::from_str(include_str!("../contracts/inspect_project.json"))?;
    let page = serde_json::from_str(include_str!("../contracts/get_report_page.json"))?;
    let mut reviews: Vec<Tool> =
        serde_json::from_str(include_str!("../contracts/review_tools.json"))?;
    let fixed_schema: Arc<rmcp::model::JsonObject> =
        serde_json::from_str(include_str!("../contracts/fixed_review_input.json"))?;
    for review in FIXED_REVIEWS {
        reviews.push(Tool::new(
            review.static_name,
            review.static_description,
            fixed_schema.clone(),
        ));
        reviews.push(Tool::new(
            review.active_name,
            review.active_description,
            fixed_schema.clone(),
        ));
    }
    for tool in &mut reviews {
        tool.output_schema.clone_from(&inspect.output_schema);
    }
    let mut tools = vec![inspect, page];
    tools.append(&mut reviews);
    Ok(tools)
}

#[derive(Clone)]
struct QualityServer {
    discovery: Arc<dyn Discovery + Send + Sync>,
    store: Arc<dyn ReportStore>,
    tools: Vec<Tool>,
    review: Arc<dyn ReviewIo>,
}

impl ServerHandler for QualityServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools.clone()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let response = match request.name.as_ref() {
            "inspect_project" => self.inspect(argument(request)?, context).await,
            "get_report_page" => self.page(argument(request)?).await,
            _ => self.review(review_arguments(request)?, context).await,
        };
        Ok(match response {
            Ok((value, text)) => bounded_result(value, text),
            Err(message) => CallToolResult::error(vec![ContentBlock::text(shortened(message))]),
        }
        .into())
    }
}

impl QualityServer {
    async fn inspect(
        &self,
        arguments: ScanArguments,
        context: RequestContext<RoleServer>,
    ) -> Result<(Value, String), String> {
        let discovery = self.discovery.clone();
        let timeout = arguments.timeout_seconds;
        let request = arguments.into_discovery()?;
        let (report, summary) = run_with_deadline(timeout, context, move |control| {
            let snapshot = discovery.discover_with_control(&request, &control)?;
            Ok(inspection::project(snapshot, request.scope.as_str()))
        })
        .await?;
        self.publish(report, summary).await
    }

    async fn review(
        &self,
        job: ReviewJob,
        context: RequestContext<RoleServer>,
    ) -> Result<(Value, String), String> {
        let discovery = self.discovery.clone();
        let backend = self.review.clone();
        let active_followup = job.active_followup;
        let (request, timeout) = job.into_request()?;
        let (report, summary) = run_with_deadline(timeout, context, move |control| {
            let result = review::review(discovery.as_ref(), backend.as_ref(), &request, &control)?;
            let raw = wire_report::raw_report(&result);
            Ok(analysis_report::project(&raw, active_followup))
        })
        .await?;
        self.publish(report, summary).await
    }

    async fn publish(
        &self,
        report: ReportArtifact,
        mut summary: Value,
    ) -> Result<(Value, String), String> {
        let store = self.store.clone();
        let receipt = tokio::task::spawn_blocking(move || store.publish(report))
            .await
            .map_err(|error| error.to_string())??;
        summary["reportId"] = json!(receipt.id);
        summary["expiresAt"] = json!(receipt.expires_at);
        Ok((
            summary,
            format!(
                "{TARGET} Report {}; use get_report_page for details.",
                receipt.id
            ),
        ))
    }

    async fn page(&self, arguments: PageArguments) -> Result<(Value, String), String> {
        let request = PageRequest {
            report_id: arguments.report_id,
            section: Section::from_name(&arguments.section).ok_or(INVALID_PAGE)?,
            diagnostic_code: arguments.diagnostic_code,
            family: arguments.family,
            entity_id: arguments.entity_id,
            cursor: arguments.cursor,
            limit: usize::try_from(arguments.limit.unwrap_or(50)).map_err(|_| INVALID_PAGE)?,
        };
        let store = self.store.clone();
        let (request, result) = tokio::task::spawn_blocking(move || {
            let page = store.page(&request)?;
            Ok::<_, String>((request, page))
        })
        .await
        .map_err(|error| error.to_string())??;
        Ok((
            page_json(&request, result)?,
            "Report page. Follow nextCursor until null; raw pages reconstruct the complete report."
                .into(),
        ))
    }
}

async fn run_with_deadline<T: Send + 'static>(
    timeout: Option<i64>,
    context: RequestContext<RoleServer>,
    operation: impl FnOnce(DiscoveryControl) -> Result<T, DiscoveryError> + Send + 'static,
) -> Result<T, String> {
    let timeout = timeout.unwrap_or(300);
    if !(1..=3600).contains(&timeout) {
        return Err("Timeout must be between 1 and 3600 seconds.".into());
    }
    let duration = Duration::from_secs(timeout as u64);
    let control = DiscoveryControl::with_timeout(duration);
    let _cancel_on_exit = CancelDiscovery(control.clone());
    let pending = tokio::task::spawn_blocking(move || operation(control));
    tokio::select! {
        result = tokio::time::timeout(duration, pending) => {
            result.map_err(|_| TIMEOUT.to_string())?
                .map_err(|error| error.to_string())?
                .map_err(|error| error.to_string())
        }
        _ = context.ct.cancelled() => Err("Analysis cancelled.".into()),
    }
}

struct CancelDiscovery(DiscoveryControl);

impl Drop for CancelDiscovery {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

fn page_json(request: &PageRequest, result: ReportPage) -> Result<Value, String> {
    let entries = result
        .items
        .iter()
        .map(|item| serde_json::from_str::<Value>(item))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    Ok(json!({
        "reportId": request.report_id,
        "section": request.section.name(),
        "total": result.total,
        "items": entries,
        "nextCursor": result.next_cursor,
        "rawChunk": result.raw_chunk,
        "schemaVersion": "3",
        "message": TARGET,
    }))
}

fn bounded_result(value: Value, text: String) -> CallToolResult {
    let mut result = CallToolResult::success(vec![ContentBlock::text(text)]);
    result.structured_content = Some(value);
    if serde_json::to_vec(&result).is_ok_and(|bytes| bytes.len() <= MAX_TOOL_BYTES) {
        result
    } else {
        CallToolResult::error(vec![ContentBlock::text(
            "Response exceeds the output budget. Retrieve smaller pages or the raw section.",
        )])
    }
}

fn shortened(mut message: String) -> String {
    if let Some((index, _)) = message.char_indices().nth(4096) {
        message.truncate(index);
        message.push_str(" [message shortened]");
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_review_catalog_has_four_tools_with_one_strict_request_shape() {
        let tools = load_tools().unwrap();
        let names = [
            "check_code_quality",
            "check_code_quality_active",
            "check_uncommitted_changes_quality",
            "check_uncommitted_changes_quality_active",
        ];
        let expected = json!({
            "type": "object",
            "properties": {
                "request": {
                    "type": "object",
                    "properties": {
                        "projectRoot": { "type": "string" },
                        "configPath": { "type": ["string", "null"] },
                        "timeoutSeconds": { "type": "integer" },
                    },
                    "required": ["projectRoot"],
                    "additionalProperties": false,
                }
            },
            "required": ["request"],
        });
        for name in names {
            let tool = tools.iter().find(|tool| tool.name == name).unwrap();
            assert_eq!(json!(tool.input_schema), expected, "{name}");
            assert!(tool.output_schema.is_some(), "{name}");
        }
    }

    #[test]
    fn fixed_review_routes_bind_scope_execution_and_followup() {
        let cases = [
            (
                "check_code_quality",
                "repository",
                false,
                Some("check_code_quality_active"),
            ),
            ("check_code_quality_active", "repository", true, None),
            (
                "check_uncommitted_changes_quality",
                "changed",
                false,
                Some("check_uncommitted_changes_quality_active"),
            ),
            (
                "check_uncommitted_changes_quality_active",
                "changed",
                true,
                None,
            ),
        ];
        for (name, scope, execute, active_followup) in cases {
            let call: CallToolRequestParams = serde_json::from_value(json!({
                "name": name,
                "arguments": { "request": { "projectRoot": "/project", "timeoutSeconds": 1200 } },
            }))
            .unwrap();
            let job = review_arguments(call).unwrap();
            assert_eq!(job.active_followup, active_followup, "{name}");
            let (request, timeout) = job.into_request().unwrap();
            assert_eq!(request.discovery.scope.as_str(), scope, "{name}");
            assert_eq!(request.execute, execute, "{name}");
            assert_eq!(timeout, Some(1200), "{name}");

            for legacy_execute in [false, true] {
                let call: CallToolRequestParams = serde_json::from_value(json!({
                    "name": name,
                    "arguments": { "request": { "projectRoot": "/project", "execute": legacy_execute } },
                }))
                .unwrap();
                let Err(error) = review_arguments(call) else {
                    panic!("{name} accepted execute: {legacy_execute}");
                };
                assert!(error.message.contains("unknown field `execute`"), "{name}");
            }
        }
    }
}
