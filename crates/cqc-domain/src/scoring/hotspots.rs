use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::vec::Vec;

use crate::{ClassDeclarationFact, FamilyResult, HotspotRange, Metrics, SyntaxGap, TypeFact};

use super::aggregation::{Evidence, Family, SelectedEvidence, finish};
use super::complexity::decimal;
use super::{Context, Origin, analyzer_failed};

struct Measurement<'a> {
    declarations: Vec<&'a ClassDeclarationFact>,
    blockers: Vec<&'static str>,
    edits: Option<usize>,
    parameters: i32,
    lines: i32,
    edit_penalty: Option<Penalty>,
    constructor_penalty: Penalty,
    length_penalty: Penalty,
}

pub(super) fn evaluate(context: &Context<'_>) -> FamilyResult {
    let mut classes = BTreeMap::<_, Vec<_>>::new();
    for declaration in &context.input.facts.class_declarations {
        let group = classes.entry(declaration.id.as_str()).or_default();
        if !group.contains(&declaration) {
            group.push(declaration);
        }
    }
    classes.retain(|_, group| {
        group.iter().any(|declaration| {
            context
                .selected
                .contains(declaration.location.file.as_str())
        })
    });
    let measurements: BTreeMap<_, _> = classes
        .into_iter()
        .map(|(id, group)| (id, measure(group, context)))
        .collect();
    let types: Vec<_> = measurements
        .values()
        .flat_map(|item| item.declarations.iter())
        .map(|declaration| TypeFact {
            id: declaration.id.clone(),
            language: declaration.language.clone(),
            location: declaration.location.clone(),
            ..TypeFact::default()
        })
        .collect();
    let touched = |item: &TypeFact| context.includes(&item.location);
    let aggregate = |selected: &SelectedEvidence<'_>| {
        let item = &measurements[selected.type_id];
        Evidence {
            primary: true,
            static_for: false,
            blockers: item.blockers.iter().map(|value| (*value).into()).collect(),
            static_blockers: Vec::new(),
            metrics: item.metrics(),
        }
    };
    let calculate = |ids: &[&str]| {
        ids.iter()
            .map(|id| measurements[id].score())
            .fold(10.0, f64::min)
    };
    let mut family = Family::new("hotspots", types.iter().collect());
    family
        .diagnostics
        .extend(context.input.hotspot_diagnostic.cloned());
    family.incomplete =
        !family.diagnostics.is_empty() && !measurements.is_empty()
            || context.input.facts.diagnostics.iter().any(analyzer_failed)
            || context.input.facts.syntax_gaps.iter().any(|gap| {
                context.selected.contains(gap.file.as_str()) && includes_syntax_gap(gap)
            });
    family.includes_syntax_gap = &includes_syntax_gap;
    family.include_touched_declaration = &touched;
    family.aggregate = &aggregate;
    family.calculate_primary_score = Some(&calculate);
    for (&id, item) in &measurements {
        if item.blockers.is_empty() && item.score() < 7.0 {
            let score = decimal(item.score(), 2);
            let edits = item.edits.expect("unblocked history");
            family.findings.push(context.finding("hotspots.change", id,
                format!("Change hotspot score {score}/10 from {edits} edit commits, {} constructor parameters and {} class lines.", item.parameters, item.lines),
                "Review recent edits and look for responsibilities that can change independently.", 0,
                item.declarations.iter().map(|declaration| Origin::new(id, &declaration.location)).collect()));
        }
    }
    finish(context, family)
}

fn includes_syntax_gap(gap: &SyntaxGap) -> bool {
    gap.unknown_entities && gap.code != "csharp.unmodeled_executable"
}

fn measure<'a>(
    declarations: Vec<&'a ClassDeclarationFact>,
    context: &Context<'_>,
) -> Measurement<'a> {
    let locations: BTreeSet<_> = declarations
        .iter()
        .map(|declaration| &declaration.location)
        .collect();
    let lines = locations
        .iter()
        .map(|location| location.end_line - location.start_line + 1)
        .sum();
    let parameters = declarations
        .iter()
        .map(|declaration| declaration.constructor_parameters)
        .max()
        .expect("class has declaration");
    let edits = context
        .input
        .hotspot_edits
        .filter(|_| context.input.hotspot_diagnostic.is_none())
        .map(|history| {
            locations
                .iter()
                .filter_map(|location| history.get(&location.file))
                .flat_map(|edits| edits.iter())
                .collect::<BTreeSet<_>>()
                .len()
        });
    let mut blockers = Vec::new();
    if !declarations.iter().all(|declaration| declaration.complete) {
        blockers.push("syntax.incomplete");
    }
    if edits.is_none() {
        blockers.push("hotspots.history_unavailable");
    }
    let settings = context.input.config.hotspots;
    let edit_penalty = edits.map(|count| {
        Penalty::new(
            i32::try_from(count).unwrap_or(i32::MAX),
            settings.edit_commits,
            5,
        )
    });
    let constructor_penalty = Penalty::new(parameters, settings.constructor_parameters, 3);
    let length_penalty = Penalty::new(lines, settings.class_lines, 2);
    Measurement {
        declarations,
        blockers,
        edits,
        parameters,
        lines,
        edit_penalty,
        constructor_penalty,
        length_penalty,
    }
}

impl Measurement<'_> {
    fn score(&self) -> f64 {
        let edits = self.edit_penalty.unwrap_or(Penalty {
            numerator: 0,
            denominator: 1,
        });
        let constructor = self.constructor_penalty;
        let length = self.length_penalty;
        let denominator = edits.denominator * constructor.denominator * length.denominator;
        let numerator = 10 * denominator
            - edits.numerator * constructor.denominator * length.denominator
            - constructor.numerator * edits.denominator * length.denominator
            - length.numerator * edits.denominator * constructor.denominator;
        // Exact rational calculation preserves the decimal midpoint rule.
        let hundredths = (200 * numerator + denominator) / (2 * denominator);
        hundredths as f64 / 100.0
    }

    fn metrics(&self) -> Metrics {
        [
            ("editCommits".into(), self.edits.map(|count| count as f64)),
            (
                "constructorParameters".into(),
                Some(f64::from(self.parameters)),
            ),
            ("classLines".into(), Some(f64::from(self.lines))),
            ("editPenalty".into(), self.edit_penalty.map(Penalty::value)),
            (
                "constructorPenalty".into(),
                Some(self.constructor_penalty.value()),
            ),
            ("lengthPenalty".into(), Some(self.length_penalty.value())),
        ]
        .into()
    }
}

#[derive(Clone, Copy)]
struct Penalty {
    numerator: i128,
    denominator: i128,
}

impl Penalty {
    fn new(value: i32, range: HotspotRange, cap: i128) -> Self {
        let lower = i128::from(range.lower);
        let width = i128::from(range.upper) - lower;
        Self {
            numerator: cap * (i128::from(value) - lower).clamp(0, width),
            denominator: width,
        }
    }

    fn value(self) -> f64 {
        self.numerator as f64 / self.denominator as f64
    }
}
