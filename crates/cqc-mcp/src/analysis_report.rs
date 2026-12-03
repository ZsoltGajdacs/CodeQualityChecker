use std::collections::{BTreeMap, BTreeSet};

use cqc_app::report::{ReportArtifact, ReportKind, Row, Section};
use serde_json::{Value, json};

use super::{TARGET, diagnostics};

pub(super) fn project(raw: &Value, active_followup: Option<&str>) -> (ReportArtifact, Value) {
    let source_only = raw["sourceOnly"].as_bool().unwrap_or(false);
    let diagnostics = report_diagnostics(raw);
    let (counts, remaining) = diagnostics::counts(diagnostics.iter().map(|(_, item)| *item));
    let families = items(&raw["results"]);
    let mut summary = json!({
        "sourceFingerprint": raw["sourceFingerprint"],
        "configurationFingerprint": raw["configurationFingerprint"],
        "scope": raw["scope"],
        "fileCount": items(&raw["analyzedFiles"]).len(),
        "moduleCount": items(&raw["modules"]).len(),
        "families": families.iter().map(|family| family_summary(family, source_only)).collect::<Vec<_>>(),
        "diagnostics": counts,
        "remainingDiagnosticGroups": remaining,
        "kind": "analysis",
        "schemaVersion": "3",
        "message": TARGET,
    });
    if let Some(history) = raw.get("hotspotHistory") {
        summary["hotspotHistory"] = history.clone();
    }
    if let Some(tool) = active_followup {
        summary["analysisNote"] =
            json!(format!("Running `{tool}` may reveal additional findings."));
    }

    let mut rows = Vec::new();
    add_rows(&mut rows, Section::Files, items(&raw["analyzedFiles"]));
    add_rows(&mut rows, Section::Modules, items(&raw["modules"]));
    for (family, item) in diagnostics {
        rows.push(diagnostic_row(family, item, source_only));
    }
    for family in families {
        add_family_rows(&mut rows, family, source_only);
    }
    let kind = ReportKind::Analysis {
        families: families
            .iter()
            .map(|family| name(family, "family").to_owned())
            .collect(),
    };
    (
        ReportArtifact {
            kind,
            raw_json: raw.to_string(),
            rows,
        },
        summary,
    )
}

fn report_diagnostics(raw: &Value) -> Vec<(Option<&str>, &Value)> {
    let mut diagnostics: Vec<_> = items(&raw["diagnostics"])
        .iter()
        .map(|value| (None, value))
        .collect();
    for family in items(&raw["results"]) {
        let family_name = Some(name(family, "family"));
        diagnostics.extend(
            items(&family["diagnostics"])
                .iter()
                .map(|value| (family_name, value)),
        );
    }
    diagnostics.sort_by_key(|(_, value)| value["scope"] != "selected");
    diagnostics
}

fn diagnostic_row(family: Option<&str>, value: &Value, source_only: bool) -> Row {
    let projected = if let Some(family) = family {
        let mut projected = value.clone();
        projected["family"] = json!(family);
        if !source_only && projected.get("extension").is_none() {
            projected["extension"] = Value::Null;
        }
        projected
    } else {
        value.clone()
    };
    let mut row = Row::new(Section::Diagnostics, projected.to_string());
    row.index.family = family.map(str::to_owned);
    row.index.diagnostic_code = value["code"].as_str().map(str::to_owned);
    row
}

fn family_summary(family: &Value, source_only: bool) -> Value {
    let family_name = name(family, "family");
    let entities = items(&family["entities"]);
    let static_only = source_only && family_name == "code";
    let mut summary = json!({
        "family": family_name,
        "status": family["status"],
        "entityCount": entities.len(),
        "findingCount": items(&family["findings"]).len(),
        "entityStatusCounts": status_counts(entities, static_only),
        "staticComplexityScores": distribution(entities.iter()
            .filter_map(|entity| entity.get("staticComplexity"))
            .filter(|details| !details.is_null()).map(|details| &details["score"])),
    });
    if !static_only && family_name != "sonar" {
        summary["scores"] = distribution(entities.iter().map(|entity| &entity["score"]));
    }
    for field in ["scoredFileCount", "unscoredFileCount"] {
        if let Some(count) = family.get(field).filter(|count| !count.is_null()) {
            summary[field] = count.clone();
        }
    }
    summary
}

