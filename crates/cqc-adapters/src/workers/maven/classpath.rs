use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use cqc_app::{DiscoveryControl, DiscoveryError, ProjectSnapshot};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::metadata::{self, Context, Module};
use super::{MANIFEST, invalid, ordinal};

pub(super) fn stage(
    snapshot: &ProjectSnapshot,
    run_directory: &Path,
    modules: &[&Module],
    control: &DiscoveryControl,
) -> Result<(), DiscoveryError> {
    let mut stage = ContextStage {
        snapshot,
        entries: Entries::new(control),
        ownership: OutputOwnership::new(modules.iter().copied()),
    };
    let mut contexts = Vec::new();
    for module in modules {
        for context in &module.contexts {
            contexts.push(stage.context_json(module, context)?);
        }
    }
    contexts.sort_by(|first, second| ordinal(as_id(first), as_id(second)));
    let path = run_directory.join(MANIFEST);
    let manifest = json!({"schemaVersion": "3", "sourceFingerprint": snapshot.source_fingerprint, "contexts": contexts});
    fs::write(
        &path,
        serde_json::to_vec_pretty(&manifest).expect("serialize Maven manifest"),
    )
    .map_err(|error| DiscoveryError::io(path, error))
}

fn as_id(context: &Value) -> &str {
    context["id"].as_str().expect("constructed context ID")
}

struct ContextStage<'a> {
    snapshot: &'a ProjectSnapshot,
    entries: Entries<'a>,
    ownership: OutputOwnership,
}

impl ContextStage<'_> {
    fn context_json(
        &mut self,
        module: &Module,
        context: &Context,
    ) -> Result<Value, DiscoveryError> {
        let id = format!("{}#{}", module.path, context.name);
        let test_id = format!("{}#test", module.path);
        let reachable = self
            .ownership
            .references(context)
            .into_iter()
            .flat_map(|(_, contexts)| contexts.iter())
            .filter(|target| *target != &id && (context.name == "test" || *target != &test_id))
            .collect::<HashSet<_>>();
        let mut reachable = reachable.into_iter().collect::<Vec<_>>();
        reachable.sort_by(|first, second| ordinal(first, second));
        let roots = source_roots(self.snapshot, context)?;
        let classpath: Result<Vec<_>, _> = context
            .classpath
            .iter()
            .filter(|path| include_entry(module, path))
            .map(|path| self.entries.read(path))
            .collect();
        Ok(json!({
            "id": id, "modulePath": module.path, "sourceSet": context.name,
            "sourceRoots": roots, "classpath": classpath?, "reachableContexts": reachable
        }))
    }
}

fn include_entry(module: &Module, path: &Path) -> bool {
    path.exists() || (path != module.main && path != module.tests)
}

fn source_roots(
    snapshot: &ProjectSnapshot,
    context: &Context,
) -> Result<Vec<String>, DiscoveryError> {
    let mut roots = Vec::new();
    for path in context.source_roots.iter().filter(|path| path.is_dir()) {
        let relative = metadata::relative(&snapshot.root, path)?;
        if relative.split('/').any(|fragment| fragment == "target") || roots.contains(&relative) {
            continue;
        }
        if relative == "."
            || snapshot
                .files
                .iter()
                .any(|file| belongs_to(file, &relative))
        {
            roots.push(relative);
        }
    }
    Ok(roots)
}

pub(super) fn belongs_to(file: &str, directory: &str) -> bool {
    file.strip_prefix(directory)
        .is_some_and(|relative| relative.starts_with('/'))
}

pub(super) struct OutputOwnership(HashMap<PathBuf, Vec<String>>);

