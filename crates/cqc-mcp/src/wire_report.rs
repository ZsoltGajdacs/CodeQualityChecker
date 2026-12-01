use cqc_app::review::{
    AssessmentResult, Diagnostic, EntityScore, EvidenceMode, FamilyResult, Finding, Location,
    ReviewOutput,
};
use serde::Serialize;
use serde_json::{Value, json};

use super::{TARGET, inspection::module_json};

pub(super) fn raw_report(output: &ReviewOutput) -> Value {
    let source_only = output.mode == EvidenceMode::SourceOnly;
    let mut report = json!({
        "schemaVersion": "2",
        "rulesetVersion": "3",
        "message": TARGET,
        "sourceFingerprint": output.snapshot.source_fingerprint,
        "configurationFingerprint": output.configuration_fingerprint,
        "scope": output.scope,
        "analyzedFiles": output.snapshot.selected_files,
        "modules": output.snapshot.modules.iter().map(module_json).collect::<Vec<_>>(),
        "results": output.families.iter().map(|family| family_json(family, source_only)).collect::<Vec<_>>(),
        "diagnostics": diagnostic_list(&output.diagnostics, source_only),
    });
    if let Some(window) = &output.history {
        report["hotspotHistory"] = json!({"head": window.head, "fromUtc": window.from_utc, "throughUtc": window.through_utc});
    }
    if source_only {
        report["sourceOnly"] = json!(true);
    }
    report
}

fn family_json(family: &FamilyResult, source_only: bool) -> Value {
    let mut value = json!({
        "family": family.family,
        "status": family.status,
        "entities": family.entities.iter().map(|item| entity_json(item, source_only)).collect::<Vec<_>>(),
        "findings": family.findings.iter().map(finding_json).collect::<Vec<_>>(),
        "diagnostics": diagnostic_list(&family.diagnostics, source_only),
        "scoredFileCount": family.scored_file_count,
        "unscoredFileCount": family.unscored_file_count,
    });
    omit_nulls(&mut value, source_only);
    value
}

fn entity_json(entity: &EntityScore, source_only: bool) -> Value {
    let mut value = json!({
        "entityId": entity.entity_id,
        "kind": entity.kind,
        "file": entity.file,
        "status": entity.status,
        "score": entity.score,
        "findingIds": entity.finding_ids,
        "metrics": entity.metrics,
        "blockers": entity.blockers,
        "staticComplexity": entity.static_complexity.as_ref().map(|item| assessment_json(item, source_only)),
    });
    omit_assessment_defaults(&mut value, source_only);
    value
}

fn assessment_json(assessment: &AssessmentResult, source_only: bool) -> Value {
    let mut value = json!({
        "status": assessment.status,
        "score": assessment.score,
        "findingIds": assessment.finding_ids,
        "blockers": assessment.blockers,
    });
    omit_assessment_defaults(&mut value, source_only);
    value
}

fn omit_assessment_defaults(value: &mut Value, source_only: bool) {
    omit_nulls(value, source_only);
    if source_only && value["blockers"].as_array().is_some_and(Vec::is_empty) {
        value
            .as_object_mut()
            .expect("assessment object")
            .remove("blockers");
    }
}

fn finding_json(finding: &Finding) -> Value {
    let mut value = json!({
        "id": finding.id, "rule": finding.rule, "message": finding.message, "advice": finding.advice,
        "entityIds": finding.entity_ids, "locations": finding.locations.iter().map(WireLocation::from).collect::<Vec<_>>(),
        "deduction": finding.deduction, "severity": finding.severity, "startColumn": finding.start_column,
        "endColumn": finding.end_column,
    });
    omit_nulls(&mut value, true);
    value
}

fn diagnostic_list(diagnostics: &[Diagnostic], source_only: bool) -> Vec<Value> {
    diagnostics.iter().map(|diagnostic| {
        let mut item = json!({
            "code": diagnostic.code, "message": diagnostic.message, "file": diagnostic.file,
            "language": diagnostic.language, "location": diagnostic.location.as_ref().map(WireLocation::from),
            "construct": diagnostic.construct, "scope": diagnostic.scope,
        });
        if let Some(extension) = &diagnostic.extension { item["extension"] = json!(extension); }
        omit_nulls(&mut item, source_only);
        item
    }).collect()
}

fn omit_nulls(value: &mut Value, omit: bool) {
    if omit {
        value
            .as_object_mut()
            .expect("report object")
            .retain(|_, value| !value.is_null());
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WireLocation<'a> {
    file: &'a str,
    start_line: i32,
    end_line: i32,
}

impl<'a> From<&'a Location> for WireLocation<'a> {
    fn from(item: &'a Location) -> Self {
        Self {
            file: &item.file,
            start_line: item.start_line,
            end_line: item.end_line,
        }
    }
}
