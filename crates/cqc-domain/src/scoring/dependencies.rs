mod cycles;
mod edges;
mod evidence;
mod policy;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{FamilyResult, TypeFact};

use self::cycles::cycles;
use self::edges::{Edge, edge_finding, edges};
use self::evidence::{all_context_blockers, local_blockers};
use self::policy::{component, metrics, violates};
use super::aggregation::{Contribution, Family, SelectedEvidence, finish};
use super::{Context, diagnostic, ordinal};

pub(super) fn evaluate(context: &Context<'_>) -> FamilyResult {
    let types: BTreeMap<_, _> = context
        .types_by_id
        .iter()
        .map(|(&id, declarations)| (id, declarations[0]))
        .collect();
    let edges = edges(context, &types);
    let config = context.input.config;
    let mut policies: Vec<_> = config.components.iter().collect();
    policies.sort_by(|(left, _), (right, _)| ordinal(left, right));
    let components_by_type: BTreeMap<_, _> = types
        .iter()
        .map(|(&id, &item)| (id, component(item, &policies)))
        .collect();
    let metrics = context
        .input
        .changed
        .is_none()
        .then(|| metrics(&types, &edges, &components_by_type));
    let blockers = all_context_blockers(context);

    let mut family = Family::new("dependencies", context.input.facts.types.iter().collect());
    family.findings = cycles(context, &types, &edges, &components_by_type);
    append_boundary_findings(context, &mut family, &edges, &components_by_type);
    if !context.input.facts.semantic_complete {
        family.diagnostics.push(diagnostic("dependencies.incomplete",
            "Symbol resolution is incomplete. Resolve language diagnostics or execute a supported build before architecture scoring."));
    }
    family.trim_locations = true;
    append_contributions(context, &mut family, &edges);
    let touched = |item: &TypeFact| context.whole_file(&item.location);
    let aggregate = |selected: &SelectedEvidence<'_>| {
        let mut evidence = selected.base(true, false);
        for declaration in &selected.declarations {
            if let Some(id) = &declaration.context_id {
                evidence
                    .blockers
                    .extend(blockers[id.as_str()].iter().cloned());
            } else {
                evidence
                    .blockers
                    .extend(local_blockers(declaration).map(String::from));
            }
        }
        if let Some(metrics) = &metrics {
            evidence.metrics = metrics[&components_by_type[selected.type_id]].clone();
        }
        evidence
    };
    family.include_touched_declaration = &touched;
    family.aggregate = &aggregate;
    finish(context, family)
}

fn append_boundary_findings<'a>(
    context: &Context<'_>,
    family: &mut Family<'a>,
    edges: &[Edge<'a>],
    components_by_type: &BTreeMap<&str, String>,
) {
    let config = context.input.config;
    for edge in edges {
        let from = &components_by_type[edge.from];
        let to = &components_by_type[edge.to];
        if violates(from, to, config) {
            family.findings.push(edge_finding(context, "dependencies.boundary", &format!("{}|{}", edge.from, edge.to),
                format!("Dependency {} -> {} violates configured boundary {from} -> {to}.", edge.from, edge.to),
                "Remove or invert the dependency, or revise architectural policy after reviewing the intended boundary.", &[edge]));
        }
    }
}

fn append_contributions<'a>(context: &Context<'a>, family: &mut Family<'a>, edges: &[Edge<'a>]) {
    if context.input.changed.is_some() {
        family.contributions.extend(
            context
                .executables
                .iter()
                .map(|item| Contribution::new(item.type_id, item.location)),
        );
        family.contributions.extend(edges.iter().flat_map(|edge| {
            edge.references.iter().map(|origin| {
                Contribution::new(
                    origin.type_id,
                    origin.touch_range.unwrap_or(origin.location),
                )
            })
        }));
    }
}
