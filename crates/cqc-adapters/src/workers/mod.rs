mod command;
mod facts;
mod maven;
mod typescript;
mod wire;

use std::path::{Path, PathBuf};

use cqc_app::{DiscoveryControl, DiscoveryError, Language, ProjectSnapshot};
use serde_json::{Value, json};

use crate::discovery::language::is_source;
use crate::process::execute;
use command::LaunchError;
pub(crate) use command::typescript as typescript_command;

#[derive(Clone, Copy, Default)]
pub struct WorkerOptions<'a> {
    pub source_only: bool,
    pub reference_dir: Option<&'a Path>,
    pub run_sonar: bool,
}

pub struct WorkerRequest<'a> {
    pub language: Language,
    pub snapshot: &'a ProjectSnapshot,
    pub options: WorkerOptions<'a>,
}

struct Invocation<'a> {
    root: &'a Path,
    payload: Value,
}

pub struct WorkerSet {
    package: PathBuf,
    typescript_session: typescript::TypeScriptSession,
}

impl WorkerSet {
    pub fn new(package: PathBuf) -> Self {
        Self {
            package,
            typescript_session: typescript::TypeScriptSession::default(),
        }
    }

    pub(crate) fn package(&self) -> &Path {
        &self.package
    }

    pub fn analyze(
        &self,
        request: WorkerRequest<'_>,
        control: &DiscoveryControl,
    ) -> Result<Value, DiscoveryError> {
        control.check()?;
        let WorkerRequest {
            language,
            snapshot,
            options,
        } = request;
        let count = snapshot
            .files
            .iter()
            .filter(|file| is_source(file, language))
            .count();
        if count == 0 {
            return Ok(facts::empty());
        }

        let invocation = Invocation {
            root: &snapshot.root,
            payload: wire::analysis_request(snapshot, language, options),
        };
        if language == Language::TypeScript {
            let request = typescript::Request {
                snapshot: &invocation.payload,
                source_only: options.source_only,
                files: count,
            };
            match self
                .typescript_session
                .analyze(&self.package, request, control)
            {
                Ok(Some(facts)) => return Ok(facts),
                Ok(None) => {}
                Err(error) => return LaunchError::Process(error).analysis_facts(language),
            }
        }
        let output = match self.run(language, invocation, control) {
            Ok(output) => output,
            Err(error) => return error.analysis_facts(language),
        };
        Ok(facts::decode(language, output, options.source_only, count))
    }

    pub fn execute_csharp(
        &self,
        snapshot: &ProjectSnapshot,
        run_directory: &Path,
        control: &DiscoveryControl,
    ) -> Result<Value, DiscoveryError> {
        let payload = json!({
            "schemaVersion": "1",
            "operation": "execute",
            "snapshot": wire::snapshot(snapshot, Language::CSharp, WorkerOptions::default()),
            "runDirectory": run_directory.to_string_lossy()
        });
        self.csharp_operation(
            Invocation {
                root: &snapshot.root,
                payload,
            },
            control,
        )
    }

    pub fn execute_java(
        &self,
        snapshot: &ProjectSnapshot,
        run_directory: &Path,
        control: &DiscoveryControl,
    ) -> Result<Value, DiscoveryError> {
        maven::build(&self.package, snapshot, run_directory, control)
    }

    pub fn read_java_coverage(
        &self,
        build: &Value,
        methods: &[Value],
        control: &DiscoveryControl,
    ) -> Result<(Value, Value), DiscoveryError> {
        maven::read_coverage(build, methods, control)
    }

    pub fn read_csharp_coverage(
        &self,
        build: &Value,
        methods: &[Value],
        control: &DiscoveryControl,
    ) -> Result<Value, DiscoveryError> {
        let payload = json!({
            "schemaVersion": "1", "operation": "coverage", "build": build, "methods": methods
        });
        let root = build["sourceRoot"]
            .as_str()
            .map(Path::new)
            .unwrap_or(&self.package);
        self.csharp_operation(Invocation { root, payload }, control)
    }

    fn csharp_operation(
        &self,
        invocation: Invocation<'_>,
        control: &DiscoveryControl,
    ) -> Result<Value, DiscoveryError> {
        let output = self
            .run(Language::CSharp, invocation, control)
            .map_err(LaunchError::into_discovery_error)?;
        facts::csharp_response(output).map_err(DiscoveryError::InvalidRequest)
    }

    fn run(
        &self,
        language: Language,
        invocation: Invocation<'_>,
        control: &DiscoveryControl,
    ) -> Result<std::process::Output, LaunchError> {
        let mut command = command::find(&self.package, language)?;
        command.current_dir(invocation.root);
        let input = serde_json::to_vec(&invocation.payload).expect("serialize a worker JSON value");
        execute(invocation.root, &mut command, Some(&input), control).map_err(LaunchError::Process)
    }
}