impl OutputOwnership {
    pub fn new<'a>(modules: impl IntoIterator<Item = &'a Module>) -> Self {
        let mut ownership = Self(HashMap::new());
        for module in modules {
            ownership.add(&module.main, &module.path, "main");
            ownership.add(&module.tests, &module.path, "test");
            for (artifact, set) in &module.artifacts {
                ownership.add(artifact, &module.path, set);
            }
        }
        ownership
    }

    fn add(&mut self, path: &Path, module: &str, set: &str) {
        let id = format!("{module}#{set}");
        let sources = self.0.entry(metadata::absolute(path)).or_default();
        if !sources.contains(&id) {
            sources.push(id);
        }
    }

    pub fn references(&self, context: &Context) -> Vec<(PathBuf, &[String])> {
        let mut seen = HashSet::new();
        context
            .classpath
            .iter()
            .map(|path| metadata::absolute(path))
            .filter(|path| seen.insert(path.clone()))
            .map(|path| {
                let owners = self.0.get(&path).map(Vec::as_slice).unwrap_or_default();
                (path, owners)
            })
            .collect()
    }
}

struct Entries<'a> {
    values: HashMap<PathBuf, Value>,
    control: &'a DiscoveryControl,
}

impl<'a> Entries<'a> {
    fn new(control: &'a DiscoveryControl) -> Self {
        Self {
            values: HashMap::new(),
            control,
        }
    }

    fn read(&mut self, path: &Path) -> Result<Value, DiscoveryError> {
        self.control.check()?;
        let path = metadata::absolute(path);
        if let Some(value) = self.values.get(&path) {
            return Ok(value.clone());
        }
        let (kind, digest) = if path.is_dir() {
            ("directory", hash_directory(&path, self.control)?)
        } else if path.is_file() {
            ("jar", format!("{:x}", hash_file(&path, self.control)?))
        } else {
            ("jar", "0".repeat(64))
        };
        let value = json!({"path": path.to_string_lossy(), "kind": kind, "sha256": digest});
        self.values.insert(path, value.clone());
        Ok(value)
    }
}

fn hash_directory(path: &Path, control: &DiscoveryControl) -> Result<String, DiscoveryError> {
    let mut classes = Vec::new();
    list_classes(path, control, &mut classes)?;
    let relative = |file: &Path| metadata::relative(path, file);
    let mut classes = classes
        .into_iter()
        .map(|file| relative(&file).map(|name| (name, file)))
        .collect::<Result<Vec<_>, _>>()?;
    classes.sort_by(|first, second| ordinal(&first.0, &second.0));
    let mut digest = Sha256::new();
    for (name, file) in classes {
        digest.update(name.as_bytes());
        digest.update([0]);
        digest.update(hash_file(&file, control)?);
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn list_classes(
    path: &Path,
    control: &DiscoveryControl,
    classes: &mut Vec<PathBuf>,
) -> Result<(), DiscoveryError> {
    control.check()?;
    let attributes = fs::symlink_metadata(path).map_err(|error| DiscoveryError::io(path, error))?;
    if attributes.file_type().is_symlink() {
        return Err(invalid(format!(
            "Classpath output contains a symbolic link: {}",
            path.display()
        )));
    }
    if attributes.is_dir() {
        for entry in fs::read_dir(path).map_err(|error| DiscoveryError::io(path, error))? {
            let entry = entry.map_err(|error| DiscoveryError::io(path, error))?;
            list_classes(&entry.path(), control, classes)?;
        }
    } else if path
        .extension()
        .is_some_and(|extension| extension == "class")
    {
        classes.push(path.to_owned());
    }
    Ok(())
}

fn hash_file(
    path: &Path,
    control: &DiscoveryControl,
) -> Result<sha2::digest::Output<Sha256>, DiscoveryError> {
    let mut file = File::open(path).map_err(|error| DiscoveryError::io(path, error))?;
    let mut digest = Sha256::new();
    let mut buffer = [0; 16 * 1024];
    loop {
        control.check()?;
        let size = file
            .read(&mut buffer)
            .map_err(|error| DiscoveryError::io(path, error))?;
        if size == 0 {
            return Ok(digest.finalize());
        }
        digest.update(&buffer[..size]);
    }
}
