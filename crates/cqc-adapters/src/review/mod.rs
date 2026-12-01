mod evidence_session;
mod fact_wire;
mod git;

use std::path::{Path, PathBuf};

use cqc_app::review::{
    AnalyzerRequest, Changes, EvidenceRequest, History, ReviewEvidence, ReviewIo,
};
use cqc_app::{DiscoveryControl, DiscoveryError, ProjectSnapshot};
use cqc_domain::{AnalysisFacts, Diagnostic, SonarViolation};
use sha2::{Digest, Sha256};

use crate::discovery::config::fingerprint;
use crate::workers::{WorkerOptions, WorkerRequest, WorkerSet};

pub struct WorkspaceReview {
    workers: WorkerSet,
}

impl WorkspaceReview {
    pub fn new(package: PathBuf) -> Self {
        Self {
            workers: WorkerSet::new(package),
        }
    }
}

impl ReviewIo for WorkspaceReview {
    fn project_key(&self, root: &Path) -> Result<PathBuf, DiscoveryError> {
        root.canonicalize().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                DiscoveryError::InvalidRequest("Project root must be an existing directory.".into())
            } else {
                DiscoveryError::io(root, error)
            }
        })
    }

    fn changes(
        &self,
        snapshot: &ProjectSnapshot,
        control: &DiscoveryControl,
    ) -> Result<Changes, DiscoveryError> {
        git::changes(snapshot, control)
    }

    fn history(
        &self,
        snapshot: &ProjectSnapshot,
        changes: Option<&Changes>,
        control: &DiscoveryControl,
    ) -> Result<History, DiscoveryError> {
        git::history(snapshot, changes, control)
    }

    fn start_evidence(
        &self,
        request: EvidenceRequest<'_>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Result<Box<dyn ReviewEvidence>, DiscoveryError> {
        evidence_session::start(&self.workers, request, diagnostics)
    }

    fn analyze(&self, request: AnalyzerRequest<'_>) -> Result<AnalysisFacts, DiscoveryError> {
        let options = WorkerOptions {
            source_only: request.options.source_only,
            reference_dir: request.options.references,
            run_sonar: request.options.run_sonar,
        };
        let request_data = WorkerRequest {
            language: request.language,
            snapshot: request.snapshot,
            options,
        };
        let response = self.workers.analyze(request_data, request.control)?;
        fact_wire::facts(&response)
    }

    fn hash(&self, text: &str) -> String {
        format!("{:x}", Sha256::digest(text.as_bytes()))
    }

    fn sonar_fingerprint(&self, violation: &SonarViolation) -> String {
        fingerprint::digest(&fact_wire::violation_json(violation))
    }
}
