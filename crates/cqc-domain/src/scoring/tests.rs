use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::vec::Vec;

use crate::{FamilyResult, MethodFact};

use super::aggregation::{Contribution, Family, SelectedEvidence, finish};
use super::complexity::method_finding;
use super::{Context, diagnostic, type_syntax};

struct Assessment<'a> {
    test: &'a MethodFact,
    lines: i32,
    assertions: i32,
    branches: i32,
    blockers: Vec<&'static str>,
}

pub(super) fn evaluate(context: &Context<'_>) -> FamilyResult {
    let tests: Vec<_> = context
        .methods
        .iter()
        .copied()
        .filter(|method| method.is_test)
        .collect();
    let test_type_ids: BTreeSet<_> = tests.iter().map(|method| method.type_id.as_str()).collect();
    let types = context
        .input
        .facts
        .types
        .iter()
        .filter(|item| test_type_ids.contains(item.id.as_str()))
        .collect();
    let mut family = Family::new("tests", types);
    if tests.is_empty() {
        return finish(context, family);
    }

    let mut fixtures = BTreeMap::<_, Vec<_>>::new();
    let mut lookup = BTreeMap::new();
    for &method in &context.methods {
        if test_type_ids.contains(method.type_id.as_str())
            || context
                .types_by_id
                .get(method.type_id.as_str())
                .is_some_and(|group| group.iter().any(|item| item.is_test))
            || test_path(&method.location.file)
        {
            lookup.entry(method.id.as_str()).or_insert(method);
        }
        if method.is_fixture {
            fixtures
                .entry(method.type_id.as_str())
                .or_default()
                .push(method);
        }
    }

    let mut incomplete = false;
    for test in tests {
        if context.interrupted() {
            break;
        }
        let test_calls = reachable(&[test], &lookup);
        let fixture_roots = fixtures
            .get(test.type_id.as_str())
            .map_or(&[][..], Vec::as_slice);
        let assessment = assess(context, test, test_calls, reachable(fixture_roots, &lookup));
        incomplete |= !assessment.blockers.is_empty() && context.includes(&test.location);
        append_findings(context, &mut family, &assessment);
        family.contributions.push(assessment.contribution());
    }
    if incomplete {
        family.diagnostics.push(diagnostic("tests.incomplete",
            "Some test/fixture/helper facts are unresolved. Resolve diagnostics before scoring affected test classes."));
    }
    family.aggregate = &|selected: &SelectedEvidence<'_>| {
        let mut evidence = selected.base(true, false);
        if !selected.declarations.iter().all(|item| type_syntax(item)) {
            evidence.blockers.push("syntax.incomplete".into());
        }
        evidence
    };
    finish(context, family)
}

fn test_path(file: &str) -> bool {
    file.split('/').any(|part| {
        part.eq_ignore_ascii_case("test")
            || part.eq_ignore_ascii_case("tests")
            || part.eq_ignore_ascii_case("spec")
            || part.ends_with(".Tests")
    })
}

fn reachable<'a>(
    roots: &[&'a MethodFact],
    lookup: &BTreeMap<&str, &'a MethodFact>,
) -> BTreeMap<&'a str, &'a MethodFact> {
    let mut visited = BTreeMap::new();
    let mut pending = roots.to_vec();
    while let Some(method) = pending.pop() {
        let entry = visited.entry(method.id.as_str());
        if let alloc::collections::btree_map::Entry::Vacant(entry) = entry {
            entry.insert(method);
            pending.extend(
                method
                    .calls
                    .iter()
                    .filter_map(|call| lookup.get(call.as_str()))
                    .copied(),
            );
        }
    }
    visited
}

fn assess<'a>(
    context: &Context<'_>,
    test: &'a MethodFact,
    calls: BTreeMap<&'a str, &'a MethodFact>,
    fixtures: BTreeMap<&'a str, &'a MethodFact>,
) -> Assessment<'a> {
    let assertions = calls.values().map(|method| method.assertions).sum();
    let mut closure = calls;
    for (id, method) in fixtures {
        closure.entry(id).or_insert(method);
    }
    let mut blockers = BTreeSet::new();
    let mut lines = 0;
    let mut branches = 0;
    let mut types = BTreeSet::new();
    for method in closure.into_values() {
        lines += method.executable_lines;
        branches += (method.complexity - 1).max(0);
        types.insert(method.type_id.as_str());
        let item = method.evidence.as_ref();
        for (requirement, blocker) in [
            (
                item.is_some_and(|evidence| evidence.syntax),
                "syntax.incomplete",
            ),
            (
                item.is_some_and(|evidence| evidence.identity),
                "identity.unresolved",
            ),
            (
                item.is_some_and(|evidence| evidence.calls),
                "tests.unresolvedCalls",
            ),
            (
                item.is_some_and(|evidence| evidence.verified_context),
                "context.unverified",
            ),
        ] {
            if !requirement {
                blockers.insert(blocker);
            }
        }
    }
    if types
        .into_iter()
        .filter_map(|id| context.types_by_id.get(id))
        .flatten()
        .any(|item| !type_syntax(item))
    {
        blockers.insert("syntax.incomplete");
    }
    Assessment {
        test,
        lines,
        assertions,
        branches,
        blockers: blockers.into_iter().collect(),
    }
}

fn append_findings<'a>(
    context: &Context<'_>,
    family: &mut Family<'a>,
    assessment: &Assessment<'a>,
) {
    if assessment.branches > 0 {
        family.findings.push(method_finding(
            context,
            "tests.branching",
            assessment.test,
            "Test or its fixture/helper contains branching.".into(),
            "Use explicit examples or parameterized cases to clarify the expected behavior.",
        ));
    }
    let threshold = context.input.config.test_lines_threshold;
    if assessment.lines > threshold {
        family.findings.push(method_finding(context, "tests.size", assessment.test,
            format!("Test plus fixture/helper contributions has {} executable lines, exceeding {threshold}.", assessment.lines),
            "Reduce setup and split independent behaviors; moving code into helpers does not remove its cost."));
    }
    if assessment.assertions == 0 && assessment.blockers.is_empty() {
        family.findings.push(method_finding(context, "tests.noAssertion", assessment.test,
            "No recognized observable assertion was found, including resolved helpers.".into(),
            "Inspect test intent and add an outcome assertion, or configure/implement recognition of the assertion abstraction."));
    }
}

impl<'a> Assessment<'a> {
    fn contribution(&self) -> Contribution<'a> {
        let mut item = Contribution::new(&self.test.type_id, &self.test.location);
        item.blockers.clone_from(&self.blockers);
        for (name, value) in [
            ("executableLinesWithHelpers", self.lines),
            ("assertionsWithHelpers", self.assertions),
            ("branchCountWithHelpers", self.branches),
            ("parameterized", i32::from(self.test.is_parameterized)),
        ] {
            item.metrics.insert(
                format!("method:{}:{name}", self.test.id),
                Some(f64::from(value)),
            );
        }
        item
    }
}
