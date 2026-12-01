use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::vec::Vec;

use crate::{FamilyResult, MethodCoverage, MethodFact, TypeFact};

use super::{Complexity, complexity_finding, decimal, method_finding, production_methods};
use crate::scoring::aggregation::{Contribution, Family, SelectedEvidence, finish};
use crate::scoring::{Context, Executable, diagnostic, type_syntax};

pub(in crate::scoring) fn production(context: &Context<'_>) -> FamilyResult {
    let complexity = Complexity::new(context);
    let methods: Vec<_> = production_methods(context).collect();
    let method_types: BTreeSet<_> = methods
        .iter()
        .map(|method| method.type_id.as_str())
        .collect();
    let mut family = Family::new(
        "code",
        production_types(context, &complexity, &method_types),
    );
    append_methods(context, &mut family, methods);
    append_other_executables(context, &mut family, &complexity);
    let touched =
        |item: &TypeFact| context.includes(&item.location) && !context.structure.type_syntax(item);
    let aggregate = |selected: &SelectedEvidence<'_>| {
        let primary = selected.contributions.iter().any(|entry| entry.primary)
            || selected.contributions.is_empty() && !complexity.types.contains(selected.type_id);
        let mut evidence = selected.base(primary, true);
        if !selected.declarations.iter().all(|item| type_syntax(item)) {
            evidence.blockers.push("syntax.incomplete".into());
        }
        if !selected
            .declarations
            .iter()
            .all(|item| context.structure.type_syntax(item))
        {
            evidence.static_blockers.push("syntax.incomplete".into());
        }
        evidence
    };
    family.include_touched_declaration = &touched;
    family.aggregate = &aggregate;
    finish(context, family)
}

fn production_types<'a>(
    context: &Context<'a>,
    complexity: &Complexity<'a>,
    method_types: &BTreeSet<&str>,
) -> Vec<&'a TypeFact> {
    let candidates = &context.input.facts.types;
    let known_methods = candidates
        .iter()
        .filter(|item| method_types.contains(item.id.as_str()));
    let declarations = candidates.iter().filter(|item| {
        !item.is_test && (!type_syntax(item) || complexity.types.contains(item.id.as_str()))
    });
    let mut duplicates = BTreeMap::<_, Vec<_>>::new();
    known_methods
        .chain(declarations)
        .filter(|item| {
            let group = duplicates
                .entry((item.id.as_str(), &item.location))
                .or_default();
            if group.contains(item) {
                return false;
            }
            group.push(*item);
            true
        })
        .collect()
}

fn append_methods<'a>(
    context: &Context<'a>,
    family: &mut Family<'a>,
    methods: Vec<&'a MethodFact>,
) {
    let coverage = unique_coverage(context.input.coverage);
    let mut incomplete = false;
    for method in methods {
        if context.interrupted() {
            break;
        }
        let assessment =
            ProductionMethod::new(method, coverage.get(method.id.as_str()).copied().flatten());
        let contribution = assessment.contribution();
        incomplete |= !contribution.blockers.is_empty() && context.includes(&method.location);
        family.contributions.push(contribution);
        family.findings.extend(assessment.findings(context));
    }
    if incomplete {
        family.diagnostics.push(diagnostic("coverage.incomplete",
            "Combined scoring requires complete syntax, resolved method identities and source/configuration-matched coverage. Inspect entity blockers; execute=true can collect coverage but may not resolve every blocker."));
    }
}

fn append_other_executables<'a>(
    context: &Context<'_>,
    family: &mut Family<'a>,
    complexity: &Complexity<'a>,
) {
    for executable in complexity
        .executables
        .iter()
        .copied()
        .filter(|executable| executable.method.is_none())
    {
        if let Some(finding) = complexity_finding(context, executable) {
            family.static_only_ids.insert(finding.finding.id.clone());
            family.findings.push(finding);
        }
        family
            .contributions
            .push(Complexity::contribution(executable, false));
    }
}

struct ProductionMethod<'a> {
    method: &'a MethodFact,
    counters: Option<&'a MethodCoverage>,
    fraction: Option<f64>,
    crap: Option<f64>,
}

impl<'a> ProductionMethod<'a> {
    fn new(method: &'a MethodFact, counters: Option<&'a MethodCoverage>) -> Self {
        let fraction = counters.and_then(coverage_fraction);
        let crap = fraction.map(|value| {
            let uncovered = 1.0 - value;
            let complexity = f64::from(method.complexity);
            complexity * complexity * (uncovered * uncovered * uncovered) + complexity
        });
        Self {
            method,
            counters,
            fraction,
            crap,
        }
    }

    fn findings(&self, context: &Context<'_>) -> Vec<crate::scoring::LocatedFinding<'a>> {
        let method = self.method;
        let mut findings: Vec<_> = complexity_finding(context, Executable::from_method(method))
            .into_iter()
            .collect();
        if let Some(crap) = self
            .crap
            .filter(|&number| number > context.input.config.crap_threshold)
        {
            findings.push(method_finding(
                context,
                "code.crap",
                method,
                format!(
                    "CRAP {} exceeds {}.",
                    decimal(crap, 3),
                    context.input.config.crap_threshold
                ),
                "Improve branch coverage and reduce decision complexity.",
            ));
        }
        findings
    }

    fn contribution(&self) -> Contribution<'a> {
        let (method, counters, fraction, crap) =
            (self.method, self.counters, self.fraction, self.crap);
        let mut contribution = Complexity::contribution(Executable::from_method(method), true);
        let method_evidence = method.evidence.as_ref();
        contribution.blockers.extend(
            [
                (
                    method_evidence.is_some_and(|evidence| evidence.identity),
                    "identity.unresolved",
                ),
                (
                    method_evidence.is_some_and(|evidence| evidence.verified_context),
                    "context.unverified",
                ),
                (fraction.is_some(), "coverage.missing"),
            ]
            .into_iter()
            .filter_map(|(available, blocker)| (!available).then_some(blocker)),
        );
        for (name, value) in [
            ("coverage", fraction),
            ("crap", crap),
            (
                "coveredBranches",
                counters.map(|item| f64::from(item.covered_branches)),
            ),
            (
                "totalBranches",
                counters.map(|item| f64::from(item.total_branches)),
            ),
            (
                "coveredLines",
                counters.map(|item| f64::from(item.covered_lines)),
            ),
            (
                "totalLines",
                counters.map(|item| f64::from(item.total_lines)),
            ),
        ] {
            contribution
                .metrics
                .insert(format!("method:{}:{name}", method.id), value);
        }
        contribution
    }
}

fn unique_coverage(reports: &[MethodCoverage]) -> BTreeMap<&str, Option<&MethodCoverage>> {
    let mut result = BTreeMap::new();
    for report in reports {
        result
            .entry(report.method_id.as_str())
            .and_modify(|previous| *previous = None)
            .or_insert(Some(report));
    }
    result
}

fn coverage_fraction(report: &MethodCoverage) -> Option<f64> {
    if !valid_counter(report.covered_branches, report.total_branches)
        || !valid_counter(report.covered_lines, report.total_lines)
    {
        return None;
    }
    if report.total_branches > 0 {
        return Some(f64::from(report.covered_branches) / f64::from(report.total_branches));
    }
    (report.total_lines > 0)
        .then(|| f64::from(report.covered_lines) / f64::from(report.total_lines))
}

fn valid_counter(covered: i32, total: i32) -> bool {
    covered >= 0 && total >= covered
}
