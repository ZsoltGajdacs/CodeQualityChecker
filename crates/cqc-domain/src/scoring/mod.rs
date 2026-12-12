mod aggregation;
mod complexity;
mod dependencies;
mod duplication;
mod hotspots;
mod tests;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::Cell;
use core::cmp::Ordering;

use crate::{Diagnostic, FamilyResult, Finding, Location, MethodFact, ScoringInput, TypeFact};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScoringCancelled;

pub fn score(input: &ScoringInput<'_>, hash: &dyn Fn(&str) -> String) -> Vec<FamilyResult> {
    score_with_control(input, hash, &|| false).expect("scoring without cancellation")
}

pub fn score_with_control(
    input: &ScoringInput<'_>,
    hash: &dyn Fn(&str) -> String,
    should_stop: &dyn Fn() -> bool,
) -> Result<Vec<FamilyResult>, ScoringCancelled> {
    if should_stop() {
        return Err(ScoringCancelled);
    }
    let context = Context::new(input, hash, should_stop);
    let mut families = input.families.to_vec();
    families.sort_unstable_by(|left, right| ordinal(left, right));
    families.dedup();
    let mut results = Vec::new();
    for family in families {
        if context.interrupted() {
            return Err(ScoringCancelled);
        }
        let result = match family {
            "code" if input.source_only => complexity::structural(&context),
            "code" => complexity::production(&context),
            "duplication" => duplication::evaluate(&context),
            "hotspots" => hotspots::evaluate(&context),
            "tests" => tests::evaluate(&context),
            "dependencies" => dependencies::evaluate(&context),
            _ => continue,
        };
        if !input.source_only || input.families.len() == 1 || result.status != "notApplicable" {
            results.push(result);
        }
    }
    if context.interrupted() {
        Err(ScoringCancelled)
    } else {
        Ok(results)
    }
}

fn ordinal(left: &str, right: &str) -> Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

fn locations(left: &Location, right: &Location) -> Ordering {
    ordinal(&left.file, &right.file)
        .then_with(|| left.start_line.cmp(&right.start_line))
        .then_with(|| left.end_line.cmp(&right.end_line))
}

fn diagnostic(code: &str, message: &str) -> Diagnostic {
    Diagnostic {
        code: code.into(),
        message: message.into(),
        ..Diagnostic::default()
    }
}

fn analyzer_failed(diagnostic: &Diagnostic) -> bool {
    diagnostic.is_analyzer_failure || diagnostic.code == "analyzer_failed"
}

fn type_syntax(type_fact: &TypeFact) -> bool {
    type_fact
        .evidence
        .as_ref()
        .is_some_and(|evidence| evidence.syntax)
}

#[derive(Clone, Copy)]
struct Executable<'a> {
    id: &'a str,
    type_id: &'a str,
    language: &'a str,
    location: &'a Location,
    complexity: i32,
    fingerprints: &'a [String],
    node_count: i32,
    duplication_lines: Option<i32>,
    source_identity: Option<&'a str>,
    syntax: bool,
    method: Option<&'a MethodFact>,
}

impl<'a> Executable<'a> {
    fn from_method(method: &'a MethodFact) -> Self {
        Self {
            id: &method.id,
            type_id: &method.type_id,
            language: &method.language,
            location: &method.location,
            complexity: method.complexity,
            fingerprints: &method.fingerprints,
            node_count: method.node_count,
            duplication_lines: method.duplication_lines,
            source_identity: method.source_identity.as_deref(),
            syntax: method
                .evidence
                .as_ref()
                .is_some_and(|evidence| evidence.syntax),
            method: Some(method),
        }
    }
}

struct Structure<'a> {
    unknown_files: BTreeSet<&'a str>,
    blocked_types: BTreeSet<&'a str>,
    incomplete_languages: BTreeSet<&'a str>,
    unavailable_selected_files: BTreeSet<&'a str>,
    has_incomplete_selected_language: bool,
}

impl<'a> Structure<'a> {
    fn new(input: &ScoringInput<'a>) -> Self {
        let facts = input.facts;
        let failed_languages: BTreeSet<_> = facts
            .diagnostics
            .iter()
            .filter(|item| analyzer_failed(item))
            .filter_map(|item| item.language.as_deref())
            .collect();
        let unknown_files: BTreeSet<_> = facts
            .syntax_gaps
            .iter()
            .filter(|gap| gap.unknown_entities)
            .map(|gap| gap.file.as_str())
            .collect();
        let blocked_types = facts
            .syntax_gaps
            .iter()
            .filter_map(|gap| gap.type_id.as_deref())
            .collect();
        let incomplete_languages: BTreeSet<_> = facts
            .syntax_gaps
            .iter()
            .map(|gap| gap.language.as_str())
            .chain(failed_languages.iter().copied())
            .chain(
                facts
                    .methods
                    .iter()
                    .filter(|method| {
                        !method
                            .evidence
                            .as_ref()
                            .is_some_and(|evidence| evidence.syntax)
                    })
                    .map(|method| method.language.as_str()),
            )
            .chain(
                facts
                    .types
                    .iter()
                    .filter(|item| !type_syntax(item))
                    .map(|item| item.language.as_str()),
            )
            .collect();
        let unavailable_selected_files: BTreeSet<_> = input
            .selected_files
            .iter()
            .map(String::as_str)
            .filter(|file| {
                unknown_files.contains(file) || has_language(input, file, &failed_languages)
            })
            .collect();
        let has_incomplete_selected_language = !unavailable_selected_files.is_empty()
            || input
                .selected_files
                .iter()
                .any(|file| has_language(input, file, &incomplete_languages));
        Self {
            unknown_files,
            blocked_types,
            incomplete_languages,
            unavailable_selected_files,
            has_incomplete_selected_language,
        }
    }

