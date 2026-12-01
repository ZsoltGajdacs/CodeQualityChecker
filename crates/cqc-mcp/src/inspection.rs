use std::collections::{BTreeMap, BTreeSet};

use cqc_app::report::{InspectionReport, Row, Section};
use cqc_app::{Diagnostic, DiagnosticScope, ProjectModule, ProjectSnapshot};
use serde::Serialize;
use serde_json::{Value, json};

use super::TARGET;

pub(super) fn project(snapshot: ProjectSnapshot, scope: &str) -> (InspectionReport, Value) {
    let (counts, remaining) = counts(snapshot.diagnostics.iter().chain(&snapshot.prerequisites));
    let diagnostics: Vec<_> = snapshot.diagnostics.iter().map(diagnostic_json).collect();
    let prerequisites: Vec<_> = snapshot.prerequisites.iter().map(diagnostic_json).collect();
    let modules: Vec<_> = snapshot.modules.iter().map(module_json).collect();
    let summary = json!({
        "sourceFingerprint": snapshot.source_fingerprint,
        "configurationFingerprint": null,
        "scope": scope,
        "fileCount": snapshot.selected_files.len(),
        "moduleCount": modules.len(),
        "families": [],
        "diagnostics": counts,
        "remainingDiagnosticGroups": remaining,
        "kind": "inspection",
        "schemaVersion": "3",
        "message": TARGET,
    });

    let mut rows = Vec::new();
    rows.extend(
        snapshot
            .selected_files
            .iter()
            .map(|file| row(Section::Files, None, &json!(file))),
    );
    rows.extend(
        modules
            .iter()
            .map(|module| row(Section::Modules, None, module)),
    );
    let mut diagnostic_rows: Vec<_> = snapshot.diagnostics.iter().zip(&diagnostics).collect();
    diagnostic_rows.sort_by_key(|(diagnostic, _)| diagnostic.scope != DiagnosticScope::Selected);
    rows.extend(
        diagnostic_rows
            .into_iter()
            .map(|(diagnostic, value)| row(Section::Diagnostics, Some(diagnostic.code), value)),
    );
    rows.extend(
        snapshot
            .prerequisites
            .iter()
            .zip(&prerequisites)
            .map(|(diagnostic, value)| row(Section::Prerequisites, Some(diagnostic.code), value)),
    );

    let raw = json!({
        "schemaVersion": "2",
        "message": TARGET,
        "project": {
            "root": snapshot.root,
            "files": snapshot.files,
            "selectedFiles": snapshot.selected_files,
            "modules": modules,
            "sourceFingerprint": snapshot.source_fingerprint,
            "diagnostics": diagnostics,
            "schemaVersion": "2",
        },
        "prerequisites": prerequisites,
    });
    (
        InspectionReport {
            raw_json: raw.to_string(),
            rows,
        },
        summary,
    )
}

fn row(section: Section, diagnostic_code: Option<&'static str>, value: &Value) -> Row {
    Row {
        section,
        diagnostic_code,
        json: value.to_string(),
    }
}

fn module_json(module: &ProjectModule) -> Value {
    json!({
        "language": module.language.as_str(),
        "path": module.path,
        "integration": module.integration,
        "supported": module.supported,
    })
}

fn diagnostic_json(diagnostic: &Diagnostic) -> Value {
    let mut value = json!({
        "code": diagnostic.code,
        "message": diagnostic.message,
        "file": diagnostic.file,
        "language": diagnostic.language.map(|language| language.as_str()),
        "location": null,
        "construct": null,
        "scope": diagnostic.scope.as_str(),
    });
    if let Some(extension) = &diagnostic.extension {
        value["extension"] = json!(extension);
    }
    value
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticCount<'a> {
    code: &'a str,
    count: usize,
    #[serde(skip_serializing_if = "is_zero")]
    selected_count: usize,
    #[serde(skip_serializing_if = "is_zero")]
    context_count: usize,
    #[serde(skip_serializing_if = "is_zero")]
    project_wide_count: usize,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    extensions: BTreeSet<&'a str>,
}

fn is_zero(number: &usize) -> bool {
    *number == 0
}

fn counts<'a>(
    diagnostics: impl Iterator<Item = &'a Diagnostic>,
) -> (Vec<DiagnosticCount<'a>>, usize) {
    let mut groups = BTreeMap::new();
    for diagnostic in diagnostics {
        let group = groups.entry(diagnostic.code).or_insert(DiagnosticCount {
            code: diagnostic.code,
            ..DiagnosticCount::default()
        });
        group.count += 1;
        match diagnostic.scope {
            DiagnosticScope::Selected => group.selected_count += 1,
            DiagnosticScope::Context => group.context_count += 1,
            DiagnosticScope::Project => group.project_wide_count += 1,
        }
        group.extensions.extend(diagnostic.extension.as_deref());
    }
    let mut ordered: Vec<_> = groups.into_values().collect();
    ordered.sort_by_key(|group| group.selected_count == 0);
    let remaining = ordered.len().saturating_sub(20);
    ordered.truncate(20);
    (ordered, remaining)
}
