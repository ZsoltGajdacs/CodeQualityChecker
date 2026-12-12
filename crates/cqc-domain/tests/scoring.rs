use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use cqc_domain::{
    AnalysisContext, AnalysisFacts, ChangeScope, ChangedFile, ClassDeclarationFact, DependencyFact,
    EvidenceState, FamilyResult, HotspotEdits, LineHunk, Location, MethodCoverage, MethodFact,
    QualityConfig, ScoringCancelled, ScoringInput, SyntaxGap, TypeFact, score, score_with_control,
};

#[derive(Default)]
struct Fixture {
    facts: AnalysisFacts,
    files: Vec<String>,
    languages: BTreeMap<String, String>,
    config: QualityConfig,
    changed: Option<ChangeScope>,
    edits: HotspotEdits,
    coverage: Vec<MethodCoverage>,
}

impl Fixture {
    fn new(files: &[&str]) -> Self {
        Self {
            files: files.iter().copied().map(String::from).collect(),
            languages: files
                .iter()
                .map(|&file| (file.into(), "csharp".into()))
                .collect(),
            ..Self::default()
        }
    }

    fn input<'a>(&'a self, families: &'a [&str], source_only: bool) -> ScoringInput<'a> {
        ScoringInput {
            facts: &self.facts,
            selected_files: &self.files,
            source_languages: &self.languages,
            changed: self.changed.as_ref(),
            config: &self.config,
            families,
            source_only,
            coverage: &self.coverage,
            hotspot_edits: Some(&self.edits),
            hotspot_diagnostic: None,
        }
    }

    fn evaluate(&self, families: &[&str], source_only: bool) -> Vec<FamilyResult> {
        score(&self.input(families, source_only), &str::to_owned)
    }
}

fn location(file: &str, start_line: i32, end_line: i32) -> Location {
    Location {
        file: file.into(),
        start_line,
        end_line,
    }
}

fn evidence() -> EvidenceState {
    EvidenceState {
        syntax: true,
        identity: true,
        calls: true,
        dependencies: true,
        verified_context: true,
        blockers: Vec::new(),
    }
}

fn class(id: &str, file: &str) -> TypeFact {
    TypeFact {
        id: id.into(),
        language: "csharp".into(),
        location: location(file, 1, 200),
        complete: true,
        evidence: Some(evidence()),
        ..TypeFact::default()
    }
}

fn method(id: &str, type_id: &str, file: &str, start: i32) -> MethodFact {
    MethodFact {
        id: id.into(),
        type_id: type_id.into(),
        language: "csharp".into(),
        location: location(file, start, start + 9),
        complete: true,
        evidence: Some(evidence()),
        complexity: 10,
        executable_lines: 8,
        duplication_lines: Some(5),
        node_count: 21,
        fingerprints: ["same", "nodes"].into_iter().map(String::from).collect(),
        ..MethodFact::default()
    }
}

#[test]
fn shared_source_findings_retain_projects_without_duplicate_file_deductions() {
    let mut fixture = Fixture::new(&["Shared.cs"]);
    fixture.facts.types = vec![
        class("App:Shared", "Shared.cs"),
        class("Tests:Shared", "Shared.cs"),
        class("Other:Copy", "Copy.cs"),
    ];
    let mut shared = method("App:Shared.Run", "App:Shared", "Shared.cs", 10);
    shared.source_identity = Some("Shared.cs:30:method".into());
    let mut alias = method("Tests:Shared.Run", "Tests:Shared", "Shared.cs", 10);
    alias.source_identity = shared.source_identity.clone();
    alias.complexity = shared.complexity + 1;
    fixture.facts.methods = vec![shared, alias];
    fixture.changed = Some([("Shared.cs".into(), whole_file())].into());

    let result = fixture.evaluate(&["code", "duplication"], true);
    assert_eq!(result[0].findings.len(), 1);
    let finding = &result[0].findings[0];
    assert_eq!(finding.entity_ids, ["App:Shared", "Tests:Shared"]);
    assert!(finding.message.contains("complexity 11 "));
    assert!(result[1].findings.is_empty());

    fixture
        .facts
        .methods
        .push(method("Other:Copy.Run", "Other:Copy", "Copy.cs", 10));
    let result = fixture.evaluate(&["code", "duplication"], true);
    assert_eq!(result[1].findings.len(), 1);
    let group = &result[1].findings[0];
    assert!(group.message.contains("with 2 methods"));
    let projects = ["App:Shared".to_owned(), "Tests:Shared".to_owned()];
    assert_eq!(
        (&group.entity_ids[..], &group.locations[..]),
        (
            &projects[..],
            &[location("Copy.cs", 10, 19), location("Shared.cs", 10, 19)][..]
        )
    );
    let file_complexity = result[0]
        .entities
        .iter()
        .find(|entity| entity.kind == "file")
        .unwrap();
    assert_eq!(
        file_complexity.static_complexity.as_ref().unwrap().score,
        Some(9.0)
    );
    let file_duplication = result[1]
        .entities
        .iter()
        .find(|entity| entity.kind == "file")
        .unwrap();
    assert_eq!(file_duplication.score, Some(9.0));
}

