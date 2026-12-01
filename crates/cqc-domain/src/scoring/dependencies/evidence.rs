use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::TypeFact;

use super::super::Context;

pub(super) fn local_blockers(item: &TypeFact) -> impl Iterator<Item = &'static str> {
    let evidence = item.evidence.as_ref();
    [
        (
            evidence.is_some_and(|item| item.syntax),
            "syntax.incomplete",
        ),
        (
            evidence.is_some_and(|item| item.dependencies),
            "dependencies.unresolved",
        ),
        (
            evidence.is_some_and(|item| item.verified_context),
            "context.unverified",
        ),
    ]
    .into_iter()
    .filter_map(|(available, blocker)| (!available).then_some(blocker))
}

pub(super) fn all_context_blockers<'a>(context: &Context<'a>) -> BTreeMap<&'a str, Vec<String>> {
    let contexts: BTreeMap<_, _> = context
        .input
        .facts
        .contexts
        .iter()
        .map(|item| (item.id.as_str(), item))
        .collect();
    let gaps: BTreeSet<_> = context
        .input
        .facts
        .syntax_gaps
        .iter()
        .filter_map(|item| item.context_id.as_deref())
        .collect();
    let mut types = BTreeMap::<_, Vec<_>>::new();
    for item in &context.input.facts.types {
        if let Some(id) = &item.context_id {
            types.entry(id.as_str()).or_default().push(item);
        }
    }
    types
        .keys()
        .map(|&id| {
            let mut visited = BTreeSet::new();
            let mut pending = vec![id];
            let mut blockers = BTreeSet::new();
            while let Some(current) = pending.pop() {
                if !visited.insert(current) {
                    continue;
                }
                if let Some(items) = types.get(current) {
                    blockers.extend(
                        items
                            .iter()
                            .flat_map(|item| local_blockers(item))
                            .map(String::from),
                    );
                }
                if let Some(item) = contexts.get(current) {
                    pending.extend(item.reachable_contexts.iter().map(String::as_str));
                    blockers.extend(item.blockers.iter().cloned());
                }
                if contexts.get(current).is_none_or(|item| !item.verified) {
                    blockers.insert("context.unverified".into());
                }
                if gaps.contains(current) {
                    blockers.insert("syntax.incomplete".into());
                }
            }
            (id, blockers.into_iter().collect())
        })
        .collect()
}
