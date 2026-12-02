use std::fs;
use std::path::Path;

use cqc_adapters::{FileDiscovery, WorkerSet, WorkspaceReview};
use cqc_app::review::{AnalyzeOptions, AnalyzerRequest, ReviewIo};
use cqc_app::{DiscoveryControl, Language, ProjectSnapshot};
use cqc_domain::{AnalysisFacts, FamilyResult, MethodFact, ScoringInput, score};
use serde_json::Value;

const REACTIVE_TESTS: [&str; 2] = ["verifiesValueAndCompletion", "verifiesErrorWithPredicate"];

#[test]
#[ignore = "requires the staged package, Maven, Java and Reactor fixture dependencies"]
fn maven_resolves_reactor_assertions_and_reports_missing_transitive_classpath() {
    let package = super::package();
    let checkout = tempfile::tempdir().unwrap();
    let run = tempfile::tempdir().unwrap();
    let control = DiscoveryControl::with_timeout(std::time::Duration::from_secs(120));
    super::copy(
        &super::fixture().join("maven-step-verifier"),
        checkout.path(),
    );
    let project = super::discover_fixture(&FileDiscovery::new(package.clone()), checkout.path());
    WorkerSet::new(package.clone())
        .execute_java(&project, run.path(), &control)
        .unwrap();

    let review = WorkspaceReview::new(package);
    let request = || AnalyzerRequest {
        language: Language::Java,
        snapshot: &project,
        options: AnalyzeOptions {
            source_only: false,
            run_sonar: false,
            references: Some(run.path()),
        },
        control: &control,
    };
    let complete = review.analyze(request()).unwrap();
    verify_complete_classpath(&review, &project, &complete);

    remove_transitive_dependency(&run.path().join("java-contexts.json"));
    let incomplete = review.analyze(request()).unwrap();
    verify_incomplete_classpath(&review, &project, &incomplete);
}

fn verify_complete_classpath(
    review: &WorkspaceReview,
    project: &ProjectSnapshot,
    facts: &AnalysisFacts,
) {
    assert!(facts.semantic_complete, "{:?}", facts.diagnostics);
    let report = test_quality(review, project, facts);
    for (name, terminal, call_count) in [
        (REACTIVE_TESTS[0], ".verifyComplete(", 9),
        (REACTIVE_TESTS[1], ".verifyErrorMatches(", 4),
    ] {
        let method = test_method(facts, name);
        assert!(method.complete);
        assert_eq!(method.calls.len(), call_count, "{name}");
        assert!(
            method.calls.iter().any(|id| id.contains(terminal)),
            "{name}"
        );
        assert_eq!(method.assertions, 1, "{name}");
        assert!(!has_no_assertion(&report, method), "{name}");
    }

    for name in [
        "configuresExpectationOnly",
        "startsVerificationWithoutChecking",
        "invokesUnrelatedMethod",
    ] {
        let method = test_method(facts, name);
        assert!(method.complete);
        assert_eq!(method.assertions, 0, "{name}");
        assert!(has_no_assertion(&report, method), "{name}");
    }
}

fn verify_incomplete_classpath(
    review: &WorkspaceReview,
    project: &ProjectSnapshot,
    facts: &AnalysisFacts,
) {
    let report = test_quality(review, project, facts);
    assert_eq!(report.status, "incomplete");
    let mut resolved = 0;
    for name in REACTIVE_TESTS {
        let method = test_method(facts, name);
        let evidence = method.evidence.as_ref().unwrap();
        assert!(evidence.verified_context);
        assert!(!evidence.calls);
        assert_eq!(method.assertions, 0, "{name}");
        assert!(!has_no_assertion(&report, method), "{name}");
        assert!(
            facts.diagnostics.iter().any(|diagnostic| {
                diagnostic.code == "java.unresolved_call"
                    && diagnostic.location.as_ref().is_some_and(|location| {
                        location.file == method.location.file
                            && location.start_line >= method.location.start_line
                            && location.end_line <= method.location.end_line
                    })
            }),
            "{name}"
        );
        resolved += method.calls.len();
    }
    eprintln!(
        "Reactor verification resolved 13/13 versus {resolved}/13 with reactive-streams missing"
    );
}

fn remove_transitive_dependency(manifest_path: &Path) {
    let mut manifest: Value = serde_json::from_slice(&fs::read(manifest_path).unwrap()).unwrap();
    let contexts = manifest["contexts"].as_array_mut().unwrap();
    assert!(
        !classpath(contexts, "sample/pom.xml#main")
            .iter()
            .any(|entry| artifact(entry, "reactor-test")
                || artifact(entry, "reactor-core")
                || artifact(entry, "reactive-streams"))
    );
    let test_classpath = classpath(contexts, "sample/pom.xml#test");
    for name in ["reactor-test", "reactor-core", "reactive-streams"] {
        assert!(
            test_classpath.iter().any(|entry| artifact(entry, name)),
            "{name}"
        );
    }
    test_classpath.retain(|entry| !artifact(entry, "reactive-streams"));
    fs::write(manifest_path, manifest.to_string()).unwrap();
}

fn classpath<'a>(contexts: &'a mut [Value], id: &str) -> &'a mut Vec<Value> {
    contexts
        .iter_mut()
        .find(|context| context["id"] == id)
        .unwrap()["classpath"]
        .as_array_mut()
        .unwrap()
}

fn artifact(entry: &Value, name: &str) -> bool {
    Path::new(entry["path"].as_str().unwrap())
        .file_name()
        .and_then(|file| file.to_str())
        .is_some_and(|file| file.starts_with(&format!("{name}-")))
}

fn test_method<'a>(facts: &'a AnalysisFacts, name: &str) -> &'a MethodFact {
    let qualified_name = format!("example.ReactiveTest.{name}()");
    facts
        .methods
        .iter()
        .find(|method| method.qualified_name.as_deref() == Some(&qualified_name) && method.is_test)
        .unwrap_or_else(|| panic!("missing test method {name}"))
}

fn test_quality(
    review: &WorkspaceReview,
    project: &ProjectSnapshot,
    facts: &AnalysisFacts,
) -> FamilyResult {
    score(
        &ScoringInput {
            facts,
            selected_files: &project.selected_files,
            source_languages: &Default::default(),
            changed: None,
            config: &project.quality_config,
            families: &["tests"],
            source_only: false,
            coverage: &[],
            hotspot_edits: None,
            hotspot_diagnostic: None,
        },
        &|text| review.hash(text),
    )
    .remove(0)
}

fn has_no_assertion(report: &FamilyResult, method: &MethodFact) -> bool {
    report.findings.iter().any(|finding| {
        finding.rule == "tests.noAssertion" && finding.locations.contains(&method.location)
    })
}
