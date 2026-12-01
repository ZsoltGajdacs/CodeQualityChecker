mod classpath;
mod coverage;
mod metadata;

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use cqc_app::{DiscoveryControl, DiscoveryError, Language, ProjectModule, ProjectSnapshot};
use serde_json::{Value, json};

use crate::discovery::language::{is_executable_wrapper, maven_roots, maven_wrapper};
use crate::process::execute;
use metadata::Module;

const MANIFEST: &str = "java-contexts.json";
const JACOCO: &str = "0.8.14";

pub(super) fn build(
    package: &Path,
    snapshot: &ProjectSnapshot,
    run_directory: &Path,
    control: &DiscoveryControl,
) -> Result<Value, DiscoveryError> {
    let modules = snapshot
        .modules
        .iter()
        .filter(|module| module.language == Language::Java)
        .collect::<Vec<_>>();
    if modules.iter().any(|module| !module.supported) {
        return Err(invalid("Java execution requires supported Maven modules."));
    }
    let roots = maven_roots(&snapshot.root, &modules, control).map_err(invalid)?;
    let mut runner = Runner {
        package,
        root: &snapshot.root,
        run_directory,
        control,
        versions: BTreeMap::from([("metadata".to_owned(), "5".to_owned())]),
    };
    let reactors: Vec<_> = roots
        .into_iter()
        .map(|module| runner.run(module))
        .collect::<Result<_, _>>()?;
    let contexts = unique(
        reactors
            .iter()
            .flatten()
            .map(|module| (module.path.clone(), module)),
    );
    let mut reports = unique(contexts.values().filter_map(|module| {
        module
            .local_report()
            .map(|report| (report, module.path.clone()))
    }));
    let staged = contexts.values().copied().collect::<Vec<_>>();
    classpath::stage(snapshot, run_directory, &staged, control)?;
    runner.collect_coverage_versions(&staged);
    let downstream = coverage::Downstream {
        package,
        root: &snapshot.root,
        control,
    };
    let mut diagnostics = downstream.merge(&reactors, &mut reports)?;
    diagnostics.extend(build_diagnostics(snapshot, &contexts, &reports)?);
    let build = json!({
        "language": "java", "reports": reports.keys().collect::<Vec<_>>(), "toolVersions": runner.versions,
        "reportModules": reports, "sourceRoot": null, "projectOutputs": {},
        "diagnostics": diagnostics, "referenceManifestName": MANIFEST
    });
    Ok(build)
}

pub(super) use coverage::read as read_coverage;

struct Runner<'a> {
    package: &'a Path,
    root: &'a Path,
    run_directory: &'a Path,
    control: &'a DiscoveryControl,
    versions: BTreeMap<String, String>,
}

impl Runner<'_> {
    fn run(&mut self, module: &ProjectModule) -> Result<Vec<Module>, DiscoveryError> {
        let project = self.root.join(&module.path);
        let directory = project.parent().expect("Maven manifest parent");
        let tool = tool(self.root, &project)?;
        let output = tempfile::Builder::new()
            .prefix("reactor-")
            .tempdir_in(self.run_directory)
            .map_err(|error| DiscoveryError::io(self.run_directory, error))?
            .keep();
        let version = self.run_required(&tool, directory, Command::new(&tool).arg("--version"))?;
        self.versions.insert(
            format!("maven:{}", module.path),
            text(&version.stdout).trim().to_owned(),
        );
        let collector = collector(self.package)?;
        let mut command = Command::new(&tool);
        command
            .args(["-B", "-f"])
            .arg(&project)
            .args([
                format!("-Dmaven.ext.class.path={}", collector.display()),
                format!("-Dcqc.jacoco.fallbackVersion={JACOCO}"),
                format!("-Dcqc.projectRoot={}", self.root.display()),
                format!("-Dcqc.reactorDirectory={}", output.display()),
            ])
            .args([
                "test",
                "org.apache.maven.plugins:maven-dependency-plugin:3.9.0:build-classpath",
                "-DincludeScope=test",
            ]);
        self.run_required(&tool, directory, &mut command)?;
        metadata::read_reactor(self.root, &output)
    }

    fn run_required(
        &self,
        tool: &Path,
        directory: &Path,
        command: &mut Command,
    ) -> Result<Output, DiscoveryError> {
        let output = execute(
            directory,
            command.current_dir(directory),
            None,
            self.control,
        )?;
        if !output.status.success() {
            return Err(invalid(format!(
                "{} exited {}: {}\n{}",
                tool.display(),
                output.status.code().unwrap_or(-1),
                text(&output.stderr),
                text(&output.stdout)
            )));
        }
        Ok(output)
    }

    fn collect_coverage_versions(&mut self, modules: &[&Module]) {
        for module in modules {
            if let Some(version) = module
                .coverage
                .as_ref()
                .and_then(|coverage| coverage.version.as_ref())
            {
                self.versions
                    .insert(format!("jacoco:{}", module.path), version.clone());
            }
        }
    }
}

