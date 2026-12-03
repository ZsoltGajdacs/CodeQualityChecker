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
    pub active_followup: Option<&'static str>,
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

pub(super) struct FixedReview {
    kind: ReviewKind,
    pub static_name: &'static str,
    pub static_description: &'static str,
    pub active_name: &'static str,
    pub active_description: &'static str,
}

pub(super) const FIXED_REVIEWS: [FixedReview; 2] = [
    FixedReview {
        kind: ReviewKind::Project,
        static_name: "check_code_quality",
        static_description: "Run a source-only review of the whole repository using source, static configuration, and local Git history. \
            Runs no project restores, builds, or tests. Returns a report ID, static complexity, duplication and change hotspot summaries, and diagnostics. 10 is the desired score.",
        active_name: "check_code_quality_active",
        active_description: "Review the whole repository. Runs supported project-controlled Maven and .NET restores, builds, and tests in the checkout to collect evidence. \
            Returns a report ID, available complexity, coverage, dependency, duplication, change hotspot and test-quality assessments, and diagnostics for missing evidence. \
            Includes applicable offline C# and TypeScript/React Sonar findings with zero score deduction. 10 is the desired score.",
    },
    FixedReview {
        kind: ReviewKind::Uncommitted,
        static_name: "check_uncommitted_changes_quality",
        static_description: "Run a source-only review of staged, unstaged, and untracked source using current working-tree contents. \
            Score touched code and review new files and rename destinations in full. Runs no project restores, builds, or tests. \
            Returns a report ID, static complexity, duplication and change hotspot summaries, and scoped diagnostics. 10 is the desired score.",
        active_name: "check_uncommitted_changes_quality_active",
        active_description: "Review staged, unstaged, and untracked source using current working-tree contents. \
            Runs supported project-controlled Maven and .NET restores, builds, and tests in the checkout, which may extend beyond the review scope. \
            Returns a report ID, available complexity, coverage, dependency, duplication, change hotspot and test-quality assessments for touched code, and scoped diagnostics for missing evidence. \
            Includes applicable offline C# and TypeScript/React Sonar findings on touched lines with zero score deduction. New files are reviewed in full. 10 is the desired score.",
    },
];

impl FixedReview {
    fn job(&self, fixed: QualityArguments, execute: bool) -> ReviewJob {
        let scope = if self.kind == ReviewKind::Project {
            "repository"
        } else {
            "changed"
        };
        ReviewJob {
            kind: self.kind,
            arguments: ScanArguments {
                project_root: fixed.project_root,
                scope: Some(scope.into()),
                execute,
                config_path: fixed.config_path,
                timeout_seconds: fixed.timeout_seconds,
                ..ScanArguments::default()
            },
            active_followup: (!execute).then_some(self.active_name),
        }
    }
}

pub(super) fn review_arguments(request: CallToolRequestParams) -> Result<ReviewJob, ErrorData> {
    let name = request.name.as_ref();
    if let Some(review) = FIXED_REVIEWS
        .iter()
        .find(|review| name == review.static_name || name == review.active_name)
    {
        let execute = name == review.active_name;
        return Ok(review.job(argument(request)?, execute));
    }

    let kind = match name {
        "check_all" => ReviewKind::All,
        "check_test_quality" => ReviewKind::Tests,
        "check_duplication" => ReviewKind::Duplication,
        "check_dependencies" => ReviewKind::Dependencies,
        "check_hotspots" => ReviewKind::Hotspots,
        _ => {
            return Err(ErrorData::invalid_params(
                format!("Unknown tool {name}."),
                None,
            ));
        }
    };
    let arguments = if kind == ReviewKind::Hotspots {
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
    } else {
        argument(request)?
    };
    Ok(ReviewJob {
        kind,
        arguments,
        active_followup: None,
    })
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
