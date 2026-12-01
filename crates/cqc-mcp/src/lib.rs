#![forbid(unsafe_code)]

mod inspection;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use cqc_app::report::{PageRequest, ReportPage, ReportStore, Section};
use cqc_app::{Discovery, DiscoveryControl, DiscoveryRequest, Scope};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{ErrorData, ServerHandler, ServiceExt};
use serde::Deserialize;
use serde_json::{Value, json};

const TARGET: &str = "10 is the desired score.";
const MAX_TOOL_BYTES: usize = 512 * 1024;
const INVALID_PAGE: &str = "Use a supported section and limit between 1 and 200.";
const TIMEOUT: &str =
    "Analysis timed out. No scores were produced; increase timeoutSeconds or reduce scope.";

pub async fn serve_stdio(
    discovery: impl Discovery + Send + Sync + 'static,
    store: Arc<dyn ReportStore>,
) -> Result<(), Box<dyn std::error::Error>> {
    let tools = [
        serde_json::from_str(include_str!("../contracts/inspect_project.json"))?,
        serde_json::from_str(include_str!("../contracts/get_report_page.json"))?,
    ];
    let server = InspectionServer {
        discovery: Arc::new(discovery),
        store,
        tools,
    };
    server
        .serve(rmcp::transport::stdio())
        .await?
        .waiting()
        .await?;
    Ok(())
}

#[derive(Clone)]
struct InspectionServer {
    discovery: Arc<dyn Discovery + Send + Sync>,
    store: Arc<dyn ReportStore>,
    tools: [Tool; 2],
}

impl ServerHandler for InspectionServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools.to_vec()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let response = match request.name.as_ref() {
            "inspect_project" => self.inspect(argument(request)?, context).await,
            "get_report_page" => self.page(argument(request)?).await,
            name => {
                return Err(ErrorData::invalid_params(
                    format!("Unknown tool {name}."),
                    None,
                ));
            }
        };
        Ok(match response {
            Ok((value, text)) => bounded_result(value, text),
            Err(message) => CallToolResult::error(vec![ContentBlock::text(shortened(message))]),
        }
        .into())
    }
}

impl InspectionServer {
    async fn inspect(
        &self,
        request: InspectArguments,
        context: RequestContext<RoleServer>,
    ) -> Result<(Value, String), String> {
        let timeout = request.timeout_seconds.unwrap_or(300);
        if !(1..=3600).contains(&timeout) {
            return Err("Timeout must be between 1 and 3600 seconds.".into());
        }
        let scope_name = request.scope.as_deref().unwrap_or("repository");
        let scope = match scope_name {
            "repository" => Scope::Repository,
            "changed" => Scope::Changed {
                git_base: request.git_base,
            },
            "paths" => Scope::Paths(request.paths.unwrap_or_default()),
            _ => return Err("Scope must be repository, paths, or changed.".into()),
        };
        let request = DiscoveryRequest {
            root: request.project_root,
            scope,
            config_path: request.config_path,
        };
        let discovery = self.discovery.clone();
        let control = DiscoveryControl::with_timeout(Duration::from_secs(timeout));
        let _cancel_on_exit = CancelDiscovery(control.clone());
        let pending = tokio::task::spawn_blocking(move || {
            discovery.discover_with_control(&request, &control)
        });
        let snapshot = tokio::select! {
            result = tokio::time::timeout(Duration::from_secs(timeout), pending) => {
                result.map_err(|_| TIMEOUT.to_string())?
                    .map_err(|error| error.to_string())?
                    .map_err(|error| error.to_string())?
            }
            _ = context.ct.cancelled() => return Err("Inspection cancelled.".into()),
        };
        let store = self.store.clone();
        let (report, mut summary) = inspection::project(snapshot, scope_name);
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

fn argument<T: for<'de> Deserialize<'de>>(params: CallToolRequestParams) -> Result<T, ErrorData> {
    let request = params
        .arguments
        .and_then(|mut args| args.remove("request"))
        .ok_or_else(|| ErrorData::invalid_params("The request argument is required.", None))?;
    serde_json::from_value(request)
        .map_err(|error| ErrorData::invalid_params(error.to_string(), None))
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InspectArguments {
    project_root: PathBuf,
    scope: Option<String>,
    paths: Option<Vec<PathBuf>>,
    git_base: Option<String>,
    config_path: Option<PathBuf>,
    timeout_seconds: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageArguments {
    report_id: String,
    section: String,
    diagnostic_code: Option<String>,
    family: Option<String>,
    entity_id: Option<String>,
    cursor: Option<String>,
    limit: Option<i64>,
}
