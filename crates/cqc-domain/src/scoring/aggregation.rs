mod findings;
mod selection;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::{
    AssessmentResult, Diagnostic, EntityScore, FamilyResult, Finding, Location, Metrics, SyntaxGap,
    TypeFact,
};

use self::{findings::Findings, selection::Selection};
use super::{Context, LocatedFinding, locations, ordinal, sorted_strings};

type PrimaryScore<'a> = &'a dyn Fn(&[&str]) -> f64;

pub(super) struct Family<'a> {
    pub name: &'static str,
    pub types: Vec<&'a TypeFact>,
    pub findings: Vec<LocatedFinding<'a>>,
    pub diagnostics: Vec<Diagnostic>,
    pub contributions: Vec<Contribution<'a>>,
    pub incomplete: bool,
    pub trim_locations: bool,
    pub static_only_ids: BTreeSet<String>,
    pub include_touched_declaration: &'a dyn Fn(&TypeFact) -> bool,
    pub includes_syntax_gap: &'a dyn Fn(&SyntaxGap) -> bool,
    pub calculate_primary_score: Option<PrimaryScore<'a>>,
    pub aggregate: &'a dyn Fn(&SelectedEvidence<'_>) -> Evidence,
}

impl<'a> Family<'a> {
    pub fn new(name: &'static str, types: Vec<&'a TypeFact>) -> Self {
        Self {
            name,
            types,
            findings: Vec::new(),
            diagnostics: Vec::new(),
            contributions: Vec::new(),
            incomplete: false,
            trim_locations: false,
            static_only_ids: BTreeSet::new(),
            include_touched_declaration: &|_| false,
            includes_syntax_gap: &|_| true,
            calculate_primary_score: None,
            aggregate: &|selected| selected.base(true, false),
        }
    }
}

pub(super) struct Contribution<'a> {
    pub type_id: &'a str,
    pub location: &'a Location,
    pub primary: bool,
    pub static_for: bool,
    pub blockers: Vec<&'static str>,
    pub static_blockers: Vec<&'static str>,
    pub metrics: Metrics,
    pub duplicate: Option<bool>,
}

impl<'a> Contribution<'a> {
    pub fn new(type_id: &'a str, location: &'a Location) -> Self {
        Self {
            type_id,
            location,
            primary: true,
            static_for: false,
            blockers: Vec::new(),
            static_blockers: Vec::new(),
            metrics: BTreeMap::new(),
            duplicate: None,
        }
    }
}

pub(super) struct Evidence {
    pub primary: bool,
    pub static_for: bool,
    pub blockers: Vec<String>,
    pub static_blockers: Vec<String>,
    pub metrics: Metrics,
}

pub(super) struct SelectedEvidence<'a> {
    pub type_id: &'a str,
    pub declarations: Vec<&'a TypeFact>,
    pub contributions: Vec<&'a Contribution<'a>>,
    pub findings: Vec<&'a Finding>,
    pub touched: bool,
}

impl SelectedEvidence<'_> {
    pub fn base(&self, primary: bool, static_for: bool) -> Evidence {
        let mut metrics = BTreeMap::new();
        for entry in &self.contributions {
            for (key, &value) in &entry.metrics {
                if self.touched {
                    metrics.entry(key.clone()).or_insert(value);
                } else {
                    metrics.insert(key.clone(), value);
                }
            }
        }
        let blockers = self
            .contributions
            .iter()
            .filter(|entry| entry.primary)
            .flat_map(|entry| entry.blockers.iter().map(|value| (*value).into()))
            .collect();
        let static_blockers = self
            .contributions
            .iter()
            .filter(|entry| entry.static_for)
            .flat_map(|entry| entry.static_blockers.iter().map(|value| (*value).into()))
            .collect();
        Evidence {
            primary,
            static_for,
            blockers,
            static_blockers,
            metrics,
        }
    }
}

