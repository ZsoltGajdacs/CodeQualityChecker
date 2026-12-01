use std::collections::{BTreeMap, BTreeSet};

use cqc_domain::{
    AnalysisFacts, Diagnostic, FamilyResult, Finding, SonarScan, SonarViolation, SyntaxGap,
};

use super::{AnalyzeOptions, AnalyzerRequest, Changes, ReviewIo};
use crate::{DiscoveryControl, DiscoveryError, Language, ProjectSnapshot};

const ANALYZERS: &[Language] = &[Language::CSharp, Language::Java, Language::TypeScript];

pub(super) struct FactQuery<'a> {
    pub snapshot: &'a ProjectSnapshot,
    pub options: AnalyzeOptions<'a>,
    pub source_languages: &'a BTreeMap<String, String>,
    pub control: &'a DiscoveryControl,
}

impl FactQuery<'_> {
    fn has_language(&self, language: Language) -> bool {
        self.source_languages
            .values()
            .any(|owner| owner == language.as_str())
    }

    fn sonar_for(&self, language: Language) -> bool {
        self.options.run_sonar
            && language != Language::Java
            && self.snapshot.selected_files.iter().any(|path| {
                self.source_languages
                    .get(path)
                    .is_some_and(|owner| owner == language.as_str())
            })
    }

    fn selected_languages(&self) -> BTreeSet<&String> {
        self.snapshot
            .selected_files
            .iter()
            .filter_map(|file| self.source_languages.get(file))
            .collect()
    }
}

pub(super) fn collect_facts(
    io: &dyn ReviewIo,
    query: &FactQuery<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<AnalysisFacts, DiscoveryError> {
    let mut combined = AnalysisFacts {
        schema_version: "2".into(),
        semantic_complete: true,
        ..AnalysisFacts::default()
    };
    for &language in ANALYZERS
        .iter()
        .filter(|&&language| query.has_language(language))
    {
        let facts = analyze(io, language, query, diagnostics)?;
        combined.append(facts);
    }
    Ok(combined)
}

fn analyze(
    io: &dyn ReviewIo,
    language: Language,
    query: &FactQuery<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<AnalysisFacts, DiscoveryError> {
    let options = AnalyzeOptions {
        run_sonar: query.sonar_for(language),
        ..query.options
    };
    let name = language.as_str();
    let mut facts = match io.analyze(AnalyzerRequest {
        language,
        snapshot: query.snapshot,
        options,
        control: query.control,
    }) {
        Ok(facts) => qualify_result(facts, name, options.source_only),
        Err(error @ (DiscoveryError::Cancelled | DiscoveryError::TimedOut)) => return Err(error),
        Err(error) => {
            let failure = analyzer_failed(name, &error.to_string());
            if !options.source_only {
                diagnostics.push(failure.clone());
            }
            AnalysisFacts {
                diagnostics: vec![failure],
                ..AnalysisFacts::default()
            }
        }
    };
    if options.run_sonar {
        facts.sonar.get_or_insert_with(|| missing_sonar(name));
    } else {
        facts.sonar = None;
    }
    Ok(facts)
}

fn qualify_result(mut facts: AnalysisFacts, name: &str, source_only: bool) -> AnalysisFacts {
    let missing_semantic_facts = !facts.semantic_complete && facts.types.is_empty();
    if !source_only && missing_semantic_facts {
        facts.diagnostics.push(analyzer_failed(name,
            "No analyzable types were produced. Check language diagnostics and installed analyzer runtimes."));
    }
    qualify(&mut facts, name);
    facts
}

fn analyzer_failed(language: &str, message: &str) -> Diagnostic {
    Diagnostic {
        code: "analyzer_failed".into(),
        message: message.into(),
        language: Some(language.into()),
        ..Diagnostic::default()
    }
}

fn missing_sonar(language: &str) -> SonarScan {
    SonarScan {
        violations: Vec::new(),
        diagnostics: vec![Diagnostic {
            code: "sonar.analysis_unavailable".into(),
            message: "The language adapter did not produce Sonar findings or scan status.".into(),
            language: Some(language.into()),
            ..Diagnostic::default()
        }],
    }
}

fn qualify(facts: &mut AnalysisFacts, language: &str) {
    let qualify = |id: &mut String| *id = format!("{language}:{id}");
    for record in &mut facts.types {
        qualify(&mut record.id);
    }
    for record in &mut facts.class_declarations {
        qualify(&mut record.id);
    }
    for record in &mut facts.methods {
        qualify(&mut record.id);
        qualify(&mut record.type_id);
        record.calls.iter_mut().for_each(qualify);
    }
    for record in &mut facts.executables {
        qualify(&mut record.id);
        qualify(&mut record.type_id);
    }
    for record in &mut facts.syntax_gaps {
        record.type_id.iter_mut().for_each(qualify);
    }
    for record in &mut facts.dependencies {
        qualify(&mut record.from);
        qualify(&mut record.to);
    }
}

trait MergeFacts {
    fn append(&mut self, other: AnalysisFacts);
}

impl MergeFacts for AnalysisFacts {
    fn append(&mut self, other: AnalysisFacts) {
        self.types.extend(other.types);
        self.methods.extend(other.methods);
        self.dependencies.extend(other.dependencies);
        self.diagnostics.extend(other.diagnostics);
        self.contexts.extend(other.contexts);
        self.syntax_gaps.extend(other.syntax_gaps);
        self.executables.extend(other.executables);
        self.class_declarations.extend(other.class_declarations);
        self.semantic_complete &= other.semantic_complete;
        if let Some(addition) = other.sonar {
            let current = self.sonar.get_or_insert_with(SonarScan::default);
            current.violations.extend(addition.violations);
            for item in addition.diagnostics {
                if !current.diagnostics.contains(&item) {
                    current.diagnostics.push(item);
                }
            }
        }
    }
}

type DiagnosticKey<'a> = (&'a str, Option<&'a str>, Option<&'a str>);

fn diagnostic_key(diagnostic: &Diagnostic) -> DiagnosticKey<'_> {
    (
        &diagnostic.code,
        diagnostic.file.as_deref(),
        diagnostic.language.as_deref(),
    )
}

