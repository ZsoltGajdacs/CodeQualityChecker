use std::fs;
use std::path::{Path, PathBuf};

use cqc_app::DiscoveryError;
use roxmltree::{Document, Node};

use super::invalid;

#[derive(Debug)]
pub(super) struct Module {
    pub path: String,
    pub main: PathBuf,
    pub tests: PathBuf,
    pub output: PathBuf,
    pub artifacts: Vec<(PathBuf, String)>,
    pub contexts: Vec<Context>,
    pub coverage: Option<Coverage>,
}

#[derive(Debug)]
pub(super) struct Context {
    pub name: String,
    pub source_roots: Vec<PathBuf>,
    pub classpath: Vec<PathBuf>,
}

#[derive(Debug)]
pub(super) struct Coverage {
    pub version: Option<String>,
    pub report: Option<PathBuf>,
    pub data: Option<PathBuf>,
    pub reason: Option<String>,
}

impl Module {
    pub fn local_report(&self) -> Option<PathBuf> {
        self.owned_file(self.coverage.as_ref()?.report.as_deref()?, "jacoco.xml")
    }

    pub fn execution_data(&self) -> Option<PathBuf> {
        self.owned_file(self.coverage.as_ref()?.data.as_deref()?, "jacoco.exec")
    }

    fn owned_file(&self, reported: &Path, name: &str) -> Option<PathBuf> {
        let path = self.output.join(name);
        (reported.is_absolute() && regular_file(&path) && absolute(reported) == absolute(&path))
            .then_some(path)
    }
}

pub(super) fn read_reactor(root: &Path, directory: &Path) -> Result<Vec<Module>, DiscoveryError> {
    let children = fs::read_dir(directory).map_err(|error| DiscoveryError::io(directory, error))?;
    let mut modules = Vec::new();
    for child in children {
        let child = child.map_err(|error| DiscoveryError::io(directory, error))?;
        if !child.file_name().to_string_lossy().starts_with("module-") {
            continue;
        }
        if child
            .file_type()
            .map_err(|error| DiscoveryError::io(child.path(), error))?
            .is_dir()
        {
            modules.push(child.path());
        }
    }
    modules.sort_unstable();
    modules
        .into_iter()
        .filter(|module| regular_file(&module.join("metadata.xml")))
        .map(|module| read_module(root, module))
        .collect()
}

fn read_module(root: &Path, output: PathBuf) -> Result<Module, DiscoveryError> {
    let path = output.join("metadata.xml");
    let xml = fs::read_to_string(&path).map_err(|error| DiscoveryError::io(&path, error))?;
    let document = Document::parse(&xml).map_err(|error| invalid(error.to_string()))?;
    let project = document.root_element();
    let pom = required(project, "pom")?;
    Ok(Module {
        path: relative(root, Path::new(pom))?,
        main: PathBuf::from(required(project, "mainOutput")?),
        tests: PathBuf::from(required(project, "testOutput")?),
        output,
        artifacts: artifacts(project)?,
        contexts: contexts(project)?,
        coverage: children(project, "coverage").next().map(coverage),
    })
}

fn contexts(project: Node<'_, '_>) -> Result<Vec<Context>, DiscoveryError> {
    children(project, "context")
        .map(|context| {
            let name = context
                .attribute("sourceSet")
                .ok_or_else(|| invalid("Missing Maven source set."))?;
            Ok(Context {
                name: name.to_owned(),
                source_roots: paths(context, "sourceRoot"),
                classpath: paths(context, "classpath"),
            })
        })
        .collect()
}

fn artifacts(project: Node<'_, '_>) -> Result<Vec<(PathBuf, String)>, DiscoveryError> {
    children(project, "artifact")
        .map(|artifact| {
            let name = artifact
                .attribute("sourceSet")
                .ok_or_else(|| invalid("Missing artifact source set."))?;
            Ok((
                PathBuf::from(artifact.text().unwrap_or_default()),
                name.to_owned(),
            ))
        })
        .collect()
}

fn coverage(coverage: Node<'_, '_>) -> Coverage {
    Coverage {
        version: coverage.attribute("version").map(str::to_owned),
        report: coverage.attribute("report").map(PathBuf::from),
        data: coverage.attribute("data").map(PathBuf::from),
        reason: coverage.attribute("reason").map(str::to_owned),
    }
}

fn required<'a>(project: Node<'a, '_>, field: &str) -> Result<&'a str, DiscoveryError> {
    children(project, field)
        .next()
        .map(|value| value.text().unwrap_or_default())
        .ok_or_else(|| invalid(format!("Missing Maven metadata field: {field}")))
}

fn paths(node: Node<'_, '_>, field: &str) -> Vec<PathBuf> {
    children(node, field)
        .map(|child| PathBuf::from(child.text().unwrap_or_default()))
        .collect()
}

fn children<'a, 'input>(
    node: Node<'a, 'input>,
    field: &str,
) -> impl Iterator<Item = Node<'a, 'input>> {
    node.children()
        .filter(move |child| child.has_tag_name(field))
}

pub(super) fn regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
}

pub(super) fn absolute(path: &Path) -> PathBuf {
    if let Ok(canonical) = path.canonicalize() {
        return canonical;
    }
    if let Some((parent, name)) = path.parent().zip(path.file_name()) {
        return absolute(parent).join(name);
    }
    path.to_owned()
}

pub(super) fn relative(root: &Path, path: &Path) -> Result<String, DiscoveryError> {
    let root = absolute(root);
    let absolute = absolute(path);
    let relative = absolute.strip_prefix(root).map_err(|_| {
        invalid(format!(
            "Maven source/project path is outside the project root: {}",
            path.display()
        ))
    })?;
    if relative.as_os_str().is_empty() {
        return Ok(".".to_owned());
    }
    Ok(relative.to_string_lossy().replace('\\', "/"))
}
