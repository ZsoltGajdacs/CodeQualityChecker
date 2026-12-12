mod production;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::{FamilyResult, MethodFact, TypeFact};

use super::aggregation::{Contribution, Family, SelectedEvidence, finish};
use super::{Context, Executable, LocatedFinding, Origin, ordinal};
pub(super) use production::production;

struct Complexity<'a> {
    executables: Vec<Executable<'a>>,
    types: BTreeSet<&'a str>,
}

impl<'a> Complexity<'a> {
    fn new(context: &Context<'a>) -> Self {
        let methods: BTreeSet<_> = production_methods(context)
            .map(|method| method.id.as_str())
            .collect();
        let executables: Vec<_> = context
            .executables
            .iter()
            .copied()
            .filter(|entry| {
                if entry.method.is_some() {
                    methods.contains(entry.id)
                } else {
                    context
                        .types_by_id
                        .get(entry.type_id)
                        .is_some_and(|items| items.iter().any(|item| !item.is_test))
                }
            })
            .collect();
        let types = executables.iter().map(|entry| entry.type_id).collect();
        Self { executables, types }
    }

    fn contribution(executable: Executable<'a>, source_only: bool) -> Contribution<'a> {
        let mut contribution = Contribution::new(executable.type_id, executable.location);
        contribution.primary = source_only;
        contribution.static_for = true;
        contribution.blockers = syntax_blockers(executable.syntax);
        contribution.static_blockers = contribution.blockers.clone();
        let kind = if executable.method.is_some() {
            "method"
        } else {
            "executable"
        };
        contribution.metrics.insert(
            format!("{kind}:{}:complexity", executable.id),
            Some(f64::from(executable.complexity)),
        );
        contribution
    }
}

fn production_methods<'a, 'b>(
    context: &'b Context<'a>,
) -> impl Iterator<Item = &'a MethodFact> + 'b {
    let test_types: BTreeSet<_> = context
        .input
        .facts
        .types
        .iter()
        .filter(|item| item.is_test)
        .map(|item| item.id.as_str())
        .collect();
    context.methods.iter().copied().filter(move |method| {
        !method.is_test && !method.is_fixture && !test_types.contains(method.type_id.as_str())
    })
}

pub(super) fn structural(context: &Context<'_>) -> FamilyResult {
    let complexity = Complexity::new(context);
    let structure = &context.structure;
    let blocked: BTreeSet<_> = context
        .input
        .facts
        .types
        .iter()
        .filter(|item| !item.is_test && !structure.type_syntax(item))
        .map(|item| item.id.as_str())
        .collect();
    let types = context
        .input
        .facts
        .types
        .iter()
        .filter(|item| {
            !item.is_test
                && (complexity.types.contains(item.id.as_str())
                    || blocked.contains(item.id.as_str()))
        })
        .collect();
    let touched =
        |item: &TypeFact| context.includes(&item.location) && !structure.type_syntax(item);
    let aggregate = |selected: &SelectedEvidence<'_>| {
        let mut evidence = selected.base(true, true);
        let blockers = syntax_blockers(
            selected
                .declarations
                .iter()
                .all(|item| structure.type_syntax(item)),
        );
        evidence
            .blockers
            .extend(blockers.iter().copied().map(String::from));
        evidence
            .static_blockers
            .extend(blockers.into_iter().map(String::from));
        evidence
    };
    let mut family = Family::new("code", types);
    family.findings = structural_findings(context, &complexity.executables);
    family.contributions = complexity
        .executables
        .iter()
        .copied()
        .map(|executable| Complexity::contribution(executable, true))
        .collect();
    family.include_touched_declaration = &touched;
    family.aggregate = &aggregate;
    family.incomplete = !structure.unavailable_selected_files.is_empty();
    with_static_file_counts(finish(context, family), context)
}

fn with_static_file_counts(mut result: FamilyResult, context: &Context<'_>) -> FamilyResult {
    let mut unscored = context.structure.unavailable_selected_files.clone();
    let mut scored = 0;
    for entity in &mut result.entities {
        entity.score = None;
        if entity.kind == "file" {
            if entity
                .static_complexity
                .as_ref()
                .is_some_and(|item| item.score.is_some())
            {
                scored += 1;
            } else {
                unscored.insert(&entity.file);
            }
        }
    }
    result.scored_file_count = Some(scored);
    result.unscored_file_count = Some(unscored.len());
    result
}

fn syntax_blockers(syntax: bool) -> Vec<&'static str> {
    if syntax {
        Vec::new()
    } else {
        vec!["syntax.incomplete"]
    }
}

fn structural_findings<'a>(
    context: &Context<'_>,
    executables: &[Executable<'a>],
) -> Vec<LocatedFinding<'a>> {
    let threshold = context.input.config.complexity_threshold;
    let mut findings = Vec::new();
    let mut shared = BTreeMap::<_, Vec<_>>::new();
    for executable in executables
        .iter()
        .copied()
        .filter(|body| body.syntax && body.complexity > threshold)
    {
        match executable.source_identity {
            Some(source) if context.includes(executable.location) => {
                shared.entry(source).or_default().push(executable);
            }
            Some(_) => {}
            None => findings.extend(complexity_finding(context, executable)),
        }
    }
    for (source, bodies) in shared {
        let representative = bodies
            .iter()
            .copied()
            .min_by(|left, right| {
                right
                    .complexity
                    .cmp(&left.complexity)
                    .then_with(|| ordinal(left.id, right.id))
            })
            .expect("shared complexity violation");
        let origins = bodies
            .iter()
            .map(|body| Origin::new(body.type_id, body.location))
            .collect();
        findings.push(complexity_violation(
            context,
            representative,
            &format!("source:{source}"),
            origins,
        ));
    }
    findings
}

fn complexity_finding<'a>(
    context: &Context<'_>,
    executable: Executable<'a>,
) -> Option<LocatedFinding<'a>> {
    (executable.complexity > context.input.config.complexity_threshold).then(|| {
        complexity_violation(
            context,
            executable,
            executable.id,
            vec![Origin::new(executable.type_id, executable.location)],
        )
    })
}

fn complexity_violation<'a>(
    context: &Context<'_>,
    executable: Executable<'a>,
    key: &str,
    origins: Vec<Origin<'a>>,
) -> LocatedFinding<'a> {
    let threshold = context.input.config.complexity_threshold;
    let kind = if executable.method.is_some() {
        "Method"
    } else {
        "Executable"
    };
    context.finding(
        "code.complexity",
        key,
        format!(
            "Cyclomatic complexity {} exceeds {threshold}. {kind}: {}",
            executable.complexity, executable.id
        ),
        "Simplify decisions or extract cohesive behavior, then rerun this check.",
        1,
        origins,
    )
}

pub(super) fn method_finding<'a>(
    context: &Context<'_>,
    rule: &str,
    method: &'a MethodFact,
    message: String,
    advice: &str,
) -> LocatedFinding<'a> {
    context.finding(
        rule,
        &method.id,
        format!("{message} Method: {}", method.id),
        advice,
        1,
        vec![Origin::new(&method.type_id, &method.location)],
    )
}

pub(super) fn decimal(number: f64, precision: usize) -> String {
    let text = format!("{number:.precision$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').into()
    } else {
        text
    }
}
