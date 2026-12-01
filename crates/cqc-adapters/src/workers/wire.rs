use cqc_app::{Diagnostic, Language, ProjectSnapshot};
use serde_json::{Value, json};

use super::{WorkerOptions, is_source};

pub(super) fn analysis_request(
    project: &ProjectSnapshot,
    language: Language,
    options: WorkerOptions<'_>,
) -> Value {
    let snapshot = snapshot(project, language, options);
    match language {
        Language::CSharp => {
            json!({"schemaVersion": "1", "operation": "analyze", "snapshot": snapshot})
        }
        Language::Java | Language::TypeScript => snapshot,
    }
}

pub(super) fn snapshot(
    project: &ProjectSnapshot,
    language: Language,
    options: WorkerOptions<'_>,
) -> Value {
    let restricted = language == Language::TypeScript;
    let include_file = |file: &&String| !restricted || is_source(file, language);
    let mut snapshot = json!({
        "root": project.root.to_string_lossy(),
        "files": project.files.iter().filter(include_file).collect::<Vec<_>>(),
        "selectedFiles": project.selected_files.iter().filter(include_file).collect::<Vec<_>>(),
        "modules": project.modules.iter().filter(|module| !restricted || module.language == language)
            .map(module).collect::<Vec<_>>(),
        "sourceFingerprint": project.source_fingerprint,
        "diagnostics": project.diagnostics.iter().map(diagnostic).collect::<Vec<_>>(),
        "schemaVersion": if options.source_only && language == Language::Java { "3" } else { "2" }
    });
    if options.source_only {
        snapshot["sourceOnly"] = json!(true);
    }
    if options.run_sonar && sonar_applies(project, language) {
        snapshot["runSonar"] = json!(true);
    }
    if let Some(directory) = options.reference_dir {
        snapshot["referenceEvidenceDirectory"] = json!(directory.to_string_lossy());
    }
    snapshot
}

fn sonar_applies(project: &ProjectSnapshot, language: Language) -> bool {
    language != Language::Java
        && project
            .selected_files
            .iter()
            .any(|file| is_source(file, language))
}

fn module(module: &cqc_app::ProjectModule) -> Value {
    json!({
        "language": module.language.as_str(), "path": module.path,
        "integration": module.integration, "supported": module.supported
    })
}

fn diagnostic(diagnostic: &Diagnostic) -> Value {
    let mut value = json!({
        "code": diagnostic.code, "message": diagnostic.message, "file": diagnostic.file,
        "language": diagnostic.language.map(Language::as_str), "scope": diagnostic.scope.as_str()
    });
    if let Some(extension) = &diagnostic.extension {
        value["extension"] = json!(extension);
    }
    value
}