#[test]
fn different_variants_do_not_match_themselves_and_same_line_sites_stay_distinct() {
    let mut fixture = Fixture::new(&["Shared.cs"]);
    fixture.config.duplicate_similarity = 0.5;
    fixture.facts.types = vec![class("App", "Shared.cs"), class("Tests", "Shared.cs")];
    let mut first = method("App.Run", "App", "Shared.cs", 10);
    first.source_identity = Some("Shared.cs:30:method".into());
    let mut variant = method("Tests.Run", "Tests", "Shared.cs", 10);
    variant.source_identity = first.source_identity.clone();
    variant.fingerprints.push("conditional".into());
    fixture.facts.methods = vec![first, variant];

    let result = fixture.evaluate(&["duplication"], true);
    assert!(result[0].findings.is_empty());

    let mut independent = method("Tests.Independent", "Tests", "Shared.cs", 10);
    independent.source_identity = Some("Shared.cs:88:method".into());
    fixture.facts.methods.push(independent);
    let result = fixture.evaluate(&["duplication"], true);
    assert_eq!(result[0].findings.len(), 1);
    let group = &result[0].findings[0];
    assert_eq!(
        group.message,
        "Structural duplicate group with 2 methods; minimum qualifying pair similarity 0.667."
    );
    assert_eq!(group.entity_ids, ["App", "Tests"]);
}

fn whole_file() -> ChangedFile {
    ChangedFile {
        whole_file: true,
        hunks: Vec::new(),
    }
}

#[test]
fn touched_review_keeps_duplicate_counterpart_and_excludes_untouched_complexity() {
    let mut fixture = Fixture::new(&["A.cs"]);
    fixture.facts.types = vec![class("csharp:A", "A.cs"), class("csharp:B", "B.cs")];
    fixture.facts.methods = vec![
        method("csharp:A.Same", "csharp:A", "A.cs", 10),
        method("csharp:A.Untouched", "csharp:A", "A.cs", 100),
        method("csharp:B.Same", "csharp:B", "B.cs", 50),
    ];
    fixture.facts.methods[1].fingerprints = vec!["different".into()];
    fixture.changed = Some(
        [(
            "A.cs".into(),
            ChangedFile {
                whole_file: false,
                hunks: vec![LineHunk {
                    start: 17,
                    count: 0,
                }],
            },
        )]
        .into(),
    );

    let result = fixture.evaluate(&["duplication", "code"], true);
    let code = &result[0];
    assert_eq!(code.family, "code");
    assert_eq!(code.scored_file_count, Some(1));
    assert_eq!(code.findings.len(), 1);
    assert_eq!(code.findings[0].id, "code.complexity|csharp:A.Same");
    assert_eq!(code.entities[0].score, None);
    assert_eq!(
        code.entities[0].static_complexity.as_ref().unwrap().score,
        Some(9.0)
    );

    let duplication = &result[1];
    let duplicate = &duplication.findings[0];
    assert_eq!(
        duplicate.id,
        "duplication.group|csharp:A.Same|csharp:B.Same"
    );
    assert_eq!(duplicate.entity_ids, ["csharp:A"]);
    assert_eq!(
        duplicate.locations,
        [location("A.cs", 10, 19), location("B.cs", 50, 59)]
    );
    assert_eq!(
        duplication.entities[1].metrics["class:csharp:A:eligibleMethods"],
        Some(1.0)
    );
    assert_eq!(duplication.entities[1].score, Some(9.0));
}

#[test]
fn unavailable_source_is_counted_even_without_any_declarations() {
    let mut fixture = Fixture::new(&["Broken.cs"]);
    fixture.facts.syntax_gaps.push(SyntaxGap {
        file: "Broken.cs".into(),
        language: "csharp".into(),
        unknown_entities: true,
        ..SyntaxGap::default()
    });
    let result = fixture.evaluate(&["code"], true);
    assert_eq!(result[0].status, "incomplete");
    assert_eq!(result[0].unscored_file_count, Some(1));
    assert!(result[0].entities.is_empty());
}

#[test]
fn hotspot_reports_worst_class_and_counts_commits_once_across_partials() {
    let mut fixture = Fixture::new(&["A.cs", "B.cs"]);
    for (id, file) in [("A", "A.cs"), ("A", "B.cs"), ("B", "B.cs")] {
        fixture.facts.class_declarations.push(ClassDeclarationFact {
            id: id.into(),
            language: "csharp".into(),
            location: location(file, 1, 260),
            constructor_parameters: if id == "A" { 9 } else { 0 },
            complete: true,
        });
    }
    fixture.edits.insert(
        "A.cs".into(),
        (1..=15).map(|id| id.to_string()).collect::<BTreeSet<_>>(),
    );
    fixture.edits.insert(
        "B.cs".into(),
        (10..=20).map(|id| id.to_string()).collect::<BTreeSet<_>>(),
    );
    let result = fixture.evaluate(&["hotspots"], true);
    let class = &result[0].entities[0];
    assert_eq!(class.metrics["editCommits"], Some(20.0));
    assert_eq!(class.metrics["classLines"], Some(520.0));
    assert_eq!(class.score, Some(4.9));
    let file = result[0]
        .entities
        .iter()
        .find(|item| item.entity_id == "file:B.cs")
        .unwrap();
    assert_eq!(file.score, Some(4.9));
    assert_eq!(result[0].findings[0].id, "hotspots.change|A");
}

