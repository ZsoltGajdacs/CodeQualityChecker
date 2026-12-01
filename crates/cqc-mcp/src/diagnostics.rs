use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::Value;

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DiagnosticCount<'a> {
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

pub(super) fn counts<'a>(
    diagnostics: impl Iterator<Item = &'a Value>,
) -> (Vec<DiagnosticCount<'a>>, usize) {
    let mut groups = BTreeMap::new();
    for diagnostic in diagnostics {
        let Some(code) = diagnostic["code"].as_str() else {
            continue;
        };
        let group = groups.entry(code).or_insert(DiagnosticCount {
            code,
            ..DiagnosticCount::default()
        });
        group.count += 1;
        match diagnostic["scope"].as_str() {
            Some("selected") => group.selected_count += 1,
            Some("context") => group.context_count += 1,
            Some("project") => group.project_wide_count += 1,
            _ => {}
        }
        group.extensions.extend(diagnostic["extension"].as_str());
    }
    let mut ordered: Vec<_> = groups.into_values().collect();
    ordered.sort_by_key(|group| group.selected_count == 0);
    let remaining = ordered.len().saturating_sub(20);
    ordered.truncate(20);
    (ordered, remaining)
}
