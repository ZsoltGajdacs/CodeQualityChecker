use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use cqc_app::{
    Diagnostic, DiagnosticScope, DiscoveryControl, DiscoveryError, Language, ProjectModule,
};

use super::{full_path, glob::Glob, relative, text};

pub(super) struct Definition {
    language: Language,
    extensions: &'static [&'static str],
    manifest: &'static str,
    generated: &'static [&'static str],
    build_inputs: &'static [&'static str],
    ignored_build_inputs: &'static [&'static str],
    executable_build_inputs: &'static [&'static str],
    build_tool: Option<&'static str>,
}

pub(super) const DEFINITIONS: &[Definition] = &[
    Definition {
        language: Language::CSharp,
        extensions: &[".cs"],
        manifest: "*.csproj",
        generated: &[".g.cs", ".generated.cs", ".designer.cs"],
        build_inputs: &[
            "**/*.props",
            "**/*.targets",
            "**/global.json",
            "**/NuGet.Config",
            "**/nuget.config",
            "**/packages.lock.json",
        ],
        ignored_build_inputs: &[],
        executable_build_inputs: &[],
        build_tool: Some("dotnet"),
    },
    Definition {
        language: Language::Java,
        extensions: &[".java"],
        manifest: "pom.xml",
        generated: &[],
        build_inputs: &["**/.mvn/**", "**/settings.xml", "**/mvnw", "**/mvnw.cmd"],
        ignored_build_inputs: &["**/.mvn/wrapper/**", "**/mvnw", "**/mvnw.cmd"],
        executable_build_inputs: &["**/mvnw"],
        build_tool: Some("java"),
    },
    Definition {
        language: Language::TypeScript,
        extensions: &[".ts", ".tsx"],
        manifest: "tsconfig*.json",
        generated: &[".d.ts"],
        build_inputs: &[
            "**/package.json",
            "**/package-lock.json",
            "**/npm-shrinkwrap.json",
            "**/pnpm-lock.yaml",
            "**/pnpm-workspace.yaml",
            "**/yarn.lock",
            "**/bun.lock",
            "**/bun.lockb",
            "**/*.d.mts",
            "**/*.d.cts",
        ],
        ignored_build_inputs: &[],
        executable_build_inputs: &[],
        build_tool: None,
    },
];

pub(super) struct LanguageFiles {
    definition: &'static Definition,
    manifest: Glob,
    build_inputs: Vec<Glob>,
    ignored_build_inputs: Vec<Glob>,
    executable_build_inputs: Vec<Glob>,
}

impl LanguageFiles {
    pub(super) fn new(definition: &'static Definition) -> Self {
        let patterns = |values: &[&str]| values.iter().map(|value| Glob::new(value)).collect();
        Self {
            definition,
            manifest: Glob::new(definition.manifest),
            build_inputs: patterns(definition.build_inputs),
            ignored_build_inputs: patterns(definition.ignored_build_inputs),
            executable_build_inputs: patterns(definition.executable_build_inputs),
        }
    }

    pub(super) fn language(&self) -> Language {
        self.definition.language
    }

    pub(super) fn is_manifest(&self, file: &str) -> bool {
        let name = file.rsplit('/').next().unwrap_or(file);
        self.manifest.matches(name)
    }

    pub(super) fn is_source(&self, file: &str) -> bool {
        let extension = extension(file);
        self.definition
            .extensions
            .iter()
            .any(|value| extension.eq_ignore_ascii_case(value))
    }

    pub(super) fn has_generated_suffix(&self, file: &str) -> bool {
        self.definition.generated.iter().any(|suffix| {
            file.as_bytes()
                .get(file.len().saturating_sub(suffix.len())..)
                .is_some_and(|tail| tail.eq_ignore_ascii_case(suffix.as_bytes()))
        })
    }

    pub(super) fn is_build_input(&self, file: &str) -> bool {
        self.is_manifest(file)
            || self
                .build_inputs
                .iter()
                .any(|pattern| pattern.matches(file))
    }

