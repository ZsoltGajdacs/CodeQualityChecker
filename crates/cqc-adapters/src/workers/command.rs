use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use cqc_app::{DiscoveryError, Language};
use serde_json::Value;

use super::facts;

const JAVA_MISSING: &str =
    "Build java-worker with Maven or install the packaged server containing java-worker.jar.";
const CSHARP_MISSING: &str = "Build cqc-csharp-worker or install the packaged Roslyn worker.";

pub(super) enum LaunchError {
    Missing(&'static str),
    Process(DiscoveryError),
}

impl LaunchError {
    pub(super) fn analysis_facts(self, language: Language) -> Result<Value, DiscoveryError> {
        let (code, message) = match self {
            Self::Missing(message) => (facts::failure_code(language, true), message.to_owned()),
            Self::Process(error @ (DiscoveryError::Cancelled | DiscoveryError::TimedOut)) => {
                return Err(error);
            }
            Self::Process(error) => (facts::failure_code(language, false), error.to_string()),
        };
        Ok(facts::unavailable(language, code, message))
    }

    pub(super) fn into_discovery_error(self) -> DiscoveryError {
        match self {
            Self::Missing(message) => DiscoveryError::InvalidRequest(message.to_owned()),
            Self::Process(error) => error,
        }
    }
}

pub(super) fn find(package: &Path, language: Language) -> Result<Command, LaunchError> {
    match language {
        Language::CSharp => csharp(package).ok_or(LaunchError::Missing(CSHARP_MISSING)),
        Language::Java => java(package, None).ok_or(LaunchError::Missing(JAVA_MISSING)),
        Language::TypeScript => typescript(package).map_err(LaunchError::Missing),
    }
}

fn csharp(package: &Path) -> Option<Command> {
    if let Some(configured) = configured_path("CQC_CSHARP_WORKER") {
        return configured
            .is_file()
            .then(|| executable_or_dotnet(configured));
    }
    let executable = if cfg!(windows) {
        "cqc-csharp-worker.exe"
    } else {
        "cqc-csharp-worker"
    };
    let packaged = [
        package.join("csharp-worker").join(executable),
        package.join(executable),
    ];
    if let Some(path) = packaged.into_iter().find(|candidate| candidate.is_file()) {
        return Some(Command::new(path));
    }
    let build = "src/Cqc.CSharp.Worker/bin";
    let development = ["Release", "Debug"].into_iter().map(|config| {
        PathBuf::from(build)
            .join(config)
            .join("net10.0/cqc-csharp-worker.dll")
    });
    development
        .filter_map(|path| ancestor_file(package, &path))
        .find(|path| path.is_file())
        .map(executable_or_dotnet)
}

fn executable_or_dotnet(path: PathBuf) -> Command {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
    {
        let mut command = Command::new("dotnet");
        command.arg(path);
        return command;
    }
    Command::new(path)
}

pub(super) fn java(package: &Path, entry_point: Option<&str>) -> Option<Command> {
    let jar = if let Some(configured) = configured_path("CQC_JAVA_WORKER") {
        configured.is_file().then_some(configured)
    } else {
        let sibling = package.join("java-worker.jar");
        sibling
            .is_file()
            .then_some(sibling)
            .or_else(|| ancestor_file(package, Path::new("java-worker/target/java-worker.jar")))
    }?;
    let bundled = package.join("runtime/bin/java");
    let mut command = Command::new(if bundled.is_file() {
        bundled
    } else {
        PathBuf::from("java")
    });
    if let Some(entry_point) = entry_point {
        command.arg("-cp").arg(jar).arg(entry_point);
    } else {
        command.arg("-jar").arg(jar);
    }
    Some(command)
}

pub(crate) fn typescript(package: &Path) -> Result<Command, &'static str> {
    typescript_entry(package, "worker.mjs")
}

pub(super) fn typescript_session(package: &Path) -> Result<Command, &'static str> {
    typescript_entry(package, "session.mjs")
}

fn typescript_entry(package: &Path, script: &str) -> Result<Command, &'static str> {
    let packaged = package.join("typescript-worker");
    let (entry, node) = if packaged.is_dir() {
        (
            packaged.join(script),
            Some(package.join("node-runtime/bin/node")),
        )
    } else {
        let relative = Path::new("typescript-worker").join(script);
        let entry = ancestor_file(package, &relative)
            .ok_or("Install the packaged TypeScript worker or restore its locked development dependencies.")?;
        (entry, node_on_path())
    };
    let node = node
        .filter(|path| path.is_file())
        .ok_or("Install the packaged Node runtime or use Node 24 on PATH for development.")?;
    let dependencies = entry.with_file_name("node_modules/typescript/lib/typescript.js");
    if !entry.is_file() || !dependencies.is_file() {
        return Err(
            "Restore the TypeScript worker with npm ci --ignore-scripts in typescript-worker, or reinstall the package.",
        );
    }
    let mut command = Command::new(node);
    command.arg(entry);
    for variable in [
        "NODE_OPTIONS",
        "NODE_PATH",
        "NODE_COMPILE_CACHE",
        "NODE_V8_COVERAGE",
    ] {
        command.env_remove(variable);
    }
    Ok(command)
}

fn node_on_path() -> Option<PathBuf> {
    let executable = if cfg!(windows) { "node.exe" } else { "node" };
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|path| path.is_absolute())
        .map(|path| path.join(executable))
        .find(|path| path.is_file())
}

fn configured_path(variable: &str) -> Option<PathBuf> {
    env::var_os(variable)
        .filter(|path| !path.is_empty())
        .map(|path| {
            let path = PathBuf::from(path);
            std::path::absolute(&path).unwrap_or(path)
        })
}

fn ancestor_file(directory: &Path, relative: &Path) -> Option<PathBuf> {
    directory
        .ancestors()
        .map(|ancestor| ancestor.join(relative))
        .find(|path| path.is_file())
}
