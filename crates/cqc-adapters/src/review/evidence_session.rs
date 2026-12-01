use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use cqc_app::review::{CoverageInput, EvidenceMode, EvidenceRequest, ReviewEvidence};
use cqc_app::{DiscoveryControl, DiscoveryError, Language, ProjectSnapshot};
use cqc_domain::{Diagnostic, MethodCoverage};
use serde_json::Value;
use tempfile::TempDir;

use crate::evidence::{
    CoverageEvidence, CoverageLookup, EvidenceError, EvidenceRun, EvidenceSnapshot, EvidenceStore,
};
use crate::workers::WorkerSet;

use super::fact_wire::{coverage, diagnostic, method_json, values};

const CSHARP_IDENTITY: &str = "2";

pub(super) fn start(
    workers: &WorkerSet,
    request: EvidenceRequest<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Box<dyn ReviewEvidence>, DiscoveryError> {
    let EvidenceRequest {
        snapshot,
        mode,
        control,
    } = request;
    let run = if mode == EvidenceMode::Execute {
        start_run(workers, snapshot, diagnostics, control)?
    } else {
        None
    };
    let cached = if mode != EvidenceMode::SourceOnly && run.is_none() {
        let mut discovered = Vec::new();
        let store = EvidenceStore::open(&snapshot.root, control, &mut discovered)
            .map_err(evidence_error)?;
        diagnostics.extend(discovered.into_iter().map(from_evidence_diagnostic));
        Some(store)
    } else {
        None
    };
    Ok(Box::new(Session {
        worker_package: workers.package().to_owned(),
        mode,
        run,
        cached,
        completed: None,
    }))
}

fn start_run(
    workers: &WorkerSet,
    snapshot: &ProjectSnapshot,
    diagnostics: &mut Vec<Diagnostic>,
    control: &DiscoveryControl,
) -> Result<Option<Run>, DiscoveryError> {
    let modules: Vec<_> = snapshot
        .modules
        .iter()
        .filter(|module| module.language != Language::TypeScript)
        .collect();
    if modules.is_empty() && !snapshot.modules.is_empty() {
        return Ok(None);
    }
    EvidenceStore::ensure_writable(&snapshot.root, control).map_err(evidence_error)?;
    let result = if modules.iter().any(|module| !module.supported) {
        Err(DiscoveryError::InvalidRequest("Execution requires supported project integrations; inspect_project lists unsupported modules.".into()))
    } else {
        let languages = modules
            .iter()
            .map(|module| module.language)
            .collect::<Vec<_>>();
        Run::execute(workers, snapshot, &languages, control)
    };
    match result {
        Ok(run) => {
            diagnostics.extend(
                run.builds
                    .iter()
                    .flat_map(|build| values(&build.result["diagnostics"]).iter().map(diagnostic)),
            );
            Ok(Some(run))
        }
        Err(error @ (DiscoveryError::Cancelled | DiscoveryError::TimedOut)) => Err(error),
        Err(error) => {
            diagnostics.push(Diagnostic {
                code: "execution_failed".into(),
                message: error.to_string(),
                ..Diagnostic::default()
            });
            Ok(None)
        }
    }
}

struct Build {
    language: Language,
    result: Value,
}

struct Run {
    directory: TempDir,
    builds: Vec<Build>,
}

impl Run {
    fn execute(
        workers: &WorkerSet,
        snapshot: &ProjectSnapshot,
        languages: &[Language],
        control: &DiscoveryControl,
    ) -> Result<Self, DiscoveryError> {
        let directory = tempfile::Builder::new()
            .prefix("cqc-")
            .tempdir()
            .map_err(|error| DiscoveryError::io(std::env::temp_dir(), error))?;
        let mut builds = Vec::new();
        for language in [Language::CSharp, Language::Java]
            .into_iter()
            .filter(|lang| languages.contains(lang))
        {
            control.check()?;
            let result = if language == Language::CSharp {
                workers.execute_csharp(snapshot, directory.path(), control)?
            } else {
                workers.execute_java(snapshot, directory.path(), control)?
            };
            builds.push(Build { language, result });
        }
        Ok(Self { directory, builds })
    }

    fn result(
        &self,
        workers: &WorkerSet,
        input: CoverageInput<'_>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Result<CoverageEvidence, DiscoveryError> {
        let control = input.control;
        let mut methods = BTreeMap::<_, Vec<MethodCoverage>>::new();
        let mut tool_versions = BTreeMap::new();
        for build in &self.builds {
            control.check()?;
            let language = build.language.as_str();
            let candidates: Vec<_> = input
                .facts
                .methods
                .iter()
                .filter(|method| method.language == language)
                .map(method_json)
                .collect();
            let counters = if build.language == Language::CSharp {
                tool_versions.insert("csharp:methodIdentity".into(), CSHARP_IDENTITY.into());
                workers.read_csharp_coverage(&build.result, &candidates, control)?
            } else {
                let (coverage, warnings) =
                    workers.read_java_coverage(&build.result, &candidates, control)?;
                diagnostics.extend(values(&warnings).iter().map(diagnostic));
                coverage
            };
            for entry in values(&counters).iter().map(coverage) {
                methods
                    .entry(entry.method_id.clone())
                    .or_default()
                    .push(entry);
            }
            if let Some(versions) = build.result["toolVersions"].as_object() {
                tool_versions.extend(versions.iter().filter_map(|(name, version)| {
                    Some((format!("{language}:{name}"), version.as_str()?.to_owned()))
                }));
            }
        }
        let mut methods: Vec<_> = methods
            .into_values()
            .filter_map(|mut entries| (entries.len() == 1).then(|| entries.remove(0)))
            .collect();
        methods.sort_by(|left, right| {
            left.method_id
                .encode_utf16()
                .cmp(right.method_id.encode_utf16())
        });
        Ok(CoverageEvidence {
            source_fingerprint: input.snapshot.source_fingerprint.clone(),
            configuration_fingerprint: input.snapshot.configuration_fingerprint.clone(),
            successful: true,
            tool_versions,
            methods,
        })
    }

    fn manifests(&self) -> Vec<&str> {
        let names: BTreeSet<_> = self
            .builds
            .iter()
            .filter_map(|build| build.result["referenceManifestName"].as_str())
            .collect();
        names.into_iter().collect()
    }
}

struct Session {
    worker_package: PathBuf,
    mode: EvidenceMode,
    run: Option<Run>,
    cached: Option<EvidenceSnapshot>,
    completed: Option<(PathBuf, CoverageEvidence)>,
}

impl ReviewEvidence for Session {
    fn references(&self) -> Option<&Path> {
        self.run
            .as_ref()
            .map(|run| run.directory.path())
            .or_else(|| {
                self.cached
                    .as_ref()
                    .and_then(EvidenceSnapshot::reference_directory)
            })
    }

    fn collect_coverage(
        &mut self,
        input: CoverageInput<'_>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Result<Vec<MethodCoverage>, DiscoveryError> {
        if let Some(run) = &self.run {
            let root = input.snapshot.root.clone();
            let evidence = run.result(
                &WorkerSet::new(self.worker_package.clone()),
                input,
                diagnostics,
            )?;
            let result = evidence.methods.clone();
            self.completed = Some((root, evidence));
            return Ok(result);
        }
        if self.mode == EvidenceMode::Cached
            && let Some(cache) = &self.cached
        {
            return read_cache(cache, input, diagnostics);
        }
        Ok(Vec::new())
    }

    fn publish(&self, control: &DiscoveryControl) -> Result<(), DiscoveryError> {
        if let (Some(run), Some((root, coverage))) = (&self.run, &self.completed) {
            EvidenceStore::ensure_config_defaults(root, control).map_err(evidence_error)?;
            let names = run.manifests();
            let files = EvidenceRun {
                directory: run.directory.path(),
                manifest_names: &names,
            };
            EvidenceStore::publish(root, files, coverage, control).map_err(evidence_error)?;
        }
        Ok(())
    }
}

fn read_cache(
    cache: &EvidenceSnapshot,
    input: CoverageInput<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Vec<MethodCoverage>, DiscoveryError> {
    let mut notes = Vec::new();
    let lookup = CoverageLookup {
        explicit_path: input.report_path,
        identity_versions: &[(Language::CSharp, CSHARP_IDENTITY)],
    };
    let result = cache.read_coverage(lookup, input.control, &mut notes);
    diagnostics.extend(notes.into_iter().map(from_evidence_diagnostic));
    match result {
        Ok(Some(coverage))
            if coverage.matches(
                &input.snapshot.source_fingerprint,
                &input.snapshot.configuration_fingerprint,
            ) =>
        {
            Ok(coverage.methods)
        }
        Ok(_) => Ok(Vec::new()),
        Err(error) if error.is_interruption() => Err(evidence_error(error)),
        Err(error) => {
            diagnostics.push(Diagnostic {
                code: "coverage_invalid".into(),
                message: format!("Coverage evidence is invalid: {error}"),
                ..Diagnostic::default()
            });
            Ok(Vec::new())
        }
    }
}

fn from_evidence_diagnostic(item: cqc_app::Diagnostic) -> Diagnostic {
    Diagnostic {
        code: item.code.into(),
        message: item.message,
        file: item.file,
        language: item.language.map(|lang| lang.as_str().into()),
        extension: item.extension,
        ..Diagnostic::default()
    }
}

fn evidence_error(error: EvidenceError) -> DiscoveryError {
    match error {
        EvidenceError::Interrupted(error) => error,
        error => DiscoveryError::InvalidRequest(error.to_string()),
    }
}