fn gap_key(gap: &SyntaxGap) -> DiagnosticKey<'_> {
    (
        gap.diagnostic_code.as_deref().unwrap_or(&gap.code),
        Some(&gap.file),
        Some(&gap.language),
    )
}

pub(super) fn structural_diagnostics(
    facts: &AnalysisFacts,
    query: &FactQuery<'_>,
) -> Vec<Diagnostic> {
    let source_only = query.options.source_only;
    let projected: BTreeSet<_> = facts.syntax_gaps.iter().map(gap_key).collect();
    let mut diagnostics: Vec<_> = facts
        .diagnostics
        .iter()
        .filter(|diagnostic| {
            if source_only {
                diagnostic.is_analyzer_failure || diagnostic.code == "analyzer_failed"
            } else {
                !projected.contains(&diagnostic_key(diagnostic))
            }
        })
        .cloned()
        .collect();
    diagnostics.extend(project_gaps(facts, source_only));
    if source_only {
        let selected = query.selected_languages();
        diagnostics.retain(|diagnostic| {
            diagnostic
                .language
                .as_ref()
                .is_none_or(|language| selected.contains(language))
        });
    }
    let mut unique = Vec::new();
    for item in diagnostics {
        if !unique.contains(&item) {
            unique.push(item);
        }
    }
    unique
}

fn project_gaps(facts: &AnalysisFacts, source_only: bool) -> Vec<Diagnostic> {
    let mut reported: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for diagnostic in &facts.diagnostics {
        reported
            .entry(diagnostic_key(diagnostic))
            .or_default()
            .push(diagnostic);
    }
    let mut diagnostics = Vec::new();
    for gap in &facts.syntax_gaps {
        match reported.get(&gap_key(gap)) {
            Some(matching) => diagnostics.extend(
                matching
                    .iter()
                    .map(|item| describe_gap(gap, Some(item), source_only)),
            ),
            None => diagnostics.push(describe_gap(gap, None, source_only)),
        }
    }
    diagnostics
}

fn describe_gap(gap: &SyntaxGap, reported: Option<&Diagnostic>, source_only: bool) -> Diagnostic {
    let mut result = reported.cloned().unwrap_or_else(|| Diagnostic {
        code: gap.code.clone(),
        message: "Source structure could not be fully analyzed.".into(),
        file: Some(gap.file.clone()),
        language: Some(gap.language.clone()),
        ..Diagnostic::default()
    });
    if source_only {
        result.code.clone_from(&gap.code);
    }
    if let Some(message) = &gap.message {
        result.message.clone_from(message);
    }
    if result.location.is_none() {
        result.location.clone_from(&gap.location);
    }
    if result.construct.is_none() {
        result.construct.clone_from(&gap.construct);
    }
    result
}

pub(super) fn sonar_result(
    scan: &SonarScan,
    snapshot: &ProjectSnapshot,
    changes: Option<&Changes>,
    io: &dyn ReviewIo,
) -> FamilyResult {
    let selected: BTreeSet<_> = snapshot.selected_files.iter().collect();
    let mut violations: Vec<_> = scan
        .violations
        .iter()
        .filter(|item| {
            selected.contains(&item.location.file)
                && changes.is_none_or(|changes| {
                    changes
                        .files
                        .get(&item.location.file)
                        .is_some_and(|file| file.includes(&item.location))
                })
        })
        .collect();
    violations.sort_by(|left, right| sonar_order(left, right));
    violations.dedup();
    let findings = violations
        .into_iter()
        .map(|item| Finding {
            id: format!("sonar:{}", io.sonar_fingerprint(item)),
            rule: item.rule.clone(),
            message: item.message.clone(),
            locations: vec![item.location.clone()],
            severity: Some(item.severity.clone()),
            start_column: item.start_column,
            end_column: item.end_column,
            ..Finding::default()
        })
        .collect();
    FamilyResult {
        family: "sonar".into(),
        status: if scan.diagnostics.is_empty() {
            "complete"
        } else {
            "incomplete"
        }
        .into(),
        diagnostics: scan.diagnostics.clone(),
        findings,
        ..FamilyResult::default()
    }
}

fn sonar_order(left: &SonarViolation, right: &SonarViolation) -> std::cmp::Ordering {
    let position = |item: &SonarViolation| {
        (
            item.location.start_line,
            item.start_column,
            item.location.end_line,
            item.end_column,
        )
    };
    left.location
        .file
        .encode_utf16()
        .cmp(right.location.file.encode_utf16())
        .then_with(|| position(left).cmp(&position(right)))
        .then_with(|| left.rule.encode_utf16().cmp(right.rule.encode_utf16()))
        .then_with(|| {
            left.message
                .encode_utf16()
                .cmp(right.message.encode_utf16())
        })
        .then_with(|| {
            left.severity
                .encode_utf16()
                .cmp(right.severity.encode_utf16())
        })
}
