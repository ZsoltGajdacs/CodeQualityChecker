use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use cqc_domain::{
    self as domain, AnalysisFacts, ChangeScope, HotspotEdits, MethodCoverage, ScoringInput,
    SonarViolation,
};
pub use cqc_domain::{AssessmentResult, Diagnostic, EntityScore, FamilyResult, Finding, Location};

use crate::{
    Discovery, DiscoveryControl, DiscoveryError, DiscoveryRequest, Language, ProjectSnapshot,
};

const REVIEW_FAMILIES: &[&str] = &["code", "dependencies", "duplication", "hotspots", "tests"];
const STRUCTURAL_FAMILIES: &[&str] = &["code", "duplication", "hotspots"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReviewKind {
    Project,
    Uncommitted,
    All,
    Dependencies,
    Duplication,
    Hotspots,
    Tests,
}

pub struct ReviewRequest {
    pub discovery: DiscoveryRequest,
    pub kind: ReviewKind,
    pub execute: bool,
    pub report_path: Option<std::path::PathBuf>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EvidenceMode {
    SourceOnly,
    Cached,
    Execute,
}

impl ReviewKind {
    pub const fn mode(self, execute: bool) -> EvidenceMode {
        if matches!(self, Self::Hotspots) {
            EvidenceMode::SourceOnly
        } else if execute {
            EvidenceMode::Execute
        } else if matches!(self, Self::Project | Self::Uncommitted) {
            EvidenceMode::SourceOnly
        } else {
            EvidenceMode::Cached
        }
    }

    fn families(self, mode: EvidenceMode) -> &'static [&'static str] {
        match self {
            Self::All => REVIEW_FAMILIES,
            Self::Project | Self::Uncommitted if mode == EvidenceMode::SourceOnly => {
                STRUCTURAL_FAMILIES
            }
            Self::Project | Self::Uncommitted => REVIEW_FAMILIES,
            Self::Dependencies => &["dependencies"],
            Self::Duplication => &["duplication"],
            Self::Tests => &["tests"],
            Self::Hotspots => &["hotspots"],
        }
    }

    fn runs_sonar(self, mode: EvidenceMode) -> bool {
        mode == EvidenceMode::Execute
            && matches!(self, Self::All | Self::Project | Self::Uncommitted)
    }
}

pub struct ReviewOutput {
    pub snapshot: ProjectSnapshot,
    pub kind: ReviewKind,
    pub mode: EvidenceMode,
    pub scope: &'static str,
    pub configuration_fingerprint: String,
    pub families: Vec<FamilyResult>,
    pub diagnostics: Vec<Diagnostic>,
    pub history: Option<HotspotWindow>,
}

#[derive(PartialEq, Eq)]
pub struct Changes {
    pub revision: Option<String>,
    pub files: ChangeScope,
}

pub struct HotspotWindow {
    pub head: String,
    pub from_utc: String,
    pub through_utc: String,
}

#[derive(Default)]
pub struct History {
    pub window: Option<HotspotWindow>,
    pub edits: HotspotEdits,
    pub diagnostic: Option<Diagnostic>,
}

#[derive(Clone, Copy)]
pub struct AnalyzeOptions<'a> {
    pub source_only: bool,
    pub run_sonar: bool,
    pub references: Option<&'a Path>,
}

pub trait ReviewIo: Send + Sync + 'static {
    fn project_key(&self, root: &Path) -> Result<std::path::PathBuf, DiscoveryError>;
    fn changes(
        &self,
        snapshot: &ProjectSnapshot,
        control: &DiscoveryControl,
    ) -> Result<Changes, DiscoveryError>;
    fn history(
        &self,
        snapshot: &ProjectSnapshot,
        changes: Option<&Changes>,
        control: &DiscoveryControl,
    ) -> Result<History, DiscoveryError>;
    fn start_evidence(
        &self,
        request: EvidenceRequest<'_>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Result<Box<dyn ReviewEvidence>, DiscoveryError>;
    fn analyze(&self, request: AnalyzerRequest<'_>) -> Result<AnalysisFacts, DiscoveryError>;
    fn hash(&self, text: &str) -> String;
    fn sonar_fingerprint(&self, violation: &SonarViolation) -> String;
}

pub struct AnalyzerRequest<'a> {
    pub language: Language,
    pub snapshot: &'a ProjectSnapshot,
    pub options: AnalyzeOptions<'a>,
    pub control: &'a DiscoveryControl,
}

