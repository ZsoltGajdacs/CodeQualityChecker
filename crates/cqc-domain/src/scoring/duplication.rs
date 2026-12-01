use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::vec::Vec;

use crate::{FamilyResult, TypeFact, components};

use super::aggregation::{Contribution, Family, SelectedEvidence, finish};
use super::complexity::decimal;
use super::{Context, Executable, LocatedFinding, Origin};

pub(super) fn evaluate(context: &Context<'_>) -> FamilyResult {
    let (candidates, contributions) = candidates(context);
    let structure = &context.structure;
    let incomplete_types: BTreeSet<_> = context
        .input
        .facts
        .types
        .iter()
        .filter(|item| {
            structure
                .incomplete_languages
                .contains(item.language.as_str())
        })
        .map(|item| item.id.as_str())
        .collect();
    let touched = |item: &TypeFact| context.whole_file(&item.location);
    let aggregate = |selected: &SelectedEvidence<'_>| {
        let mut evidence = selected.base(true, false);
        if incomplete_types.contains(selected.type_id) {
            evidence.blockers.push("structure.incomplete".into());
        }
        let eligible_methods = selected
            .contributions
            .iter()
            .filter(|item| item.duplicate == Some(true))
            .count();
        let eligible_executables = selected
            .contributions
            .iter()
            .filter(|item| item.duplicate.is_some())
            .count();
        evidence.metrics.extend([
            ("eligibleMethods".into(), Some(eligible_methods as f64)),
            (
                "eligibleExecutables".into(),
                Some(eligible_executables as f64),
            ),
            (
                "duplicateGroups".into(),
                Some(selected.findings.len() as f64),
            ),
        ]);
        evidence
    };
    let mut family = Family::new("duplication", context.input.facts.types.iter().collect());
    family.findings = groups(
        context,
        &candidates,
        context.input.config.duplicate_similarity,
    );
    family.contributions = contributions;
    family.incomplete = structure.has_incomplete_selected_language;
    family.include_touched_declaration = &touched;
    family.aggregate = &aggregate;
    finish(context, family)
}

fn candidates<'a>(context: &Context<'a>) -> (Vec<Executable<'a>>, Vec<Contribution<'a>>) {
    let config = context.input.config;
    let mut ids = BTreeSet::new();
    let mut candidates = Vec::new();
    let mut contributions = Vec::new();
    for executable in context.executables.iter().copied() {
        if context.interrupted() {
            break;
        }
        let mut contribution = Contribution::new(executable.type_id, executable.location);
        if eligible(executable, config) && ids.insert(executable.id) {
            contribution.duplicate = Some(executable.method.is_some());
            candidates.push(executable);
        }
        contributions.push(contribution);
    }

    (candidates, contributions)
}

fn eligible(executable: Executable<'_>, config: &crate::QualityConfig) -> bool {
    executable.syntax
        && executable
            .duplication_lines
            .is_some_and(|lines| lines >= config.duplicate_min_lines.max(4))
        && executable.node_count >= config.duplicate_min_nodes
        && !executable.fingerprints.is_empty()
}

