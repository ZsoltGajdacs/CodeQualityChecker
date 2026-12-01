pub(crate) mod config;
pub(crate) mod git;
mod glob;
pub(crate) mod language;
pub(crate) mod text;

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use cqc_app::{
    Diagnostic, DiagnosticScope, Discovery, DiscoveryControl, DiscoveryError, DiscoveryRequest,
    ProjectModule, ProjectSnapshot, Scope,
};
use sha2::{Digest, Sha256};

pub(crate) use config::default_project_config_json;
use config::load_quality_config;

use self::glob::Glob;
use self::language::{DEFINITIONS, LanguageFiles, prerequisites};

const EXCLUDED: &[&str] = &[
    ".git",
    ".cqc",
    ".backlog",
    ".serena",
    "bin",
    "obj",
    "target",
    "node_modules",
    "vendor",
    "dist",
    "TestResults",
];
const OTHER_EXTENSIONS: &[&str] = &[
    ".py", ".go", ".rs", ".js", ".jsx", ".ts", ".tsx", ".clj", ".kt", ".vb", ".fs",
];

pub struct FileDiscovery {
    distribution: PathBuf,
}

impl Default for FileDiscovery {
    fn default() -> Self {
        let distribution = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(Path::to_owned))
            .unwrap_or_default();
        Self::new(distribution)
    }
}

impl FileDiscovery {
    pub fn new(distribution: PathBuf) -> Self {
        Self { distribution }
    }
}

impl Discovery for FileDiscovery {
    fn discover_with_control(
        &self,
        request: &DiscoveryRequest,
        control: &DiscoveryControl,
    ) -> Result<ProjectSnapshot, DiscoveryError> {
        control.check()?;
        let cwd = std::env::current_dir().map_err(|error| DiscoveryError::io(".", error))?;
        let root = full_path(&cwd, &request.root);
        if !root.is_dir() {
            return Err(invalid("Project root must be an existing directory."));
        }
        let scan = FileScan {
            root: &root,
            control,
            definitions: DEFINITIONS.iter().map(LanguageFiles::new).collect(),
        };
        let (quality_config, configuration_fingerprint) =
            load_quality_config(&root, request.config_path.as_deref())?;
        let exclude = quality_config
            .exclude
            .iter()
            .map(|pattern| Glob::new(pattern))
            .collect::<Vec<_>>();
        let mut inventory = scan.enumerate(&exclude)?;
        let forced_inputs = scan.ignored_build_inputs(&inventory);
        git::remove_ignored(&root, &mut inventory, control)?;
        let files = scan.source_files(&inventory)?;
        let selected_files = select(&root, &files, &request.scope, control)?;
        let modules = scan.modules(&inventory, &files)?;
        let source_fingerprint = scan.fingerprint(&inventory, forced_inputs, &modules)?;
        let diagnostics = classify(
            diagnostics(&scan.definitions, &inventory, &modules),
            &files,
            &selected_files,
        );
        let prerequisites = classify(
            prerequisites(&root, &self.distribution, &modules, control),
            &files,
            &selected_files,
        );
        control.check()?;
        Ok(ProjectSnapshot {
            root,
            files,
            selected_files,
            modules,
            source_fingerprint,
            quality_config,
            configuration_fingerprint,
            diagnostics,
            prerequisites,
        })
    }
}

fn invalid(message: impl Into<String>) -> DiscoveryError {
    DiscoveryError::InvalidRequest(message.into())
}

fn ordinal(left: &str, right: &str) -> Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

fn full_path(base: &Path, path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in base.join(path).components() {
        match component {
            Component::ParentDir => {
                result.pop();
            }
            Component::CurDir => {}
            _ => result.push(component),
        }
    }
    result
}

fn relative(root: &Path, path: &Path) -> Result<String, DiscoveryError> {
    let path = path
        .strip_prefix(root)
        .map_err(|_| invalid("Selected paths must be inside the project root."))?;
    if path.as_os_str().is_empty() {
        return Ok(".".to_owned());
    }
    let value = path
        .to_str()
        .ok_or_else(|| invalid(format!("Path is not valid Unicode: {}", path.display())))?;
    if cfg!(unix) && value.contains('\\') {
        return Err(invalid(format!(
            "Path contains a backslash that cannot be represented as a repository path: {}",
            path.display()
        )));
    }
    Ok(value.replace('\\', "/"))
}

struct FileScan<'a> {
    root: &'a Path,
    control: &'a DiscoveryControl,
    definitions: Vec<LanguageFiles>,
}