    pub(super) fn ignored_build_input(&self, file: &str) -> bool {
        self.ignored_build_inputs
            .iter()
            .any(|pattern| pattern.matches(file))
    }

    pub(super) fn executable_build_input(&self, file: &str) -> bool {
        self.executable_build_inputs
            .iter()
            .any(|pattern| pattern.matches(file))
    }

    pub(super) fn describe_manifest(
        &self,
        root: &Path,
        file: &str,
    ) -> Result<ProjectModule, DiscoveryError> {
        let (integration, supported) = match self.language() {
            Language::CSharp => describe_csharp(root, file)?,
            Language::Java => ("maven", true),
            Language::TypeScript => ("typescript-config", false),
        };
        Ok(ProjectModule {
            language: self.language(),
            path: file.to_owned(),
            integration,
            supported,
        })
    }
}

pub(super) fn extension(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    let extension = name.rfind('.').map(|index| &name[index..]).unwrap_or("");
    if extension == "." { "" } else { extension }
}

fn describe_csharp(root: &Path, file: &str) -> Result<(&'static str, bool), DiscoveryError> {
    let path = root.join(file);
    let xml = text::read(&path).map_err(|error| DiscoveryError::io(&path, error))?;
    match roxmltree::Document::parse(&xml) {
        Ok(document)
            if document
                .root_element()
                .attributes()
                .any(|attribute| attribute.name() == "Sdk" && attribute.namespace().is_none()) =>
        {
            Ok(("sdk-dotnet", true))
        }
        Ok(_) => Ok(("legacy-dotnet", false)),
        Err(_) => Ok(("invalid-project", false)),
    }
}

pub(super) fn prerequisites(
    root: &Path,
    distribution: &Path,
    modules: &[ProjectModule],
    control: &DiscoveryControl,
) -> Vec<Diagnostic> {
    let applicable: Vec<_> = DEFINITIONS
        .iter()
        .filter(|definition| {
            modules
                .iter()
                .any(|module| module.language == definition.language)
        })
        .collect();
    let mut diagnostics: Vec<_> = applicable.iter().filter_map(|definition| definition.build_tool).filter(|tool| on_path(tool).is_none())
        .map(|tool| diagnostic("missing_build_tool", format!("Install {tool} to enable explicit project execution. Analysis-only remains available."), None, None)).collect();
    for definition in applicable {
        match definition.language {
            Language::CSharp => {}
            Language::Java => diagnostics.extend(java_prerequisites(root, modules, control)),
            Language::TypeScript => {
                if let Err(message) = typescript_prerequisites(distribution) {
                    diagnostics.push(diagnostic(
                        "typescript.worker_missing",
                        message.to_owned(),
                        None,
                        Some(Language::TypeScript),
                    ));
                }
            }
        }
    }
    diagnostics
}

fn diagnostic(
    code: &'static str,
    message: String,
    file: Option<String>,
    language: Option<Language>,
) -> Diagnostic {
    Diagnostic {
        code,
        message,
        file,
        language,
        extension: None,
        scope: DiagnosticScope::Project,
    }
}

fn on_path(tool: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|path| path.join(tool))
        .find(|path| path.is_file())
}

fn java_prerequisites(
    root: &Path,
    modules: &[ProjectModule],
    control: &DiscoveryControl,
) -> Vec<Diagnostic> {
    let java = modules
        .iter()
        .filter(|module| module.language == Language::Java && module.supported)
        .collect::<Vec<_>>();
    match maven_roots(root, &java, control) {
        Ok(roots) => roots
            .into_iter()
            .filter_map(|module| check_maven(root, module))
            .collect(),
        Err(error) => vec![diagnostic(
            "java.maven_manifest",
            format!("Cannot inspect Maven build roots: {error}"),
            None,
            Some(Language::Java),
        )],
    }
}