fn groups<'a>(
    context: &Context<'_>,
    candidates: &[Executable<'a>],
    threshold: f64,
) -> Vec<LocatedFinding<'a>> {
    let by_id: BTreeMap<_, _> = candidates
        .iter()
        .map(|candidate| (candidate.id, candidate))
        .collect();
    let matches = matching(context, candidates, threshold);
    if context.interrupted() {
        return Vec::new();
    }
    let links = matches.iter().map(|(left, right, _)| (*left, *right));
    let groups = components(by_id.keys().copied(), links, false);
    let mut owners = BTreeMap::new();
    for (index, group) in groups.iter().enumerate() {
        for &id in group {
            owners.insert(id, index);
        }
    }
    let mut minimums = BTreeMap::<_, f64>::new();
    for (left, _, similarity) in matches {
        minimums
            .entry(owners[left])
            .and_modify(|previous| *previous = previous.min(similarity))
            .or_insert(similarity);
    }
    groups.into_iter().enumerate().filter(|(_, group)| group.len() > 1).map(|(index, group)| {
        let members: Vec<_> = group.iter().map(|id| by_id[id]).collect();
        let kind = if members.iter().all(|member| member.method.is_some()) { "methods" } else { "executable bodies" };
        let minimum = decimal(minimums[&index], 3);
        context.finding(
            "duplication.group", &group.join("|"),
            format!("Structural duplicate group with {} {kind}; minimum qualifying pair similarity {minimum}.", group.len()),
            "Inspect all locations and extract shared behavior only when it improves cohesion; parameterized test cases may be intentional.",
            1, members.iter().map(|member| Origin::new(member.type_id, member.location)).collect(),
        )
    }).collect()
}

fn matching<'a>(
    context: &Context<'_>,
    candidates: &[Executable<'a>],
    threshold: f64,
) -> Vec<(&'a str, &'a str, f64)> {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for candidate in candidates {
        groups
            .entry(candidate.language)
            .or_default()
            .push(candidate);
    }
    let mut matches = Vec::new();
    for members in groups.into_values() {
        append_language_matches(context, &members, threshold, &mut matches);
    }
    matches
}

type Pair<'a> = (&'a str, &'a str, f64);

fn append_language_matches<'a>(
    context: &Context<'_>,
    members: &[&Executable<'a>],
    threshold: f64,
    matches: &mut Vec<Pair<'a>>,
) {
    let sets: Vec<BTreeSet<&str>> = members
        .iter()
        .map(|candidate| {
            candidate
                .fingerprints
                .iter()
                .map(|value| value.as_str())
                .collect()
        })
        .collect();
    let mut postings = BTreeMap::<_, Vec<_>>::new();
    for (index, set) in sets.iter().enumerate() {
        for &fingerprint in set {
            postings.entry(fingerprint).or_default().push(index);
        }
    }
    for (left, set) in sets.iter().enumerate() {
        if context.interrupted() {
            return;
        }
        let remaining = sets.len() - left - 1;
        let density = set.iter().map(|key| postings[key].len()).sum::<usize>();
        let direct = threshold == 0.0 || remaining >= 32 && density >= remaining * 2;
        let candidate_indexes = (!direct).then(|| candidate_indexes(set, &postings, left));
        let append = |right: usize| {
            similarity(set, &sets[right], threshold)
                .map(|score| (members[left].id, members[right].id, score))
        };
        let running = |(offset, _): &(usize, usize)| offset % 64 != 0 || !context.interrupted();
        match &candidate_indexes {
            Some(indexes) => matches.extend(
                indexes
                    .iter()
                    .copied()
                    .enumerate()
                    .take_while(running)
                    .filter_map(|(_, right)| append(right)),
            ),
            None => matches.extend(
                (left + 1..sets.len())
                    .enumerate()
                    .take_while(running)
                    .filter_map(|(_, right)| append(right)),
            ),
        }
    }
}
fn candidate_indexes(
    set: &BTreeSet<&str>,
    postings: &BTreeMap<&str, Vec<usize>>,
    left: usize,
) -> BTreeSet<usize> {
    set.iter()
        .flat_map(|key| postings[key].iter().copied())
        .filter(|&right| right > left)
        .collect()
}

fn similarity(left: &BTreeSet<&str>, right: &BTreeSet<&str>, threshold: f64) -> Option<f64> {
    let minimum = left.len().min(right.len());
    let maximum = left.len().max(right.len());
    if (minimum as f64) / (maximum as f64) < threshold {
        return None;
    }
    let shared = left.intersection(right).count();
    let similarity = shared as f64 / (left.len() + right.len() - shared) as f64;
    (similarity >= threshold).then_some(similarity)
}