fn status_counts(entities: &[Value], static_only: bool) -> Value {
    let (mut scored, mut not_applicable) = (0, 0);
    for entity in entities {
        let static_details = &entity["staticComplexity"];
        let score = if static_only {
            &static_details["score"]
        } else {
            &entity["score"]
        };
        let status = if static_only {
            static_details["status"]
                .as_str()
                .or_else(|| entity["status"].as_str())
        } else {
            entity["status"].as_str()
        };
        if !score.is_null() {
            scored += 1;
        } else if status == Some("notApplicable") {
            not_applicable += 1;
        }
    }
    json!({ "scored": scored, "incomplete": entities.len() - scored - not_applicable, "notApplicable": not_applicable })
}

fn distribution<'a>(scores: impl Iterator<Item = &'a Value>) -> Value {
    let mut scores: Vec<_> = scores.map(Value::as_f64).collect();
    scores.sort_by(|left, right| match (left, right) {
        (Some(left), Some(right)) => left.total_cmp(right),
        _ => left.is_some().cmp(&right.is_some()),
    });
    let groups: Vec<_> = scores
        .chunk_by(|left, right| left == right)
        .map(|group| json!({"score": group[0], "count": group.len()}))
        .collect();
    json!(groups)
}

fn add_rows(rows: &mut Vec<Row>, section: Section, values: &[Value]) {
    rows.extend(
        values
            .iter()
            .map(|item| Row::new(section, item.to_string())),
    );
}

fn add_family_rows(rows: &mut Vec<Row>, family: &Value, source_only: bool) {
    let family_name = name(family, "family");
    let entities = items(&family["entities"]);
    let references = finding_references(entities);
    for finding in items(&family["findings"]) {
        let mut item = finding.clone();
        item["family"] = json!(family_name);
        let mut owners: BTreeSet<_> = items(&finding["entityIds"])
            .iter()
            .filter_map(Value::as_str)
            .collect();
        if let Some(linked) = references.get(name(finding, "id")) {
            owners.extend(linked);
        }
        rows.push(family_row(Section::Findings, family_name, owners, &item));
    }
    for entity in entities {
        add_entity_rows(rows, family_name, entity, source_only);
    }
}

fn finding_references(entities: &[Value]) -> BTreeMap<&str, Vec<&str>> {
    let mut references = BTreeMap::<_, Vec<_>>::new();
    for entity in entities {
        for finding in finding_ids(entity) {
            references
                .entry(finding)
                .or_default()
                .push(name(entity, "entityId"));
        }
    }
    references
}

fn finding_ids(entity: &Value) -> BTreeSet<&str> {
    items(&entity["findingIds"])
        .iter()
        .chain(items(&entity["staticComplexity"]["findingIds"]))
        .filter_map(Value::as_str)
        .collect()
}

fn add_entity_rows(rows: &mut Vec<Row>, family: &str, entity: &Value, source_only: bool) {
    let id = name(entity, "entityId");
    let metrics = entity["metrics"].as_object();
    let mut item = json!({
        "family": family, "entityId": id, "kind": entity["kind"], "file": entity["file"],
        "status": entity["status"], "score": entity["score"], "blockers": entity["blockers"],
        "staticComplexity": entity["staticComplexity"], "findingCount": finding_ids(entity).len(),
        "metricCount": metrics.map_or(0, |metrics| metrics.len()),
    });
    if source_only {
        item.as_object_mut()
            .expect("entity object")
            .retain(|key, value| {
                !(value.is_null() || key == "blockers" && items(value).is_empty())
            });
    }
    rows.push(family_row(Section::Entities, family, [id], &item));
    if let Some(metrics) = metrics {
        let mut names: Vec<_> = metrics.keys().collect();
        names.sort_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));
        for name in names {
            let mut metric = json!({"family": family, "entityId": id, "name": name});
            if !source_only || !metrics[name].is_null() {
                metric["value"] = metrics[name].clone();
            }
            rows.push(family_row(Section::Metrics, family, [id], &metric));
        }
    }
}

fn family_row<'a>(
    section: Section,
    family: &str,
    entities: impl IntoIterator<Item = &'a str>,
    value: &Value,
) -> Row {
    let mut row = Row::new(section, value.to_string());
    row.index.family = Some(family.to_owned());
    row.index.entities = entities.into_iter().map(str::to_owned).collect();
    row
}

fn items(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn name<'a>(value: &'a Value, field: &str) -> &'a str {
    value[field].as_str().expect("typed analysis report name")
}
