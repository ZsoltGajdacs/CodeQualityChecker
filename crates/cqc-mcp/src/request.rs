use std::path::PathBuf;

use cqc_app::review::{ReviewKind, ReviewRequest};
use cqc_app::{DiscoveryRequest, Scope};
use rmcp::ErrorData;
use rmcp::model::CallToolRequestParams;
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ScanArguments {
    project_root: PathBuf,
    scope: Option<String>,
    paths: Option<Vec<PathBuf>>,
    git_base: Option<String>,
    config_path: Option<PathBuf>,
    pub timeout_seconds: Option<i64>,
    #[serde(default)]
    execute: bool,
    report_path: Option<PathBuf>,
}

impl ScanArguments {
    pub fn into_discovery(self) -> Result<DiscoveryRequest, String> {
        let scope = match self.scope.as_deref().unwrap_or("repository") {
            "repository" => Scope::Repository,
            "changed" => Scope::Changed {
                git_base: self.git_base,
            },
            "paths" => Scope::Paths(self.paths.unwrap_or_default()),
            _ => return Err("Scope must be repository, paths, or changed.".into()),
        };
        Ok(DiscoveryRequest {
            root: self.project_root,
            scope,
            config_path: self.config_path,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct QualityArguments {
    project_root: PathBuf,
    #[serde(default)]
    execute: bool,
    config_path: Option<PathBuf>,
    timeout_seconds: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HotspotArguments {
    project_root: PathBuf,
    scope: Option<String>,
    paths: Option<Vec<PathBuf>>,
    git_base: Option<String>,
    config_path: Option<PathBuf>,
    timeout_seconds: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PageArguments {
    pub report_id: String,
    pub section: String,
    pub diagnostic_code: Option<String>,
    pub family: Option<String>,
    pub entity_id: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

pub(super) struct ReviewJob {
    kind: ReviewKind,
    arguments: ScanArguments,
}

impl ReviewJob {
    pub fn into_request(mut self) -> Result<(ReviewRequest, Option<i64>), String> {
        let args = &mut self.arguments;
        let report_path = args.report_path.take();
        let (execute, timeout_seconds) = (args.execute, args.timeout_seconds);
        let discovery = self.arguments.into_discovery()?;
        Ok((
            ReviewRequest {
                discovery,
                kind: self.kind,
                execute,
                report_path,
            },
            timeout_seconds,
        ))
    }
}

pub(super) fn review_kind(name: &str) -> Option<ReviewKind> {
    Some(match name {
        "check_code_quality" => ReviewKind::Project,
        "check_uncommitted_changes_quality" => ReviewKind::Uncommitted,
        "check_all" => ReviewKind::All,
        "check_test_quality" => ReviewKind::Tests,
        "check_duplication" => ReviewKind::Duplication,
        "check_dependencies" => ReviewKind::Dependencies,
        "check_hotspots" => ReviewKind::Hotspots,
        _ => return None,
    })
}

pub(super) fn review_arguments(
    request: CallToolRequestParams,
    kind: ReviewKind,
) -> Result<ReviewJob, ErrorData> {
    let arguments = match kind {
        ReviewKind::Project | ReviewKind::Uncommitted => {
            let fixed: QualityArguments = argument(request)?;
            let scope = if kind == ReviewKind::Project {
                "repository"
            } else {
                "changed"
            };
            ScanArguments {
                project_root: fixed.project_root,
                scope: Some(scope.into()),
                execute: fixed.execute,
                config_path: fixed.config_path,
                timeout_seconds: fixed.timeout_seconds,
                ..ScanArguments::default()
            }
        }
        ReviewKind::Hotspots => {
            let hotspot: HotspotArguments = argument(request)?;
            ScanArguments {
                project_root: hotspot.project_root,
                scope: hotspot.scope,
                paths: hotspot.paths,
                git_base: hotspot.git_base,
                config_path: hotspot.config_path,
                timeout_seconds: hotspot.timeout_seconds,
                ..ScanArguments::default()
            }
        }
        _ => argument(request)?,
    };
    Ok(ReviewJob { kind, arguments })
}

pub(super) fn argument<T: for<'de> Deserialize<'de>>(
    params: CallToolRequestParams,
) -> Result<T, ErrorData> {
    let request = params
        .arguments
        .and_then(|mut args| args.remove("request"))
        .ok_or_else(|| ErrorData::invalid_params("The request argument is required.", None))?;
    serde_json::from_value(request)
        .map_err(|error| ErrorData::invalid_params(error.to_string(), None))
}