pub struct EvidenceRequest<'a> {
    pub snapshot: &'a ProjectSnapshot,
    pub mode: EvidenceMode,
    pub control: &'a DiscoveryControl,
}

pub trait ReviewEvidence {
    fn references(&self) -> Option<&Path>;
    fn collect_coverage(
        &mut self,
        input: CoverageInput<'_>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Result<Vec<MethodCoverage>, DiscoveryError>;
    fn publish(&self, control: &DiscoveryControl) -> Result<(), DiscoveryError>;
}

pub struct CoverageInput<'a> {
    pub snapshot: &'a ProjectSnapshot,
    pub facts: &'a AnalysisFacts,
    pub report_path: Option<&'a Path>,
    pub control: &'a DiscoveryControl,
}

pub fn review(
    discovery: &dyn Discovery,
    io: &dyn ReviewIo,
    request: &ReviewRequest,
    control: &DiscoveryControl,
) -> Result<ReviewOutput, DiscoveryError> {
    let key = io.project_key(&request.discovery.root)?;
    let _lease = gate::acquire(key, control)?;
    let kind = request.kind;
    let mode = kind.mode(request.execute);
    let source_only = mode == EvidenceMode::SourceOnly;
    let snapshot = discovery.discover_with_control(&request.discovery, control)?;
    let diagnostics = discovery_diagnostics(&snapshot, source_only);
    let configuration_fingerprint = snapshot.configuration_fingerprint.clone();
    let output = ReviewOutput {
        snapshot,
        kind,
        mode,
        scope: request.discovery.scope.as_str(),
        configuration_fingerprint,
        families: Vec::new(),
        diagnostics,
        history: None,
    };
    if kind == ReviewKind::Uncommitted && output.snapshot.selected_files.is_empty() {
        return Ok(output);
    }
    Scanning {
        discovery,
        io,
        request,
        control,
    }
    .run(output)
}

struct Scanning<'a> {
    discovery: &'a dyn Discovery,
    io: &'a dyn ReviewIo,
    request: &'a ReviewRequest,
    control: &'a DiscoveryControl,
}

impl Scanning<'_> {
    fn run(&self, mut output: ReviewOutput) -> Result<ReviewOutput, DiscoveryError> {
        let snapshot = &output.snapshot;
        let mode = output.mode;
        let changes = (output.kind == ReviewKind::Uncommitted)
            .then(|| self.io.changes(snapshot, self.control))
            .transpose()?;
        let families = output.kind.families(mode);
        let history = if families.contains(&"hotspots") && !snapshot.selected_files.is_empty() {
            self.io.history(snapshot, changes.as_ref(), self.control)?
        } else {
            History::default()
        };
        let preparation = EvidenceRequest {
            snapshot,
            mode,
            control: self.control,
        };
        let mut evidence = self
            .io
            .start_evidence(preparation, &mut output.diagnostics)?;
        if mode == EvidenceMode::Execute {
            self.verify_snapshot(snapshot, "execution")?;
        }
        let languages = source_languages(&snapshot.files);
        let query = FactQuery {
            snapshot,
            source_languages: &languages,
            options: AnalyzeOptions {
                source_only: mode == EvidenceMode::SourceOnly,
                run_sonar: output.kind.runs_sonar(mode),
                references: evidence.references(),
            },
            control: self.control,
        };
        let facts = collect_facts(self.io, &query, &mut output.diagnostics)?;
        output
            .diagnostics
            .extend(structural_diagnostics(&facts, &query));
        let input = CoverageInput {
            snapshot,
            facts: &facts,
            report_path: self.request.report_path.as_deref(),
            control: self.control,
        };
        let coverage = evidence.collect_coverage(input, &mut output.diagnostics)?;
        let evaluation = ScoringInput {
            facts: &facts,
            selected_files: &snapshot.selected_files,
            source_languages: &languages,
            changed: changes.as_ref().map(|changes| &changes.files),
            config: &snapshot.quality_config,
            families,
            source_only: mode == EvidenceMode::SourceOnly,
            coverage: &coverage,
            hotspot_edits: history.window.as_ref().map(|_| &history.edits),
            hotspot_diagnostic: history.diagnostic.as_ref(),
        };
        output.families = self.evaluate(&evaluation, snapshot, changes.as_ref())?;
        self.complete_evidence(snapshot, changes, evidence.as_ref())?;
        classify(snapshot, &mut output.diagnostics);
        for family in &mut output.families {
            classify(snapshot, &mut family.diagnostics);
        }
        output.history = history.window;
        Ok(output)
    }

    fn evaluate(
        &self,
        input: &ScoringInput<'_>,
        snapshot: &ProjectSnapshot,
        changes: Option<&Changes>,
    ) -> Result<Vec<FamilyResult>, DiscoveryError> {
        self.control.check()?;
        let mut families =
            domain::score_with_control(input, &|payload| self.io.hash(payload), &|| {
                self.control.check().is_err()
            })
            .map_err(|_| {
                self.control
                    .check()
                    .err()
                    .unwrap_or(DiscoveryError::Cancelled)
            })?;
        if let Some(sonar) = &input.facts.sonar {
            families.push(sonar_result(sonar, snapshot, changes, self.io));
        }
        Ok(families)
    }

    fn complete_evidence(
        &self,
        snapshot: &ProjectSnapshot,
        changes: Option<Changes>,
        evidence: &dyn ReviewEvidence,
    ) -> Result<(), DiscoveryError> {
        let verified = self.verify_snapshot(snapshot, "analysis")?;
        if let Some(changes) = changes
            && changes != self.io.changes(&verified, self.control)?
        {
            return Err(invalid(
                "Git scope changed during analysis. No scores are accepted; rerun against a stable snapshot.",
            ));
        }
        self.control.check()?;
        evidence.publish(self.control)
    }

    fn verify_snapshot(
        &self,
        initial: &ProjectSnapshot,
        phase: &str,
    ) -> Result<ProjectSnapshot, DiscoveryError> {
        let fresh = self
            .discovery
            .discover_with_control(&self.request.discovery, self.control)?;
        if fresh.source_fingerprint != initial.source_fingerprint {
            let message = if phase == "execution" {
                "Source/build inputs changed during execution. Evidence is not accepted; rerun against a stable snapshot."
            } else {
                "Source/build inputs changed during analysis. No scores are accepted; rerun against a stable snapshot."
            };
            return Err(invalid(message));
        }
        Ok(fresh)
    }
}

