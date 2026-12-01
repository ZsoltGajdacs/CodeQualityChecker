pub mod report;

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub trait Discovery {
    fn discover(&self, request: &DiscoveryRequest) -> Result<ProjectSnapshot, DiscoveryError> {
        self.discover_with_control(request, &DiscoveryControl::default())
    }

    fn discover_with_control(
        &self,
        request: &DiscoveryRequest,
        control: &DiscoveryControl,
    ) -> Result<ProjectSnapshot, DiscoveryError>;
}

#[derive(Clone, Debug, Default)]
pub struct DiscoveryControl {
    cancelled: Arc<AtomicBool>,
    deadline: Option<Instant>,
}

impl DiscoveryControl {
    pub fn with_timeout(timeout: Duration) -> Self {
        Self {
            deadline: Instant::now().checked_add(timeout),
            ..Self::default()
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn check(&self) -> Result<(), DiscoveryError> {
        if self.cancelled.load(Ordering::Relaxed) {
            return Err(DiscoveryError::Cancelled);
        }
        if self
            .deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            return Err(DiscoveryError::TimedOut);
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct DiscoveryRequest {
    pub root: PathBuf,
    pub scope: Scope,
    pub config_path: Option<PathBuf>,
}

#[derive(Debug)]
pub enum Scope {
    Repository,
    Paths(Vec<PathBuf>),
    Changed { git_base: Option<String> },
}

impl Scope {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Repository => "repository",
            Self::Paths(_) => "paths",
            Self::Changed { .. } => "changed",
        }
    }
}

#[derive(Debug)]
pub struct ProjectSnapshot {
    pub quality_config: cqc_domain::QualityConfig,
    pub configuration_fingerprint: String,
    pub root: PathBuf,
    pub files: Vec<String>,
    pub selected_files: Vec<String>,
    pub modules: Vec<ProjectModule>,
    pub source_fingerprint: String,
    pub diagnostics: Vec<Diagnostic>,
    pub prerequisites: Vec<Diagnostic>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Language {
    CSharp,
    Java,
    TypeScript,
}

impl Language {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CSharp => "csharp",
            Self::Java => "java",
            Self::TypeScript => "typescript",
        }
    }
}

#[derive(Debug)]
pub struct ProjectModule {
    pub language: Language,
    pub path: String,
    pub integration: &'static str,
    pub supported: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticScope {
    Selected,
    Context,
    Project,
}

impl DiagnosticScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Selected => "selected",
            Self::Context => "context",
            Self::Project => "project",
        }
    }
}

#[derive(Debug)]
pub struct Diagnostic {
    pub code: &'static str,
    pub message: String,
    pub file: Option<String>,
    pub language: Option<Language>,
    pub extension: Option<String>,
    pub scope: DiagnosticScope,
}

#[derive(Debug)]
pub enum DiscoveryError {
    Cancelled,
    TimedOut,
    InvalidRequest(String),
    Io { path: PathBuf, source: io::Error },
}

impl DiscoveryError {
    pub fn io(path: impl AsRef<Path>, source: io::Error) -> Self {
        Self::Io {
            path: path.as_ref().to_owned(),
            source,
        }
    }
}

impl fmt::Display for DiscoveryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => formatter.write_str("Inspection cancelled."),
            Self::TimedOut => formatter.write_str("Analysis timed out. No scores were produced; increase timeoutSeconds or reduce scope."),
            Self::InvalidRequest(message) => formatter.write_str(message),
            Self::Io { path, source } => write!(formatter, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for DiscoveryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::InvalidRequest(_) | Self::Cancelled | Self::TimedOut => None,
        }
    }
}

pub mod review;
