use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

#[path = "architecture/domain.rs"]
mod domain;

struct Layer {
    workspace: &'static [&'static str],
    external: &'static [&'static str],
}

fn layer(name: &str) -> Option<Layer> {
    let (workspace, external): (&[_], &[_]) = match name {
        "cqc-domain" => (&[], &[]),
        "cqc-app" => (&["cqc-domain"], &[]),
        "cqc-adapters" => (
            &["cqc-domain", "cqc-app"],
            &[
                "serde",
                "serde_json",
                "tokio",
                "sha2",
                "regex",
                "roxmltree",
                "blake3",
                "getrandom",
                "time",
                "tempfile",
                "rustix",
                "zip",
            ],
        ),
        "cqc-mcp" => (&["cqc-app"], &["rmcp", "serde", "serde_json", "tokio"]),
        "cqc" => (&["cqc-app", "cqc-adapters", "cqc-mcp"], &["tokio"]),
        "cqc-architecture" => (&[], &["proc-macro2", "serde", "serde_json", "syn"]),
        _ => return None,
    };
    Some(Layer {
        workspace,
        external,
    })
}

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    workspace_members: Vec<String>,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    manifest_path: PathBuf,
    dependencies: Vec<Dependency>,
    targets: Vec<Target>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
    source: Option<String>,
    path: Option<PathBuf>,
    rename: Option<String>,
    kind: Option<String>,
    target: Option<String>,
    optional: bool,
}

#[derive(Deserialize)]
struct Target {
    kind: Vec<String>,
    src_path: PathBuf,
}

fn workspace_violations(metadata: &Metadata) -> Vec<String> {
    let members: BTreeMap<_, _> = metadata
        .packages
        .iter()
        .filter(|package| metadata.workspace_members.contains(&package.id))
        .map(|package| {
            (
                package.manifest_path.parent().expect("manifest directory"),
                package,
            )
        })
        .collect();
    let mut errors = Vec::new();
    for package in members.values() {
        let Some(layer) = layer(&package.name) else {
            errors.push(format!("unclassified workspace crate {}", package.name));
            continue;
        };
        for dependency in &package.dependencies {
            let Some(rule) = dependency_violation(dependency, &layer, &members) else {
                continue;
            };
            let kind = dependency.kind.as_deref().unwrap_or("normal");
            let target = dependency.target.as_deref().unwrap_or("all targets");
            let optional = if dependency.optional {
                ", optional"
            } else {
                ""
            };
            let alias = dependency
                .rename
                .as_deref()
                .map_or_else(String::new, |name| format!(" as {name}"));
            errors.push(format!(
                "{} -> {}{alias} ({kind}, {target}{optional}): {rule}",
                package.name, dependency.name
            ));
        }
    }
    errors
}

fn dependency_violation(
    dependency: &Dependency,
    layer: &Layer,
    members: &BTreeMap<&Path, &Package>,
) -> Option<&'static str> {
    if let Some(path) = dependency.path.as_deref() {
        return match members.get(path) {
            Some(target) if layer.workspace.contains(&target.name.as_str()) => None,
            Some(_) => Some("workspace edge is not allowed"),
            None => Some("path dependency is outside the classified workspace"),
        };
    }

    let from_registry = dependency
        .source
        .as_deref()
        .is_some_and(|source| source.starts_with("registry+") || source.starts_with("sparse+"));
    let allowed = from_registry && layer.external.contains(&dependency.name.as_str());
    (!allowed).then_some("external dependency or source is not allowed")
}

#[test]
fn workspace_has_only_allowed_dependencies_and_domain_sources() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--locked", "--format-version", "1", "--no-deps"])
        .current_dir(root)
        .output()
        .expect("run Cargo metadata");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: Metadata = serde_json::from_slice(&output.stdout).expect("Cargo metadata JSON");
    let mut errors = workspace_violations(&metadata);
    let domain = metadata
        .packages
        .iter()
        .find(|package| package.name == "cqc-domain")
        .expect("the workspace must contain cqc-domain");
    let src = domain.manifest_path.with_file_name("src");
    let lib = src.join("lib.rs");
    for target in &domain.targets {
        match target.kind.as_slice() {
            [kind] if kind == "lib" && target.src_path == lib => {}
            [kind]
                if kind == "test"
                    && target
                        .src_path
                        .starts_with(domain.manifest_path.with_file_name("tests")) => {}
            _ => errors.push(format!(
                "cqc-domain has a forbidden target {:?} at {}",
                target.kind,
                target.src_path.display()
            )),
        }
    }

    domain::scan_sources(&src, &lib, &mut errors).expect("read domain sources");
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

#[test]
fn rejects_aliases_optional_target_edges_unknown_crates_and_external_paths() {
    let check = |name, path, kind, target, optional, rename, source| Dependency {
        name,
        path,
        kind,
        target,
        optional,
        rename,
        source,
    };
    let package = |name: &str, dependencies| Package {
        id: name.into(),
        name: name.into(),
        manifest_path: PathBuf::from(format!("/{name}/Cargo.toml")),
        dependencies,
        targets: Vec::new(),
    };
    let metadata = Metadata {
        packages: vec![
            package(
                "cqc-domain",
                vec![
                    check(
                        "cqc-mcp".into(),
                        Some("/cqc-mcp".into()),
                        Some("build".into()),
                        Some("cfg(target_os = \"macos\")".into()),
                        true,
                        Some("hidden_mcp".into()),
                        None,
                    ),
                    check(
                        "outside".into(),
                        Some("/outside".into()),
                        Some("dev".into()),
                        None,
                        false,
                        None,
                        None,
                    ),
                    check(
                        "std_helper".into(),
                        None,
                        None,
                        None,
                        false,
                        None,
                        Some("registry+test".into()),
                    ),
                ],
            ),
            package("cqc-mcp", vec![]),
            package("unclassified", vec![]),
        ],
        workspace_members: ["cqc-domain", "cqc-mcp", "unclassified"]
            .map(String::from)
            .to_vec(),
    };
    let errors = workspace_violations(&metadata);
    assert_eq!(errors.len(), 4, "{errors:?}");
    assert!(
        errors[0].contains("cqc-mcp as hidden_mcp (build, cfg(target_os = \"macos\"), optional)")
    );
    assert!(errors[1].contains("outside (dev, all targets): path dependency"));
    assert!(errors[2].contains("std_helper (normal, all targets): external dependency"));
    assert_eq!(errors[3], "unclassified workspace crate unclassified");
}
