use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::{Metrics, QualityConfig, TypeFact};

use super::edges::Edge;

pub(super) fn violates(from: &str, to: &str, config: &QualityConfig) -> bool {
    if from == to {
        return false;
    }
    config
        .forbidden_dependencies
        .iter()
        .any(|pair| matches!(pair.as_slice(), [left, right] if left == from && right == to))
        || config
            .allowed_dependencies
            .get(from)
            .is_some_and(|allowed| !allowed.iter().any(|item| item == "*" || item == to))
}

pub(super) fn metrics(
    types: &BTreeMap<&str, &TypeFact>,
    edges: &[Edge<'_>],
    components: &BTreeMap<&str, String>,
) -> BTreeMap<String, Metrics> {
    let links: BTreeSet<_> = edges
        .iter()
        .map(|edge| (&components[edge.from], &components[edge.to]))
        .filter(|(from, to)| from != to)
        .collect();
    let mut counts = BTreeMap::<_, (usize, usize, usize, usize)>::new();
    for (from, to) in links {
        counts.entry(from).or_default().0 += 1;
        counts.entry(to).or_default().1 += 1;
    }
    for (&id, item) in types {
        let totals = counts.entry(&components[id]).or_default();
        totals.2 += usize::from(item.is_abstract);
        totals.3 += 1;
    }
    counts
        .into_iter()
        .map(
            |(component, (output, input, abstract_types, total_types))| {
                let instability = if input + output == 0 {
                    0.0
                } else {
                    output as f64 / (input + output) as f64
                };
                let abstractness = abstract_types as f64 / total_types as f64;
                let sum = abstractness + instability;
                let zone = if sum < 0.7 {
                    -1.0
                } else if sum > 1.3 {
                    1.0
                } else {
                    0.0
                };
                (
                    component.clone(),
                    [
                        ("componentFanIn".into(), Some(input as f64)),
                        ("componentFanOut".into(), Some(output as f64)),
                        ("componentInstability".into(), Some(instability)),
                        ("componentAbstractness".into(), Some(abstractness)),
                        ("componentDistance".into(), Some((sum - 1.0).abs())),
                        ("componentZone".into(), Some(zone)),
                    ]
                    .into(),
                )
            },
        )
        .collect()
}

pub(super) fn component(item: &TypeFact, policies: &[(&String, &Vec<String>)]) -> String {
    let short_name = item
        .qualified_name
        .as_deref()
        .unwrap_or_else(|| item.id.split_once(':').map_or(&item.id, |(_, name)| name));
    let qualified = item
        .qualified_name
        .as_ref()
        .map(|name| format!("{}:{name}", item.language));
    let full_name = qualified.as_deref().unwrap_or(&item.id);
    for (name, patterns) in policies {
        if patterns.iter().any(|pattern| {
            matches_component(
                if pattern.contains(':') {
                    full_name
                } else {
                    short_name
                },
                pattern,
            )
        }) {
            return (*name).clone();
        }
    }
    let declared_scope = item.namespace_name.as_deref().unwrap_or_else(|| {
        short_name
            .rsplit_once('.')
            .map_or("", |(namespace, _)| namespace)
    });
    let scope = if declared_scope.is_empty() {
        "<global>"
    } else {
        declared_scope
    };
    format!("{}:{scope}", item.language)
}

fn matches_component(name: &str, pattern: &str) -> bool {
    if !pattern.contains(['*', '?']) {
        return name == pattern
            || name
                .strip_prefix(pattern)
                .is_some_and(|tail| tail.starts_with('.'));
    }
    let name: Vec<_> = name.encode_utf16().collect();
    let mut current = vec![false; name.len() + 1];
    let mut next = current.clone();
    current[0] = true;
    let mut pattern = pattern.encode_utf16();
    while let Some(unit) = pattern.next() {
        next[0] = unit == 42 && current[0];
        let escaped = (unit == 92).then(|| pattern.next()).flatten();
        for (position, &element) in name.iter().enumerate() {
            next[position + 1] = match (unit, escaped) {
                (42, _) => current[position + 1] || next[position],
                (63, _) => current[position],
                (_, escaped) => current[position] && element == escaped.unwrap_or(unit),
            };
        }
        core::mem::swap(&mut current, &mut next);
    }
    current[name.len()]
}
