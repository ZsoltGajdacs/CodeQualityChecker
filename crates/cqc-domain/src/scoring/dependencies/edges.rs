use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use crate::{Location, TypeFact};

use super::super::{Context, LocatedFinding, Origin, locations, ordinal};

pub(super) struct Edge<'a> {
    pub(super) from: &'a str,
    pub(super) to: &'a str,
    pub(super) references: Vec<Origin<'a>>,
}

pub(super) fn edges<'a>(context: &Context<'a>, types: &BTreeMap<&str, &TypeFact>) -> Vec<Edge<'a>> {
    type References<'a> = (Vec<Origin<'a>>, BTreeSet<&'a Location>);
    let mut by_key = BTreeMap::<_, References<'_>>::new();
    let mut owners = BTreeMap::<_, Vec<&Location>>::new();
    if context.input.changed.is_some() {
        for entry in &context.executables {
            owners
                .entry((entry.type_id, entry.location.file.as_str()))
                .or_default()
                .push(entry.location);
        }
    }
    for item in &context.input.facts.dependencies {
        if context.interrupted() {
            break;
        }
        let from = item.from.as_str();
        let to = item.to.as_str();
        if !valid_link(from, to, types) {
            continue;
        }
        let (origins, seen_locations) = by_key.entry((from, to)).or_default();
        let location = &item.location;
        if !seen_locations.insert(location) {
            continue;
        }
        origins.push(owned_reference(
            from,
            location,
            owners
                .get(&(from, location.file.as_str()))
                .map_or(&[], Vec::as_slice),
        ));
    }
    let mut edges: Vec<_> = by_key
        .into_iter()
        .map(|((from, to), (references, _))| Edge {
            from,
            to,
            references,
        })
        .collect();
    edges.sort_by(|left, right| {
        ordinal(left.from, right.from).then_with(|| ordinal(left.to, right.to))
    });
    edges
}

pub(super) fn edge_finding<'a>(
    context: &Context<'_>,
    rule: &str,
    key: &str,
    message: String,
    advice: &str,
    edges: &[&Edge<'a>],
) -> LocatedFinding<'a> {
    let origins = edges
        .iter()
        .flat_map(|edge| edge.references.iter().copied())
        .collect();
    let mut finding = context.finding(rule, key, message, advice, 1, origins);
    // Whole-project findings cap location evidence at one reference per type edge.
    // Touched reports use the full origin set to find and display relevant references.
    finding.finding.locations = edges
        .iter()
        .map(|edge| edge.references[0].location.clone())
        .collect();
    finding.finding.locations.sort_by(locations);
    finding.finding.locations.dedup();
    finding
}

fn valid_link(from: &str, to: &str, types: &BTreeMap<&str, &TypeFact>) -> bool {
    from != to && types.contains_key(from) && types.contains_key(to)
}

fn owned_reference<'a>(
    from: &'a str,
    location: &'a Location,
    owners: &[&'a Location],
) -> Origin<'a> {
    let touch_range = owners
        .iter()
        .copied()
        .filter(|owner| {
            owner.start_line <= location.start_line && owner.end_line >= location.end_line
        })
        .min_by_key(|owner| owner.end_line - owner.start_line);
    Origin {
        type_id: from,
        location,
        touch_range,
    }
}
