use cqc_app::report::{ReportArtifact, ReportKind, Row, Section};
use cqc_app::{Diagnostic, DiagnosticScope, ProjectModule, ProjectSnapshot};
use serde_json::{Value, json};

use super::TARGET;

pub(super) fn project(snapshot: ProjectSnapshot, scope: &str) -> (ReportArtifact, Value) {
    let diagnostics: Vec<_> = snapshot.diagnostics.iter().map(diagnostic_json).collect();
    let prerequisites: Vec<_> = snapshot.prerequisites.iter().map(diagnostic_json).collect();
    let (counts, remaining) = super::diagnostics::counts(diagnostics.iter().chain(&prerequisites));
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
        ReportArtifact {
            kind: ReportKind::Inspection,
            raw_json: raw.to_string(),
            rows,
        },
        summary,
    )
}

fn row(section: Section, diagnostic_code: Option<&str>, value: &Value) -> Row {
    let mut row = Row::new(section, value.to_string());
    row.index.diagnostic_code = diagnostic_code.map(str::to_owned);
    row
}

pub(super) fn module_json(module: &ProjectModule) -> Value {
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