fn invalid(message: &str) -> DiscoveryError {
    DiscoveryError::InvalidRequest(message.to_owned())
}

fn source_languages(files: &[String]) -> BTreeMap<String, String> {
    files
        .iter()
        .filter_map(|file| {
            let extension = Path::new(file).extension()?.to_str()?.to_ascii_lowercase();
            let language = match extension.as_str() {
                "cs" => "csharp",
                "java" => "java",
                "ts" | "tsx" => "typescript",
                _ => return None,
            };
            Some((file.clone(), language.to_owned()))
        })
        .collect()
}

fn discovery_diagnostics(snapshot: &ProjectSnapshot, source_only: bool) -> Vec<Diagnostic> {
    snapshot
        .diagnostics
        .iter()
        .filter(|item| !source_only || item.code != "unsupported_integration")
        .map(|item| Diagnostic {
            code: item.code.into(),
            message: item.message.clone(),
            file: item.file.clone(),
            language: item.language.map(|lang| lang.as_str().into()),
            scope: Some(item.scope.as_str().into()),
            extension: item.extension.clone(),
            ..Diagnostic::default()
        })
        .collect()
}

fn classify(snapshot: &ProjectSnapshot, diagnostics: &mut [Diagnostic]) {
    let files: BTreeSet<_> = snapshot.files.iter().collect();
    let selected: BTreeSet<_> = snapshot.selected_files.iter().collect();
    for diagnostic in diagnostics.iter_mut() {
        let scope = match diagnostic.file.as_ref() {
            Some(path) if selected.contains(path) => "selected",
            Some(path) if files.contains(path) => "context",
            _ => "project",
        };
        diagnostic.scope = Some(scope.into());
    }
    diagnostics.sort_by(|left, right| {
        (left.scope.as_deref() != Some("selected"))
            .cmp(&(right.scope.as_deref() != Some("selected")))
            .then_with(|| left.code.encode_utf16().cmp(right.code.encode_utf16()))
            .then_with(|| optional_ordinal(left.file.as_deref(), right.file.as_deref()))
            .then_with(|| {
                left.location
                    .as_ref()
                    .map(|loc| loc.start_line)
                    .cmp(&right.location.as_ref().map(|loc| loc.start_line))
            })
    });
}

fn optional_ordinal(left: Option<&str>, right: Option<&str>) -> std::cmp::Ordering {
    match (left, right) {
        (Some(left), Some(right)) => left.encode_utf16().cmp(right.encode_utf16()),
        _ => left.is_some().cmp(&right.is_some()),
    }
}

mod facts;
mod gate;
use facts::{FactQuery, collect_facts, sonar_result, structural_diagnostics};