impl FileScan<'_> {
    fn enumerate(&self, exclude: &[Glob]) -> Result<Vec<String>, DiscoveryError> {
        let mut files = Vec::new();
        let mut directories = vec![self.root.to_owned()];
        while let Some(directory) = directories.pop() {
            self.control.check()?;
            let read =
                fs::read_dir(&directory).map_err(|error| DiscoveryError::io(&directory, error))?;
            for entry in read {
                self.control.check()?;
                let entry = entry.map_err(|error| DiscoveryError::io(&directory, error))?;
                self.inventory_entry(entry, &mut directories, &mut files)?;
            }
        }
        files.retain(|file| !exclude.iter().any(|pattern| pattern.matches(file)));
        files.sort_by(|left, right| ordinal(left, right));
        Ok(files)
    }

    fn inventory_entry(
        &self,
        entry: fs::DirEntry,
        directories: &mut Vec<PathBuf>,
        files: &mut Vec<String>,
    ) -> Result<(), DiscoveryError> {
        if EXCLUDED
            .iter()
            .any(|name| entry.file_name().eq_ignore_ascii_case(name))
        {
            return Ok(());
        }
        let path = entry.path();
        let kind = entry
            .file_type()
            .map_err(|error| DiscoveryError::io(&path, error))?;
        if kind.is_dir() {
            directories.push(path);
        } else if kind.is_file() {
            files.push(relative(self.root, &path)?);
        }
        Ok(())
    }

    fn ignored_build_inputs(&self, inventory: &[String]) -> Vec<String> {
        inventory
            .iter()
            .filter(|file| {
                self.definitions
                    .iter()
                    .any(|definition| definition.ignored_build_input(file))
            })
            .cloned()
            .collect()
    }

    fn source_files(&self, inventory: &[String]) -> Result<Vec<String>, DiscoveryError> {
        let mut files = Vec::new();
        for file in inventory.iter().filter(|file| self.is_source(file)) {
            self.control.check()?;
            if self
                .definitions
                .iter()
                .any(|definition| definition.has_generated_suffix(file))
            {
                continue;
            }
            let path = self.root.join(file);
            let generated = text::has_generated_marker(&path)
                .map_err(|error| DiscoveryError::io(&path, error))?;
            if !generated {
                files.push(file.clone());
            }
        }
        Ok(files)
    }

    fn is_source(&self, file: &str) -> bool {
        self.definitions
            .iter()
            .any(|definition| definition.is_source(file))
    }

    fn modules(
        &self,
        inventory: &[String],
        files: &[String],
    ) -> Result<Vec<ProjectModule>, DiscoveryError> {
        let manifests = self.definitions.iter().flat_map(|definition| {
            inventory
                .iter()
                .filter(move |file| definition.is_manifest(file))
                .map(move |file| (definition, file))
        });
        let mut modules = manifests
            .map(|(definition, file)| {
                self.control.check()?;
                definition.describe_manifest(self.root, file)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let source_only = self
            .definitions
            .iter()
            .filter(|definition| {
                files.iter().any(|file| definition.is_source(file))
                    && !modules
                        .iter()
                        .any(|module| module.language == definition.language())
            })
            .map(|definition| ProjectModule {
                language: definition.language(),
                path: ".".to_owned(),
                integration: "source-only",
                supported: false,
            })
            .collect::<Vec<_>>();
        modules.extend(source_only);
        modules.sort_by(|left, right| ordinal(&left.path, &right.path));
        Ok(modules)
    }

    fn fingerprint(
        &self,
        inventory: &[String],
        forced_inputs: Vec<String>,
        modules: &[ProjectModule],
    ) -> Result<String, DiscoveryError> {
        let active: Vec<_> = self
            .definitions
            .iter()
            .filter(|definition| {
                modules
                    .iter()
                    .any(|module| module.language == definition.language())
            })
            .collect();
        let mut inputs: Vec<_> = inventory
            .iter()
            .filter(|file| {
                self.is_source(file)
                    || active
                        .iter()
                        .any(|definition| definition.is_build_input(file))
            })
            .cloned()
            .chain(forced_inputs)
            .collect();
        inputs.sort_by(|left, right| ordinal(left, right));
        inputs.dedup();
        let mut fingerprint = Sha256::new();
        for file in inputs {
            self.control.check()?;
            let path = self.root.join(&file);
            self.append_hash(&path, &file, &mut fingerprint)?;
            #[cfg(unix)]
            if self
                .definitions
                .iter()
                .any(|definition| definition.executable_build_input(&file))
            {
                append_mode(&path, &file, &mut fingerprint)
                    .map_err(|error| DiscoveryError::io(&path, error))?;
            }
        }
        Ok(format!("{:x}", fingerprint.finalize()))
    }

    fn append_hash(
        &self,
        path: &Path,
        name: &str,
        fingerprint: &mut Sha256,
    ) -> Result<(), DiscoveryError> {
        let mut file = File::open(path).map_err(|error| DiscoveryError::io(path, error))?;
        let mut data = [0; 64 * 1024];
        let mut digest = Sha256::new();
        loop {
            self.control.check()?;
            let bytes = file
                .read(&mut data)
                .map_err(|error| DiscoveryError::io(path, error))?;
            if bytes == 0 {
                break;
            }
            digest.update(&data[..bytes]);
        }
        fingerprint.update(name.as_bytes());
        fingerprint.update([0]);
        fingerprint.update(format!("{:x}\n", digest.finalize()));
        Ok(())
    }
}

fn select(
    root: &Path,
    files: &[String],
    scope: &Scope,
    control: &DiscoveryControl,
) -> Result<Vec<String>, DiscoveryError> {
    control.check()?;
    match scope {
        Scope::Repository => Ok(files.to_owned()),
        Scope::Paths(paths) => {
            if paths.is_empty() {
                return Err(invalid("Paths scope requires at least one path."));
            }
            let paths = paths
                .iter()
                .map(|path| relative(root, &full_path(root, path)))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(files
                .iter()
                .filter(|file| paths.iter().any(|prefix| contains_path(prefix, file)))
                .cloned()
                .collect())
        }
        Scope::Changed { git_base } => {
            let changed = git::changed(root, git_base.as_deref(), control)?;
            Ok(files
                .iter()
                .filter(|file| changed.contains(*file))
                .cloned()
                .collect())
        }
    }
}

fn contains_path(prefix: &str, path: &str) -> bool {
    prefix == "."
        || path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

#[cfg(unix)]
fn append_mode(path: &Path, name: &str, fingerprint: &mut Sha256) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(path)?.permissions().mode() & 0o7777;
    fingerprint.update(format!("mode\0{name}\0{mode}\n"));
    Ok(())
}

fn diagnostics(
    definitions: &[LanguageFiles],
    inventory: &[String],
    modules: &[ProjectModule],
) -> Vec<Diagnostic> {
    let extensions: BTreeSet<_> = inventory
        .iter()
        .filter(|file| {
            !definitions
                .iter()
                .any(|definition| definition.is_source(file))
        })
        .map(|file| language::extension(file).to_ascii_lowercase())
        .filter(|extension| OTHER_EXTENSIONS.contains(&extension.as_str()))
        .collect();
    let mut diagnostics: Vec<_> = extensions
        .into_iter()
        .map(|extension| Diagnostic {
            code: "unsupported_language",
            message: format!("Files with {extension} extension are not analyzed."),
            file: None,
            language: None,
            extension: Some(extension),
            scope: DiagnosticScope::Project,
        })
        .collect();
    diagnostics.extend(
        modules
            .iter()
            .filter(|module| !module.supported)
            .map(|module| Diagnostic {
                code: "unsupported_integration",
                message: format!("{} has source-only support.", module.integration),
                file: Some(module.path.clone()),
                language: Some(module.language),
                extension: None,
                scope: DiagnosticScope::Project,
            }),
    );
    diagnostics
}

fn classify(
    mut diagnostics: Vec<Diagnostic>,
    files: &[String],
    selected_files: &[String],
) -> Vec<Diagnostic> {
    for diagnostic in &mut diagnostics {
        if let Some(file) = &diagnostic.file {
            diagnostic.scope = if selected_files
                .binary_search_by(|selected| ordinal(selected, file))
                .is_ok()
            {
                DiagnosticScope::Selected
            } else if files
                .binary_search_by(|source| ordinal(source, file))
                .is_ok()
            {
                DiagnosticScope::Context
            } else {
                DiagnosticScope::Project
            };
        }
    }
    diagnostics.sort_by(|left, right| {
        (left.scope != DiagnosticScope::Selected)
            .cmp(&(right.scope != DiagnosticScope::Selected))
            .then_with(|| ordinal(left.code, right.code))
            .then_with(|| {
                ordinal(
                    left.file.as_deref().unwrap_or(""),
                    right.file.as_deref().unwrap_or(""),
                )
            })
    });
    diagnostics
}
