use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use cqc_app::{DiscoveryControl, DiscoveryError};
use serde_json::{Value, json};

use super::super::classpath::OutputOwnership;
use super::super::metadata::{Module, absolute, regular_file};
use super::super::{diagnostic, invalid, text};
use super::jacoco_xml;
use crate::process::execute;
use crate::workers::command;

const DOWNSTREAM: &str = "downstream.xml";
const FAILURE: &str = "java.coverage_aggregation_failed";

pub(in crate::workers) struct Downstream<'a> {
    pub package: &'a Path,
    pub root: &'a Path,
    pub control: &'a DiscoveryControl,
}

impl Downstream<'_> {
    pub fn merge(
        &self,
        reactors: &[Vec<Module>],
        reports: &mut BTreeMap<PathBuf, String>,
    ) -> Result<Vec<Value>, DiscoveryError> {
        let mut counts = HashMap::new();
        for module in reactors.iter().flatten() {
            *counts.entry(module.path.as_str()).or_insert(0_u32) += 1;
        }
        let mut diagnostics = Vec::new();
        for reactor in reactors {
            let modules = reactor
                .iter()
                .filter(|module| counts[module.path.as_str()] == 1)
                .map(|module| (module.path.as_str(), module))
                .collect();
            diagnostics.extend(self.apply(&modules, reports)?);
        }
        Ok(diagnostics)
    }

    fn apply(
        &self,
        modules: &BTreeMap<&str, &Module>,
        reports: &mut BTreeMap<PathBuf, String>,
    ) -> Result<Vec<Value>, DiscoveryError> {
        let Some(request) = build_request(modules) else {
            return Ok(Vec::new());
        };
        let response = match self.run(&request) {
            Ok(response) => response,
            Err(error @ (DiscoveryError::Cancelled | DiscoveryError::TimedOut)) => {
                return Err(error);
            }
            Err(error) => return Ok(vec![diagnostic(FAILURE, error.to_string(), None)]),
        };
        let mut diagnostics = read_problems(&response);
        let mut seen = HashSet::new();
        for module in response["reports"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if seen.insert(module)
                && let Err(error) = apply_report(module, modules[module], reports)
            {
                diagnostics.push(diagnostic(FAILURE, error.to_string(), Some(module)));
            }
        }
        Ok(diagnostics)
    }

    fn run(&self, request: &Value) -> Result<Value, DiscoveryError> {
        let mut process = command::java(self.package, Some("cqc.CoverageMain"))
            .ok_or_else(|| invalid("Java coverage worker is unavailable."))?;
        let payload = serde_json::to_vec(request).expect("serialize Java coverage request");
        let output = execute(
            self.root,
            process.current_dir(self.root),
            Some(&payload),
            self.control,
        )?;
        if !output.status.success() {
            return Err(invalid(format!(
                "Java coverage worker failed: {}",
                text(&output.stderr).trim()
            )));
        }
        let response =
            serde_json::from_slice(&output.stdout).map_err(|error| invalid(error.to_string()))?;
        verify_response(request, &response)?;
        Ok(response)
    }
}

fn build_request(modules: &BTreeMap<&str, &Module>) -> Option<Value> {
    let ownership = OutputOwnership::new(modules.values().copied());
    let outputs = MainOutputs::new(modules);
    let inputs = modules
        .values()
        .filter_map(|module| input(module, &ownership, &outputs))
        .collect::<Vec<_>>();
    if !inputs.iter().any(|entry| {
        entry["visibleModules"]
            .as_array()
            .is_some_and(|visible| !visible.is_empty())
    }) {
        return None;
    }
    let owners = modules.values().filter(|module| module.main.is_dir()).map(|module| json!({
        "module": module.path, "classes": absolute(&module.main), "localReport": module.local_report().is_some(),
        "report": module.output.join(DOWNSTREAM)
    })).collect::<Vec<_>>();
    Some(json!({"owners": owners, "inputs": inputs}))
}

struct MainOutputs<'a> {
    directories: HashMap<PathBuf, Vec<&'a str>>,
    contexts: HashMap<String, &'a str>,
}

impl<'a> MainOutputs<'a> {
    fn new(modules: &BTreeMap<&'a str, &Module>) -> Self {
        let mut outputs = Self {
            directories: HashMap::new(),
            contexts: HashMap::new(),
        };
        for (&key, module) in modules.iter().filter(|(_, module)| module.main.is_dir()) {
            outputs
                .directories
                .entry(absolute(&module.main))
                .or_default()
                .push(key);
            outputs.contexts.insert(format!("{key}#main"), key);
        }
        outputs
    }