fn tool(root: &Path, project: &Path) -> Result<PathBuf, DiscoveryError> {
    let Some(wrapper) = maven_wrapper(root, project) else {
        return Ok(PathBuf::from("mvn"));
    };
    if !is_executable_wrapper(&wrapper) {
        return Err(invalid(format!(
            "Maven Wrapper must be a regular executable file: {}",
            wrapper.display()
        )));
    }
    Ok(wrapper)
}

fn collector(package: &Path) -> Result<PathBuf, DiscoveryError> {
    let direct = package.join("maven-metadata.jar");
    if direct.is_file() {
        return Ok(direct);
    }
    package.ancestors().map(|path| path.join("maven-metadata/target/maven-metadata.jar"))
        .find(|path| path.is_file()).ok_or_else(|| invalid(
            "Maven metadata collector is missing. Reinstall the matching CQC distribution or build maven-metadata/pom.xml."
        ))
}

fn unique<K: Ord, V>(values: impl IntoIterator<Item = (K, V)>) -> BTreeMap<K, V> {
    let mut groups = BTreeMap::new();
    for (key, value) in values {
        groups
            .entry(key)
            .and_modify(|previous| *previous = None)
            .or_insert(Some(value));
    }
    groups
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| (key, value)))
        .collect()
}

fn build_diagnostics(
    snapshot: &ProjectSnapshot,
    contexts: &BTreeMap<String, &Module>,
    reports: &BTreeMap<PathBuf, String>,
) -> Result<Vec<Value>, DiscoveryError> {
    let mut diagnostics = Vec::new();
    let covered = reports.values().collect::<HashSet<_>>();
    for module in snapshot
        .modules
        .iter()
        .filter(|module| module.language == Language::Java)
    {
        diagnostics.extend(module_diagnostics(
            snapshot,
            module,
            contexts.get(&module.path).copied(),
            covered.contains(&module.path),
        )?);
    }
    diagnostics.extend(classpath_diagnostics(contexts));
    Ok(diagnostics)
}

fn module_diagnostics(
    snapshot: &ProjectSnapshot,
    module: &ProjectModule,
    context: Option<&Module>,
    covered: bool,
) -> Result<Vec<Value>, DiscoveryError> {
    let mut diagnostics = Vec::new();
    if context.is_none() {
        diagnostics.push(diagnostic("java.classpath_missing", "Maven produced no evaluated metadata for this module; its semantic context remains unverified.", Some(&module.path)));
    }
    if !covered && needs_coverage(snapshot, module, context)? {
        let reason = context.and_then(|context| context.coverage.as_ref()).and_then(|coverage| coverage.reason.as_deref())
            .unwrap_or("Maven produced no module-owned JaCoCo report; tests may be absent or instrumentation unavailable.");
        diagnostics.push(diagnostic(
            "java.coverage_missing",
            reason,
            Some(&module.path),
        ));
    }
    Ok(diagnostics)
}

fn needs_coverage(
    snapshot: &ProjectSnapshot,
    module: &ProjectModule,
    context: Option<&Module>,
) -> Result<bool, DiscoveryError> {
    let paths = match context {
        Some(context) => context
            .contexts
            .iter()
            .filter(|set| set.name == "main")
            .flat_map(|context| context.source_roots.iter().cloned())
            .collect(),
        None => vec![
            snapshot
                .root
                .join(
                    Path::new(&module.path)
                        .parent()
                        .unwrap_or_else(|| Path::new("")),
                )
                .join("src/main/java"),
        ],
    };
    let roots = paths
        .iter()
        .map(|path| metadata::relative(&snapshot.root, path))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(snapshot.files.iter().any(|file| {
        super::is_source(file, Language::Java)
            && roots.iter().any(|root| classpath::belongs_to(file, root))
    }))
}

fn classpath_diagnostics(contexts: &BTreeMap<String, &Module>) -> impl Iterator<Item = Value> {
    contexts
        .values()
        .flat_map(|module| module.contexts.iter())
        .flat_map(|context| context.classpath.iter())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
                && !path.is_file()
        })
        .map(|path| {
            diagnostic(
                "java.classpath_missing",
                format!(
                    "Maven reported a missing classpath entry: {}",
                    path.display()
                ),
                None,
            )
        })
}

fn invalid(message: impl Into<String>) -> DiscoveryError {
    DiscoveryError::InvalidRequest(message.into())
}

fn diagnostic(code: &str, message: impl Into<String>, file: Option<&str>) -> Value {
    json!({"code": code, "message": message.into(), "file": file, "language": "java"})
}

fn text(bytes: &[u8]) -> std::borrow::Cow<'_, str> {
    String::from_utf8_lossy(bytes)
}

fn ordinal(first: &str, second: &str) -> Ordering {
    first.encode_utf16().cmp(second.encode_utf16())
}