fn maven_roots<'a>(
    root: &Path,
    java: &[&'a ProjectModule],
    control: &DiscoveryControl,
) -> Result<Vec<&'a ProjectModule>, String> {
    let mut children = HashSet::new();
    for module in java {
        control.check().map_err(|error| error.to_string())?;
        let declared = maven_children(root, module)?;
        if declared.contains(&module.path) {
            return Err(format!(
                "Maven module cannot aggregate itself: {}",
                module.path
            ));
        }
        children.extend(declared);
    }
    let roots: Vec<_> = java
        .iter()
        .copied()
        .filter(|module| !children.contains(&module.path))
        .collect();
    if !java.is_empty() && roots.is_empty() {
        return Err(
            "Maven reactor has no build root; check for cyclic module declarations.".to_owned(),
        );
    }
    Ok(roots)
}

fn maven_children(root: &Path, module: &ProjectModule) -> Result<Vec<String>, String> {
    let path = root.join(&module.path);
    let xml = text::read(&path).map_err(|error| error.to_string())?;
    let document = roxmltree::Document::parse(&xml)
        .map_err(|error| format!("Invalid Maven POM {}: {error}", module.path))?;
    let declarations = document
        .root_element()
        .children()
        .filter(|element| element.has_tag_name("modules"))
        .flat_map(|group| {
            group
                .children()
                .filter(|element| element.has_tag_name("module"))
        });
    let parent = path.parent().expect("Maven manifest parent");
    Ok(declarations
        .filter_map(|entry| {
            let declared: String = entry
                .descendants()
                .filter(|node| node.is_text())
                .filter_map(|node| node.text())
                .collect();
            let mut child = full_path(parent, Path::new(declared.trim()));
            if !child
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("xml"))
            {
                child.push("pom.xml");
            }
            relative(root, &child).ok()
        })
        .collect())
}

fn check_maven(root: &Path, module: &ProjectModule) -> Option<Diagnostic> {
    let path = root.join(&module.path);
    let wrapper_name = if cfg!(windows) { "mvnw.cmd" } else { "mvnw" };
    let wrapper = path
        .parent()?
        .ancestors()
        .take_while(|directory| directory.starts_with(root))
        .map(|directory| directory.join(wrapper_name))
        .find(|candidate| fs::symlink_metadata(candidate).is_ok());
    let language = Some(Language::Java);
    if let Some(wrapper) = wrapper {
        if is_executable_wrapper(&wrapper) {
            return None;
        }
        let relative = wrapper.strip_prefix(root).unwrap_or(&wrapper);
        return Some(diagnostic(
            "maven_wrapper_unexecutable",
            format!(
                "Maven Wrapper must be a regular executable file: {}",
                relative.display()
            ),
            Some(module.path.clone()),
            language,
        ));
    }
    on_path("mvn").is_none().then(|| {
        diagnostic(
            "missing_build_tool",
            "Install Maven or add a Maven Wrapper to enable explicit project execution.".to_owned(),
            Some(module.path.clone()),
            language,
        )
    })
}

fn is_executable_wrapper(path: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    true
}

fn typescript_prerequisites(distribution: &Path) -> Result<(), &'static str> {
    let packaged = distribution.join("typescript-worker");
    let (worker, node) = if packaged.is_dir() {
        (packaged, Some(distribution.join("node-runtime/bin/node")))
    } else {
        let worker = distribution.ancestors().map(|directory| directory.join("typescript-worker"))
            .find(|candidate| candidate.join("worker.mjs").is_file())
            .ok_or("Install the packaged TypeScript worker or restore its locked development dependencies.")?;
        let executable = if cfg!(windows) { "node.exe" } else { "node" };
        let node = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .filter(|path| path.is_absolute())
            .map(|path| path.join(executable))
            .find(|path| path.is_file());
        (worker, node)
    };
    if !node.is_some_and(|node| node.is_file()) {
        return Err("Install the packaged Node runtime or use Node 24 on PATH for development.");
    }
    if !worker.join("worker.mjs").is_file()
        || !worker
            .join("node_modules/typescript/lib/typescript.js")
            .is_file()
    {
        return Err(
            "Restore the TypeScript worker with npm ci --ignore-scripts in typescript-worker, or reinstall the package.",
        );
    }
    Ok(())
}