pub(super) fn finish(context: &Context<'_>, family: Family<'_>) -> FamilyResult {
    if context.interrupted() {
        return FamilyResult::default();
    }
    let selection = Selection::new(context, &family);
    let findings = Findings::new(context, &family);
    let visible: BTreeSet<_> = selection
        .types
        .iter()
        .filter(|(_, files)| files.iter().any(|file| context.selected.contains(file)))
        .map(|(&type_id, _)| type_id)
        .collect();
    let entities = project_entities(context, &family, &selection, &findings, &visible);
    let findings = order_findings(findings, &visible);
    let (diagnostics, analysis_incomplete) = diagnostics(context, &family, &selection);
    let incomplete = analysis_incomplete
        || family.incomplete
        || entities.iter().any(|entity| entity.status == "incomplete");
    let status = if incomplete {
        "incomplete"
    } else if entities.is_empty() {
        "notApplicable"
    } else {
        "complete"
    };
    FamilyResult {
        family: family.name.into(),
        status: status.into(),
        entities,
        findings,
        diagnostics,
        ..FamilyResult::default()
    }
}

fn project_entities(
    context: &Context<'_>,
    family: &Family<'_>,
    selection: &Selection<'_>,
    findings: &Findings<'_>,
    visible: &BTreeSet<&str>,
) -> Vec<EntityScore> {
    let mut entities = Vec::new();
    let touched = context.input.changed.is_some();
    for &type_id in visible {
        if context.interrupted() {
            return Vec::new();
        }
        let file = selection.types[type_id]
            .iter()
            .min_by(|left, right| ordinal(left, right))
            .expect("declaration file");
        let selected = selection.selected(type_id, None, findings.for_type(type_id, None), touched);
        entities.push(entity(family, file, type_id.into(), "class", &[selected]));
    }
    for (&file, type_ids) in &selection.files {
        if context.interrupted() {
            return Vec::new();
        }
        if context.selected.contains(file) {
            let selected: Vec<_> = type_ids
                .iter()
                .map(|type_id| {
                    selection.selected(
                        type_id,
                        Some(file),
                        findings.for_type(type_id, Some(file)),
                        touched,
                    )
                })
                .collect();
            entities.push(entity(
                family,
                file,
                format!("file:{file}"),
                "file",
                &selected,
            ));
        }
    }
    entities.sort_by(|left, right| {
        ordinal(&left.file, &right.file)
            .then_with(|| ordinal(&left.kind, &right.kind))
            .then_with(|| ordinal(&left.entity_id, &right.entity_id))
    });
    entities
}

fn order_findings(findings: Findings<'_>, visible: &BTreeSet<&str>) -> Vec<Finding> {
    let mut findings: Vec<_> = findings
        .entries
        .into_iter()
        .filter(|entry| {
            entry
                .finding
                .entity_ids
                .iter()
                .any(|id| visible.contains(id.as_str()))
        })
        .map(|entry| entry.finding)
        .collect();
    findings.sort_by(|left, right| {
        let left_location = left.locations.first();
        let right_location = right.locations.first();
        optional_ordinal(
            left_location.map(|location| location.file.as_str()),
            right_location.map(|location| location.file.as_str()),
        )
        .then_with(|| {
            left_location
                .map(|location| location.start_line)
                .cmp(&right_location.map(|location| location.start_line))
        })
        .then_with(|| ordinal(&left.id, &right.id))
    });

    findings
}

