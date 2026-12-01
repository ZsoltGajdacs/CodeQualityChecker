use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{TypeFact, components};

use super::super::{Context, LocatedFinding};
use super::edges::{Edge, edge_finding};

pub(super) fn cycles<'a>(
    context: &Context<'_>,
    types: &BTreeMap<&str, &TypeFact>,
    edges: &[Edge<'a>],
    component: &BTreeMap<&str, String>,
) -> Vec<LocatedFinding<'a>> {
    let mut findings = Vec::new();
    let mut scored = BTreeSet::new();
    for cycle in components(
        types.keys().copied(),
        edges.iter().map(|edge| (edge.from, edge.to)),
        true,
    ) {
        if cycle.len() < 2 {
            continue;
        }
        let participants: BTreeSet<_> = cycle.iter().copied().collect();
        for &id in &cycle {
            let involved: Vec<_> = edges
                .iter()
                .filter(|edge| edge.from == id && participants.contains(edge.to))
                .collect();
            findings.push(edge_finding(context, "dependencies.cycle", &format!("{id}|{}", cycle.join("|")),
                format!("Class participates in a dependency cycle: {}.", cycle.join(" -> ")),
                "Break the cycle by moving shared policy or introducing an interface at the architectural boundary.", &involved));
            scored.insert(id);
        }
    }

    findings.extend(component_cycles(context, edges, component, &scored));
    findings
}

fn component_cycles<'a>(
    context: &Context<'_>,
    edges: &[Edge<'a>],
    component: &BTreeMap<&str, String>,
    scored: &BTreeSet<&str>,
) -> Vec<LocatedFinding<'a>> {
    let mut findings = Vec::new();
    let links = edges
        .iter()
        .map(|edge| (component[edge.from].as_str(), component[edge.to].as_str()))
        .filter(|(from, to)| from != to);
    for cycle in components(component.values().map(String::as_str), links, true) {
        if cycle.len() < 2 {
            continue;
        }
        let participants: BTreeSet<_> = cycle.iter().copied().collect();
        let mut involved = BTreeMap::<_, Vec<_>>::new();
        for edge in edges.iter().filter(|edge| {
            let from = component[edge.from].as_str();
            let to = component[edge.to].as_str();
            !scored.contains(edge.from) && participants.contains(from) && participants.contains(to)
        }) {
            involved.entry(edge.from).or_default().push(edge);
        }
        for (id, group) in involved {
            findings.push(edge_finding(context, "dependencies.cycle", &format!("{id}|components:{}", cycle.join("|")),
                format!("Class participates in an architectural component cycle: {}.", cycle.join(" -> ")),
                "Break the component cycle by moving shared policy or inverting dependencies at the boundary.", &group));
        }
    }
    findings
}
