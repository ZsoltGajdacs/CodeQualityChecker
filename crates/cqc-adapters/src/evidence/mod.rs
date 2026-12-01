mod bundle;
mod coverage;

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use cqc_app::{Diagnostic, DiagnosticScope, DiscoveryControl, DiscoveryError, Language};
use tempfile::{NamedTempFile, TempDir};

use crate::discovery::default_project_config_json;
use crate::process;

pub use coverage::{CoverageEvidence, MethodCoverage};

const ARTIFACT_DIRECTORY: &str = ".cqc";
const ARCHIVE_FILE: &str = "evidence-v1.zip";
const COVERAGE_FILE: &str = "coverage.json";
const CONFIG_FILE: &str = "config.json";

pub struct EvidenceStore;

pub struct EvidenceRun<'a> {
    pub directory: &'a Path,
    pub manifest_names: &'a [&'a str],
}

#[derive(Default)]
pub struct CoverageLookup<'a> {
    pub explicit_path: Option<&'a Path>,
    pub identity_versions: &'a [(Language, &'a str)],
}

#[derive(Debug)]
pub struct EvidenceSnapshot {
    root: PathBuf,
    materialized: Option<TempDir>,
}

impl EvidenceStore {
    pub fn open(
        root: &Path,
        control: &DiscoveryControl,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Result<EvidenceSnapshot, EvidenceError> {
        control.check()?;
        let archive = root.join(ARTIFACT_DIRECTORY).join(ARCHIVE_FILE);
        let materialized = match materialize(&archive, control) {
            Ok(materialized) => materialized,
            Err(error) if error.is_interruption() => return Err(error),
            Err(error) => {
                diagnostics.push(Diagnostic {
                    code: "evidence_invalid",
                    message: format!("Saved evidence bundle could not be read: {error}"),
                    file: None,
                    language: None,
                    extension: None,
                    scope: DiagnosticScope::Project,
                });
                // A broken current bundle shadows legacy files to avoid mixing two runs.
                Some(temp_directory()?)
            }
        };
        Ok(EvidenceSnapshot {
            root: root.to_owned(),
            materialized,
        })
    }

    pub fn publish(
        root: &Path,
        run: EvidenceRun<'_>,
        coverage: &CoverageEvidence,
        control: &DiscoveryControl,
    ) -> Result<(), EvidenceError> {
        control.check()?;
        let coverage = coverage.to_json()?;
        let directory = ensure_artifact_directory(root)?;
        let target = directory.join(ARCHIVE_FILE);
        let mut stage = stage_file(&directory, ARCHIVE_FILE)?;
        bundle::write(stage.as_file_mut(), run, &coverage, control)?;
        stage
            .as_file()
            .sync_all()
            .map_err(|error| EvidenceError::io(stage.path(), error))?;
        let stored =
            File::open(stage.path()).map_err(|error| EvidenceError::io(stage.path(), error))?;
        bundle::read(stored, None, control)?;
        control.check()?;
        stage
            .persist(&target)
            .map_err(|error| EvidenceError::io(&target, error.error))?;
        Ok(())
    }

    pub fn ensure_writable(root: &Path, control: &DiscoveryControl) -> Result<(), EvidenceError> {
        control.check()?;
        check_artifact_path(&root.join(ARTIFACT_DIRECTORY))?;
        let mut git = Command::new("git");
        git.current_dir(root).args([
            "-c",
            "core.fsmonitor=false",
            "ls-files",
            "-z",
            "--",
            ARTIFACT_DIRECTORY,
        ]);
        match process::execute(root, &mut git, None, control) {
            Ok(output) if output.status.success() && tracked_artifacts(&output.stdout) => {
                Err(EvidenceError::invalid(
                    "The .cqc directory contains tracked evidence or other artifacts. Move them before requesting execution.",
                ))
            }
            Err(DiscoveryError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
                Ok(())
            }
            Err(error) => Err(error.into()),
            Ok(_) => Ok(()),
        }
    }

    pub fn ensure_config_defaults(
        root: &Path,
        control: &DiscoveryControl,
    ) -> Result<(), EvidenceError> {
        control.check()?;
        let directory = ensure_artifact_directory(root)?;
        let target = directory.join(CONFIG_FILE);
        if target.is_file() {
            return Ok(());
        }
        let mut stage = stage_file(&directory, CONFIG_FILE)?;
        stage
            .write_all(default_project_config_json().as_bytes())
            .map_err(|error| EvidenceError::io(stage.path(), error))?;
        stage
            .as_file()
            .sync_all()
            .map_err(|error| EvidenceError::io(stage.path(), error))?;
        control.check()?;
        match stage.persist_noclobber(&target) {
            Ok(_) => Ok(()),
            Err(error)
                if error.error.kind() == io::ErrorKind::AlreadyExists && target.is_file() =>
            {
                Ok(())
            }
            Err(error) => Err(EvidenceError::io(&target, error.error)),
        }
    }
}

impl EvidenceSnapshot {
    pub fn reference_directory(&self) -> Option<&Path> {
        self.materialized.as_ref().map(TempDir::path)
    }

