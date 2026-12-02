use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use cqc_adapters::{FileDiscovery, WorkerOptions, WorkerRequest, WorkerSet};
use cqc_app::{Discovery, DiscoveryControl, DiscoveryRequest, Language, Scope};

#[path = "workers/reactor.rs"]
mod reactor;

fn package() -> PathBuf {
    let path = env::var_os("CQC_TEST_PACKAGE").expect("set CQC_TEST_PACKAGE to a worker package");
    PathBuf::from(path).canonicalize().unwrap()
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

#[test]
#[ignore = "requires the staged package containing Roslyn, Java and Node workers"]
fn bundled_workers_return_facts_on_all_supported_languages() {
    let package = package();
    let discovery = FileDiscovery::new(package.clone());
    let workers = WorkerSet::new(package);
    let control = DiscoveryControl::default();
    let options = WorkerOptions {
        source_only: true,
        ..Default::default()
    };

    for (language, case) in [
        (Language::CSharp, "mixed/csharp"),
        (Language::Java, "mixed/java"),
        (Language::TypeScript, "typescript"),
    ] {
        let project = discovery
            .discover(&DiscoveryRequest {
                root: fixture().join(case),
                scope: Scope::Repository,
                config_path: None,
            })
            .unwrap();
        let facts = workers
            .analyze(
                WorkerRequest {
                    language,
                    snapshot: &project,
                    options,
                },
                &control,
            )
            .unwrap();
        assert!(
            facts["types"]
                .as_array()
                .is_some_and(|types| !types.is_empty()),
            "{language:?}: {}",
            facts["diagnostics"]
        );
        assert!(
            ["methods", "executables"].into_iter().any(|key| {
                facts[key]
                    .as_array()
                    .is_some_and(|executables| !executables.is_empty())
            }),
            "{language:?}: {}",
            facts["diagnostics"]
        );
    }
}

#[test]
#[ignore = "requires the staged package, Maven, Java and cached fixture dependencies"]
fn evaluated_maven_context_and_coverage_round_trip_through_java() {
    let coverage = run_java_fixture("mixed/java");
    assert!(!coverage.is_empty());
}

#[test]
#[ignore = "requires the staged Roslyn worker, target .NET toolchain and fixture dependencies"]
fn explicit_csharp_execution_returns_worker_coverage() {
    let package = package();
    let discovery = FileDiscovery::new(package.clone());
    let workers = WorkerSet::new(package);
    let control = DiscoveryControl::with_timeout(std::time::Duration::from_secs(120));
    let run = tempfile::tempdir().unwrap();
    let checkout = tempfile::tempdir().unwrap();
    copy(&fixture().join("mixed/csharp"), checkout.path());
    let project = discover_fixture(&discovery, checkout.path());

    let built = workers
        .execute_csharp(&project, run.path(), &control)
        .unwrap();
    let options = WorkerOptions {
        reference_dir: Some(run.path()),
        run_sonar: true,
        source_only: false,
    };
    let facts = workers
        .analyze(
            WorkerRequest {
                language: Language::CSharp,
                snapshot: &project,
                options,
            },
            &control,
        )
        .unwrap();
    let coverage = workers
        .read_csharp_coverage(&built, facts["methods"].as_array().unwrap(), &control)
        .unwrap();

    assert!(
        coverage
            .as_array()
            .is_some_and(|methods| !methods.is_empty())
    );
    assert!(facts["sonar"]["violations"].is_array());
}

#[test]
#[ignore = "requires the staged package, Maven, Java and cached fixture dependencies"]
fn downstream_coverage_is_attributed_to_the_production_module() {
    let coverage = run_java_fixture("maven-generated");
    assert_eq!(
        branches(
            &coverage,
            "api/pom.xml#main::sample.api.Decision.value(boolean)"
        ),
        (2, 2)
    );
    assert_eq!(
        branches(
            &coverage,
            "upstream/pom.xml#main::sample.upstream.DownstreamOnly.measure(boolean)"
        ),
        (1, 2)
    );
    assert!(!coverage.iter().any(|entry| {
        entry["methodId"]
            .as_str()
            .unwrap_or_default()
            .contains("sample.upstream.Unmeasured")
    }));
}

fn branches(coverage: &[serde_json::Value], method_id: &str) -> (i64, i64) {
    let entry = coverage
        .iter()
        .find(|entry| entry["methodId"] == method_id)
        .unwrap_or_else(|| panic!("missing {method_id}"));
    (
        entry["coveredBranches"].as_i64().unwrap(),
        entry["totalBranches"].as_i64().unwrap(),
    )
}

fn run_java_fixture(case: &str) -> Vec<serde_json::Value> {
    let package = package();
    let discovery = FileDiscovery::new(package.clone());
    let workers = WorkerSet::new(package);
    let control = DiscoveryControl::with_timeout(std::time::Duration::from_secs(120));
    let run = tempfile::tempdir().unwrap();
    let checkout = tempfile::tempdir().unwrap();
    copy(&fixture().join(case), checkout.path());
    let project = discover_fixture(&discovery, checkout.path());

    let built = workers
        .execute_java(&project, run.path(), &control)
        .unwrap();
    assert_eq!(built["referenceManifestName"], "java-contexts.json");
    assert!(run.path().join("java-contexts.json").is_file());
    assert!(
        built["reports"]
            .as_array()
            .is_some_and(|reports| !reports.is_empty()),
        "{}",
        built["diagnostics"]
    );

    let options = WorkerOptions {
        reference_dir: Some(run.path()),
        ..Default::default()
    };
    let facts = workers
        .analyze(
            WorkerRequest {
                language: Language::Java,
                snapshot: &project,
                options,
            },
            &control,
        )
        .unwrap();
    let contexts = facts["contexts"].as_array().unwrap();
    assert!(
        !contexts.is_empty() && contexts.iter().all(|context| context["verified"] == true),
        "{}",
        facts["diagnostics"]
    );
    let (coverage, _) = workers
        .read_java_coverage(&built, facts["methods"].as_array().unwrap(), &control)
        .unwrap();
    coverage.as_array().unwrap().clone()
}

fn discover_fixture(discovery: &FileDiscovery, path: &Path) -> cqc_app::ProjectSnapshot {
    discovery
        .discover(&DiscoveryRequest {
            root: path.to_owned(),
            scope: Scope::Repository,
            config_path: None,
        })
        .unwrap()
}

fn copy(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).unwrap();
    for file in fs::read_dir(source).unwrap().map(Result::unwrap) {
        let name = file.file_name();
        if ["target", ".cqc", "bin", "obj"]
            .iter()
            .any(|excluded| name == *excluded)
        {
            continue;
        }
        let destination = destination.join(name);
        if file.file_type().unwrap().is_dir() {
            copy(&file.path(), &destination);
        } else {
            fs::copy(file.path(), destination).unwrap();
        }
    }
}