    fn type_syntax(&self, item: &TypeFact) -> bool {
        type_syntax(item)
            && !self.unknown_files.contains(item.location.file.as_str())
            && !self.blocked_types.contains(item.id.as_str())
    }
}

fn has_language(input: &ScoringInput<'_>, file: &str, languages: &BTreeSet<&str>) -> bool {
    input
        .source_languages
        .get(file)
        .is_some_and(|language| languages.contains(language.as_str()))
}

struct Context<'a> {
    input: &'a ScoringInput<'a>,
    hash: &'a dyn Fn(&str) -> String,
    should_stop: &'a dyn Fn() -> bool,
    cancelled: Cell<bool>,
    methods: Vec<&'a MethodFact>,
    executables: Vec<Executable<'a>>,
    types_by_id: BTreeMap<&'a str, Vec<&'a TypeFact>>,
    structure: Structure<'a>,
    selected: BTreeSet<&'a str>,
}

impl<'a> Context<'a> {
    fn new(
        input: &'a ScoringInput<'a>,
        hash: &'a dyn Fn(&str) -> String,
        should_stop: &'a dyn Fn() -> bool,
    ) -> Self {
        let mut methods: Vec<_> = input.facts.methods.iter().collect();
        methods.sort_by(|left, right| {
            ordinal(&left.id, &right.id)
                .then_with(|| ordinal(&left.location.file, &right.location.file))
        });
        let executables = methods
            .iter()
            .copied()
            .map(Executable::from_method)
            .chain(input.facts.executables.iter().map(|executable| Executable {
                id: &executable.id,
                type_id: &executable.type_id,
                language: &executable.language,
                location: &executable.location,
                complexity: executable.complexity,
                fingerprints: &executable.fingerprints,
                node_count: executable.node_count,
                duplication_lines: executable.duplication_lines,
                source_identity: executable.source_identity.as_deref(),
                syntax: true,
                method: None,
            }))
            .collect();
        let mut types_by_id = BTreeMap::<_, Vec<_>>::new();
        for item in &input.facts.types {
            types_by_id.entry(item.id.as_str()).or_default().push(item);
        }
        let selected = input.selected_files.iter().map(String::as_str).collect();
        Self {
            input,
            hash,
            should_stop,
            cancelled: Cell::new(false),
            methods,
            executables,
            types_by_id,
            structure: Structure::new(input),
            selected,
        }
    }

    fn interrupted(&self) -> bool {
        if self.cancelled.get() || (self.should_stop)() {
            self.cancelled.set(true);
            return true;
        }
        false
    }

    fn includes(&self, location: &Location) -> bool {
        self.input.changed.is_none_or(|scope| {
            scope
                .get(&location.file)
                .is_some_and(|file| file.includes(location))
        })
    }

    fn whole_file(&self, location: &Location) -> bool {
        self.input
            .changed
            .and_then(|scope| scope.get(&location.file))
            .is_some_and(|file| file.whole_file)
    }

    fn finding<'b>(
        &self,
        rule: &str,
        key: &str,
        message: String,
        advice: &str,
        deduction: i32,
        origins: Vec<Origin<'b>>,
    ) -> LocatedFinding<'b> {
        create_finding(self.hash, rule, key, message, advice, deduction, origins)
    }
}

#[derive(Clone, Copy)]
struct Origin<'a> {
    type_id: &'a str,
    location: &'a Location,
    touch_range: Option<&'a Location>,
}

impl<'a> Origin<'a> {
    fn new(type_id: &'a str, location: &'a Location) -> Self {
        Self {
            type_id,
            location,
            touch_range: None,
        }
    }
}

struct LocatedFinding<'a> {
    finding: Finding,
    origins: Vec<Origin<'a>>,
}

fn create_finding<'a>(
    hash: &dyn Fn(&str) -> String,
    rule: &str,
    key: &str,
    message: String,
    advice: &str,
    deduction: i32,
    origins: Vec<Origin<'a>>,
) -> LocatedFinding<'a> {
    let entity_ids = sorted_strings(origins.iter().map(|origin| origin.type_id));
    let mut ordered: Vec<_> = origins
        .iter()
        .map(|origin| origin.location.clone())
        .collect();
    ordered.sort_by(locations);
    ordered.dedup();
    LocatedFinding {
        finding: Finding {
            id: hash(&format!("{rule}|{key}")),
            rule: rule.into(),
            message,
            advice: advice.into(),
            entity_ids,
            locations: ordered,
            deduction,
            ..Finding::default()
        },
        origins,
    }
}

fn sorted_strings<'a>(items: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut ordered: Vec<_> = items.into_iter().collect();
    ordered.sort_unstable_by(|left, right| ordinal(left, right));
    ordered.dedup();
    ordered.into_iter().map(ToString::to_string).collect()
}