    pub fn coverage_path(&self) -> PathBuf {
        self.reference_directory()
            .map_or_else(|| self.root.join(ARTIFACT_DIRECTORY), Path::to_owned)
            .join(COVERAGE_FILE)
    }

    pub fn read_coverage(
        &self,
        lookup: CoverageLookup<'_>,
        control: &DiscoveryControl,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Result<Option<CoverageEvidence>, EvidenceError> {
        control.check()?;
        let path = lookup
            .explicit_path
            .map_or_else(|| self.coverage_path(), |path| self.root.join(path));
        if !path.is_file() {
            return Ok(None);
        }
        let mut file = File::open(&path).map_err(|error| EvidenceError::io(&path, error))?;
        let mut json = Vec::new();
        bundle::copy(&mut file, &mut json, control)?;
        let mut coverage = CoverageEvidence::from_json(&json)?;
        coverage.retain_matching_identities(lookup.identity_versions, diagnostics);
        Ok(Some(coverage))
    }
}

fn materialize(path: &Path, control: &DiscoveryControl) -> Result<Option<TempDir>, EvidenceError> {
    let input = match File::open(path) {
        Ok(file) => file,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(EvidenceError::io(path, error)),
    };
    let directory = temp_directory()?;
    bundle::read(input, Some(directory.path()), control)?;
    Ok(Some(directory))
}

fn temp_directory() -> Result<TempDir, EvidenceError> {
    Ok(tempfile::Builder::new().prefix("cqc-evidence-").tempdir()?)
}

fn stage_file(directory: &Path, target_name: &str) -> Result<NamedTempFile, EvidenceError> {
    let prefix = format!("{target_name}.");
    tempfile::Builder::new()
        .prefix(&prefix)
        .suffix(".tmp")
        .tempfile_in(directory)
        .map_err(|error| EvidenceError::io(directory, error))
}

fn ensure_artifact_directory(root: &Path) -> Result<PathBuf, EvidenceError> {
    let path = root.join(ARTIFACT_DIRECTORY);
    check_artifact_path(&path)?;
    match fs::create_dir(&path) {
        Ok(()) => Ok(path),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            check_artifact_path(&path)?;
            Ok(path)
        }
        Err(error) => Err(EvidenceError::io(&path, error)),
    }
}

fn check_artifact_path(path: &Path) -> Result<(), EvidenceError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(EvidenceError::invalid(
            "The .cqc artifact directory must not be a symbolic link.",
        )),
        Ok(metadata) if !metadata.is_dir() => Err(EvidenceError::invalid(
            "The .cqc artifact path must be a directory.",
        )),
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(EvidenceError::io(path, error))
        }
        _ => Ok(()),
    }
}

fn tracked_artifacts(paths: &[u8]) -> bool {
    paths
        .split(|byte| *byte == 0)
        .any(|path| !path.is_empty() && path != b".cqc/config.json")
}

#[derive(Debug)]
pub enum EvidenceError {
    Invalid(String),
    Io {
        path: Option<PathBuf>,
        source: io::Error,
    },
    Json(serde_json::Error),
    Zip(zip::result::ZipError),
    Interrupted(DiscoveryError),
}

impl EvidenceError {
    fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid(message.into())
    }

    fn io(path: &Path, source: io::Error) -> Self {
        Self::Io {
            path: Some(path.to_owned()),
            source,
        }
    }

    pub fn is_interruption(&self) -> bool {
        matches!(
            self,
            Self::Interrupted(DiscoveryError::Cancelled | DiscoveryError::TimedOut)
        )
    }
}

impl fmt::Display for EvidenceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) => formatter.write_str(message),
            Self::Io {
                path: Some(path),
                source,
            } => write!(formatter, "{}: {source}", path.display()),
            Self::Io { path: None, source } => source.fmt(formatter),
            Self::Json(error) => error.fmt(formatter),
            Self::Zip(error) => error.fmt(formatter),
            Self::Interrupted(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for EvidenceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Invalid(_) => None,
            Self::Io { source, .. } => Some(source),
            Self::Json(error) => Some(error),
            Self::Zip(error) => Some(error),
            Self::Interrupted(error) => Some(error),
        }
    }
}

impl From<DiscoveryError> for EvidenceError {
    fn from(error: DiscoveryError) -> Self {
        match error {
            DiscoveryError::Cancelled | DiscoveryError::TimedOut => Self::Interrupted(error),
            DiscoveryError::Io { path, source } => Self::Io {
                path: Some(path),
                source,
            },
            DiscoveryError::InvalidRequest(message) => Self::Invalid(message),
        }
    }
}

impl From<io::Error> for EvidenceError {
    fn from(source: io::Error) -> Self {
        Self::Io { path: None, source }
    }
}

impl From<serde_json::Error> for EvidenceError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<zip::result::ZipError> for EvidenceError {
    fn from(error: zip::result::ZipError) -> Self {
        Self::Zip(error)
    }
}