fn diagnostics(
    context: &Context<'_>,
    family: &Family<'_>,
    selection: &Selection<'_>,
) -> (Vec<Diagnostic>, bool) {
    let mut diagnostics = family.diagnostics.clone();
    let mut incomplete = false;
    if !context.input.source_only {
        let failures: Vec<_> = context
            .input
            .facts
            .diagnostics
            .iter()
            .filter(|item| item.code == "analyzer_failed")
            .cloned()
            .collect();
        let missing_syntax = context.input.facts.syntax_gaps.iter().any(|gap| {
            context.selected.contains(gap.file.as_str())
                && (gap.unknown_entities || selection.files.contains_key(gap.file.as_str()))
                && (family.includes_syntax_gap)(gap)
        });
        incomplete |= missing_syntax || !failures.is_empty();
        for failure in failures {
            if !diagnostics.contains(&failure) {
                diagnostics.push(failure);
            }
        }
        diagnostics.sort_by(|left, right| {
            optional_ordinal(left.file.as_deref(), right.file.as_deref())
                .then_with(|| ordinal(&left.code, &right.code))
                .then_with(|| ordinal(&left.message, &right.message))
        });
    }
    (diagnostics, incomplete)
}

fn optional_ordinal(left: Option<&str>, right: Option<&str>) -> core::cmp::Ordering {
    match (left, right) {
        (Some(left), Some(right)) => ordinal(left, right),
        _ => left.is_some().cmp(&right.is_some()),
    }
}

fn entity(
    family: &Family<'_>,
    file: &str,
    entity_id: String,
    kind: &str,
    selected: &[SelectedEvidence<'_>],
) -> EntityScore {
    let evidence: Vec<_> = selected.iter().map(family.aggregate).collect();
    let findings: Vec<_> = selected
        .iter()
        .flat_map(|item| item.findings.iter().copied())
        .collect();
    let blockers = evidence
        .iter()
        .zip(selected)
        .filter(|(item, selected)| selected.touched || item.primary)
        .flat_map(|(item, _)| item.blockers.iter().map(String::as_str));
    let mut primary = if evidence.iter().any(|item| item.primary) {
        assessment(
            findings
                .iter()
                .copied()
                .filter(|finding| !family.static_only_ids.contains(&finding.id)),
            blockers,
        )
    } else {
        AssessmentResult {
            status: "notApplicable".into(),
            ..AssessmentResult::default()
        }
    };
    if primary.score.is_some()
        && let Some(calculate) = family.calculate_primary_score
    {
        let ids: Vec<_> = selected.iter().map(|item| item.type_id).collect();
        primary.score = Some(calculate(&ids));
    }
    let secondary = evidence.iter().any(|item| item.static_for).then(|| {
        assessment(
            findings
                .into_iter()
                .filter(|finding| finding.rule == "code.complexity"),
            evidence
                .iter()
                .filter(|item| item.static_for)
                .flat_map(|item| item.static_blockers.iter().map(String::as_str)),
        )
    });
    let mut metrics = BTreeMap::new();
    for (item, evidence) in selected.iter().zip(evidence) {
        for (key, value) in evidence.metrics {
            let key = if kind == "file" {
                format!("class:{}:{key}", item.type_id)
            } else {
                key
            };
            metrics.insert(key, value);
        }
    }
    EntityScore {
        entity_id,
        file: file.into(),
        kind: kind.into(),
        status: primary.status,
        score: primary.score,
        finding_ids: primary.finding_ids,
        blockers: primary.blockers,
        static_complexity: secondary,
        metrics,
    }
}

fn assessment<'a>(
    findings: impl IntoIterator<Item = &'a Finding>,
    blockers: impl IntoIterator<Item = &'a str>,
) -> AssessmentResult {
    let blockers = sorted_strings(blockers);
    let mut unique = BTreeMap::new();
    for finding in findings {
        unique.entry(&finding.id).or_insert(finding.deduction);
    }
    let mut finding_ids: Vec<_> = unique.keys().map(|id| id.to_string()).collect();
    finding_ids.sort_unstable_by(|left, right| ordinal(left, right));
    let score = blockers
        .is_empty()
        .then(|| f64::from((10 - unique.values().sum::<i32>()).max(0)));
    AssessmentResult {
        status: if score.is_some() {
            "complete"
        } else {
            "incomplete"
        }
        .into(),
        score,
        finding_ids,
        blockers,
    }
}