    fn production(&self, refs: &[(PathBuf, &[String])]) -> BTreeMap<&'a str, Vec<PathBuf>> {
        let mut production = BTreeMap::<_, Vec<_>>::new();
        for (path, contexts) in refs {
            let directory_owners = self.directories.get(path).into_iter().flatten().copied();
            let archive_owner = self.archive_owner(path, contexts).into_iter();
            for owner in directory_owners.chain(archive_owner) {
                production.entry(owner).or_default().push(path.clone());
            }
        }
        production
    }

    fn archive_owner(&self, path: &Path, contexts: &[String]) -> Option<&'a str> {
        let [context] = contexts else {
            return None;
        };
        regular_file(path)
            .then(|| self.contexts.get(context).copied())
            .flatten()
    }

    fn competing(&self, path: &Path, contexts: &[String], test_classes: Option<&Path>) -> bool {
        Some(path) != test_classes
            && (path.is_dir() || regular_file(path))
            && (!self.directories.contains_key(path)
                || contexts.iter().any(|context| context.ends_with("#test")))
    }
}

fn input(module: &Module, ownership: &OutputOwnership, outputs: &MainOutputs<'_>) -> Option<Value> {
    let data = module.execution_data()?;
    let test_set = module
        .contexts
        .iter()
        .find(|context| context.name == "test");
    let references = test_set
        .map(|set| ownership.references(set))
        .unwrap_or_default();
    let tests = module.tests.is_dir().then(|| absolute(&module.tests));
    let production = outputs.production(&references);
    let visible = production
        .keys()
        .filter(|&&owner| owner != module.path)
        .collect::<Vec<_>>();
    let competing = references
        .iter()
        .filter(|(path, contexts)| outputs.competing(path, contexts, tests.as_deref()))
        .map(|(path, _)| path)
        .collect::<Vec<_>>();
    Some(json!({
        "module": module.path, "data": data, "testClasses": tests, "visibleModules": visible,
        "agentVersion": module.coverage.as_ref().and_then(|coverage| coverage.version.as_deref()),
        "competingPaths": competing, "productionPaths": production
    }))
}

fn verify_response(request: &Value, response: &Value) -> Result<(), DiscoveryError> {
    let known = request["owners"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|owner| owner["module"].as_str())
        .collect::<HashSet<_>>();
    let reports = response["reports"]
        .as_array()
        .ok_or_else(|| invalid("Java coverage worker returned no response."))?;
    if reports
        .iter()
        .any(|module| module.as_str().is_none_or(|module| !known.contains(module)))
    {
        return Err(invalid("Java coverage worker returned an unknown module."));
    }
    Ok(())
}

fn read_problems(response: &Value) -> Vec<Value> {
    response["diagnostics"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|problem| {
            diagnostic(
                problem["code"].as_str().unwrap_or(FAILURE),
                problem["message"]
                    .as_str()
                    .unwrap_or("Java coverage worker returned invalid diagnostics."),
                problem["module"].as_str(),
            )
        })
        .collect()
}

fn apply_report(
    module: &str,
    source: &Module,
    reports: &mut BTreeMap<PathBuf, String>,
) -> Result<(), DiscoveryError> {
    let overlay = source.output.join(DOWNSTREAM);
    if !regular_file(&overlay) {
        return Err(invalid("Expected downstream coverage report is missing."));
    }
    let report = if let Some(local) = source.local_report() {
        let combined = source.output.join("combined.xml");
        combine(&local, &overlay, &combined)?;
        reports.remove(&local);
        combined
    } else {
        overlay
    };
    reports.insert(report, module.to_owned());
    Ok(())
}

fn combine(local: &Path, overlay: &Path, combined: &Path) -> Result<(), DiscoveryError> {
    let local_xml = fs::read_to_string(local).map_err(|error| DiscoveryError::io(local, error))?;
    let overlay_xml =
        fs::read_to_string(overlay).map_err(|error| DiscoveryError::io(overlay, error))?;
    let local = jacoco_xml(&local_xml)?;
    let overlay = jacoco_xml(&overlay_xml)?;
    let replacement = super::super::unique(
        class_nodes(&overlay).map(|class| (class.attribute("name"), class.range())),
    );
    let mut output =
        File::create_new(combined).map_err(|error| DiscoveryError::io(combined, error))?;
    let mut position = 0;
    for class in class_nodes(&local) {
        let Some(overlay) = replacement.get(&class.attribute("name")).cloned() else {
            continue;
        };
        let range = class.range();
        output
            .write_all(&local_xml.as_bytes()[position..range.start])
            .and_then(|()| output.write_all(&overlay_xml.as_bytes()[overlay]))
            .map_err(|error| DiscoveryError::io(combined, error))?;
        position = range.end;
    }
    output
        .write_all(&local_xml.as_bytes()[position..])
        .map_err(|error| DiscoveryError::io(combined, error))
}

fn class_nodes<'a, 'input>(
    report: &'a roxmltree::Document<'input>,
) -> impl Iterator<Item = roxmltree::Node<'a, 'input>> {
    report
        .descendants()
        .filter(|node| node.has_tag_name("class"))
}