#[test]
fn coverage_and_test_helpers_use_their_own_evidence_and_scoring_inputs() {
    let mut fixture = Fixture::new(&["Production.cs", "Tests.cs"]);
    fixture.facts.types = vec![
        class("Production", "Production.cs"),
        class("Tests", "Tests.cs"),
    ];
    fixture.facts.types[1].is_test = true;
    fixture.facts.methods = vec![
        method("Production.Run", "Production", "Production.cs", 5),
        method("Tests.Check", "Tests", "Tests.cs", 10),
        method("Tests.Setup", "Tests", "Tests.cs", 20),
        method("Tests.Helper", "Tests", "Tests.cs", 30),
    ];
    fixture.facts.methods[1].is_test = true;
    fixture.facts.methods[1].calls = vec!["Tests.Helper".into()];
    fixture.facts.methods[2].is_fixture = true;
    fixture.facts.methods[2].calls = vec!["Tests.Helper".into()];
    fixture.facts.methods[3].assertions = 1;
    fixture.coverage.push(MethodCoverage {
        method_id: "Production.Run".into(),
        covered_branches: 1,
        total_branches: 2,
        covered_lines: 8,
        total_lines: 8,
    });

    let result = fixture.evaluate(&["tests", "code"], false);
    let code = &result[0];
    assert_eq!(
        code.entities[0].metrics["method:Production.Run:coverage"],
        Some(0.5)
    );
    assert_eq!(
        code.entities[0].metrics["method:Production.Run:crap"],
        Some(22.5)
    );
    assert_eq!(code.entities[0].score, Some(9.0));

    let tests = &result[1];
    assert_eq!(
        tests.entities[0].metrics["method:Tests.Check:executableLinesWithHelpers"],
        Some(24.0)
    );
    assert_eq!(
        tests.entities[0].metrics["method:Tests.Check:assertionsWithHelpers"],
        Some(1.0)
    );
    assert_eq!(tests.findings[0].id, "tests.branching|Tests.Check");
    assert_eq!(tests.entities[0].score, Some(9.0));
}

#[test]
fn dependency_context_diagnostics_do_not_block_unrelated_types_and_touched_uses_owner_range() {
    let mut fixture = Fixture::new(&["A.cs"]);
    fixture.facts.types = vec![class("A", "A.cs"), class("B", "B.cs")];
    fixture.facts.types[0].context_id = Some("verified".into());
    fixture.facts.types[1].context_id = Some("unrelated".into());
    fixture.facts.contexts = vec![
        AnalysisContext {
            id: "verified".into(),
            verified: true,
            ..AnalysisContext::default()
        },
        AnalysisContext {
            id: "unrelated".into(),
            blockers: vec!["specific.blocker".into()],
            ..AnalysisContext::default()
        },
    ];
    fixture.facts.methods = vec![method("A.Run", "A", "A.cs", 10)];
    fixture.facts.dependencies = vec![
        DependencyFact {
            from: "A".into(),
            to: "B".into(),
            location: location("A.cs", 13, 13),
        },
        DependencyFact {
            from: "A".into(),
            to: "B".into(),
            location: location("A.cs", 14, 14),
        },
        DependencyFact {
            from: "B".into(),
            to: "A".into(),
            location: location("B.cs", 20, 20),
        },
    ];
    fixture.changed = Some(
        [(
            "A.cs".into(),
            ChangedFile {
                whole_file: false,
                hunks: vec![LineHunk {
                    start: 18,
                    count: 1,
                }],
            },
        )]
        .into(),
    );
    let result = fixture.evaluate(&["dependencies"], false);
    assert_eq!(result[0].findings.len(), 1);
    assert_eq!(result[0].findings[0].id, "dependencies.cycle|A|A|B");
    assert_eq!(
        result[0].findings[0].locations,
        [location("A.cs", 13, 13), location("A.cs", 14, 14)]
    );
    assert_eq!(result[0].entities[0].score, Some(9.0));
    assert!(result[0].entities[0].metrics.is_empty());
}

#[test]
fn interrupts_scoring_without_publishing_a_partial_family() {
    let mut fixture = Fixture::new(&["A.cs"]);
    fixture.facts.types.push(class("A", "A.cs"));
    fixture.facts.methods = (1..=64)
        .map(|index| method(&format!("A.Method{index}"), "A", "A.cs", index))
        .collect();
    let checked = Cell::new(0);
    let cancel = || {
        checked.set(checked.get() + 1);
        checked.get() == 9
    };
    let result = score_with_control(
        &fixture.input(&["duplication"], true),
        &str::to_owned,
        &cancel,
    );
    assert_eq!(result, Err(ScoringCancelled));
    assert_eq!(checked.get(), 9);
}
