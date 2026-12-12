use cqc_app::DiscoveryError;
use cqc_domain::{
    AnalysisContext, AnalysisFacts, ClassDeclarationFact, DependencyFact, Diagnostic,
    EvidenceState, ExecutableFact, Location, MethodCoverage, MethodFact, SonarScan, SonarViolation,
    SyntaxGap, TypeFact,
};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) fn facts(value: &Value) -> Result<AnalysisFacts, DiscoveryError> {
    let source = serde_json::from_value::<FactArrays>(value.clone()).map_err(|error| {
        DiscoveryError::InvalidRequest(format!("Invalid analyzer facts: {error}"))
    })?;
    Ok(AnalysisFacts {
        types: source.types.iter().map(type_fact).collect(),
        methods: source.methods.iter().map(method_fact).collect(),
        dependencies: source.dependencies.iter().map(dependency).collect(),
        diagnostics: source.diagnostics.iter().map(diagnostic).collect(),
        semantic_complete: source.semantic_complete,
        schema_version: source.schema_version,
        contexts: source.contexts.iter().map(context).collect(),
        syntax_gaps: source.syntax_gaps.iter().map(gap).collect(),
        executables: source.executables.iter().map(executable).collect(),
        class_declarations: source.class_declarations.iter().map(class).collect(),
        sonar: source.sonar.as_ref().map(sonar),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FactArrays {
    types: Vec<Value>,
    methods: Vec<Value>,
    dependencies: Vec<Value>,
    diagnostics: Vec<Value>,
    semantic_complete: bool,
    schema_version: String,
    #[serde(default)]
    contexts: Vec<Value>,
    #[serde(default)]
    syntax_gaps: Vec<Value>,
    #[serde(default)]
    executables: Vec<Value>,
    #[serde(default)]
    class_declarations: Vec<Value>,
    sonar: Option<Value>,
}

fn location(item: &Value) -> Location {
    Location {
        file: text(item, "file"),
        start_line: number(item, "startLine"),
        end_line: number(item, "endLine"),
    }
}

fn evidence(item: &Value) -> EvidenceState {
    EvidenceState {
        syntax: yes(item, "syntax"),
        identity: yes(item, "identity"),
        calls: yes(item, "calls"),
        dependencies: yes(item, "dependencies"),
        verified_context: yes(item, "verifiedContext"),
        blockers: texts(item, "blockers"),
    }
}

fn context(item: &Value) -> AnalysisContext {
    AnalysisContext {
        id: text(item, "id"),
        module_path: text(item, "modulePath"),
        source_set: text(item, "sourceSet"),
        reachable_contexts: texts(item, "reachableContexts"),
        verified: yes(item, "verified"),
        blockers: texts(item, "blockers"),
    }
}

fn gap(item: &Value) -> SyntaxGap {
    SyntaxGap {
        file: text(item, "file"),
        language: text(item, "language"),
        context_id: optional_text(item, "contextId"),
        code: text(item, "code"),
        diagnostic_code: optional_text(item, "workerDiagnosticCode"),
        message: optional_text(item, "workerMessage"),
        unknown_entities: yes(item, "unknownEntities"),
        location: non_null(item, "location").map(location),
        construct: optional_text(item, "construct"),
        type_id: optional_text(item, "typeId"),
    }
}

pub(super) fn diagnostic(item: &Value) -> Diagnostic {
    Diagnostic {
        code: text(item, "code"),
        message: text(item, "message"),
        file: optional_text(item, "file"),
        language: optional_text(item, "language"),
        is_analyzer_failure: yes(item, "workerIsAnalyzerFailure"),
        location: non_null(item, "location").map(location),
        construct: optional_text(item, "construct"),
        scope: optional_text(item, "scope"),
        extension: optional_text(item, "extension"),
    }
}

fn type_fact(item: &Value) -> TypeFact {
    TypeFact {
        id: text(item, "id"),
        language: text(item, "language"),
        location: location(&item["location"]),
        is_abstract: yes(item, "isAbstract"),
        is_test: yes(item, "isTest"),
        complete: item["complete"].as_bool().unwrap_or(true),
        context_id: optional_text(item, "contextId"),
        qualified_name: optional_text(item, "qualifiedName"),
        namespace_name: optional_text(item, "namespaceName"),
        evidence: non_null(item, "evidence").map(evidence),
    }
}

fn method_fact(item: &Value) -> MethodFact {
    MethodFact {
        id: text(item, "id"),
        type_id: text(item, "typeId"),
        language: text(item, "language"),
        location: location(&item["location"]),
        complexity: number(item, "complexity"),
        executable_lines: number(item, "executableLines"),
        is_test: yes(item, "isTest"),
        is_fixture: yes(item, "isFixture"),
        is_parameterized: yes(item, "isParameterized"),
        assertions: number(item, "assertions"),
        calls: texts(item, "calls"),
        fingerprints: texts(item, "fingerprints"),
        node_count: number(item, "nodeCount"),
        complete: item["complete"].as_bool().unwrap_or(true),
        coverage_signature: optional_text(item, "coverageSignature"),
        context_id: optional_text(item, "contextId"),
        qualified_name: optional_text(item, "qualifiedName"),
        evidence: non_null(item, "evidence").map(evidence),
        duplication_lines: optional_number(item, "duplicationLines"),
        source_identity: optional_text(item, "sourceIdentity"),
    }
}

fn executable(item: &Value) -> ExecutableFact {
    ExecutableFact {
        id: text(item, "id"),
        type_id: text(item, "typeId"),
        language: text(item, "language"),
        location: location(&item["location"]),
        kind: optional_text(item, "kind"),
        complexity: number(item, "complexity"),
        fingerprints: texts(item, "fingerprints"),
        node_count: number(item, "nodeCount"),
        duplication_lines: optional_number(item, "duplicationLines"),
        source_identity: optional_text(item, "sourceIdentity"),
    }
}

fn dependency(item: &Value) -> DependencyFact {
    DependencyFact {
        from: text(item, "from"),
        to: text(item, "to"),
        location: location(&item["location"]),
    }
}

fn class(item: &Value) -> ClassDeclarationFact {
    ClassDeclarationFact {
        id: text(item, "id"),
        language: text(item, "language"),
        location: location(&item["location"]),
        constructor_parameters: number(item, "constructorParameters"),
        complete: yes(item, "complete"),
    }
}

fn sonar(item: &Value) -> SonarScan {
    SonarScan {
        violations: values(&item["violations"]).iter().map(violation).collect(),
        diagnostics: values(&item["diagnostics"])
            .iter()
            .map(diagnostic)
            .collect(),
    }
}

fn violation(item: &Value) -> SonarViolation {
    SonarViolation {
        rule: text(item, "rule"),
        message: text(item, "message"),
        severity: text(item, "severity"),
        location: location(&item["location"]),
        start_column: optional_number(item, "startColumn"),
        end_column: optional_number(item, "endColumn"),
    }
}

pub(super) fn coverage(item: &Value) -> MethodCoverage {
    MethodCoverage {
        method_id: text(item, "methodId"),
        covered_branches: number(item, "coveredBranches"),
        total_branches: number(item, "totalBranches"),
        covered_lines: number(item, "coveredLines"),
        total_lines: number(item, "totalLines"),
    }
}

pub(super) fn method_json(item: &MethodFact) -> Value {
    // The coverage adapters need the identity, owning context, and source location.
    json!({
        "id": item.id, "typeId": item.type_id, "language": item.language, "location": location_json(&item.location),
        "complexity": item.complexity, "executableLines": item.executable_lines, "isTest": item.is_test,
        "isFixture": item.is_fixture, "isParameterized": item.is_parameterized, "assertions": item.assertions,
        "calls": item.calls, "fingerprints": item.fingerprints, "nodeCount": item.node_count, "complete": item.complete,
        "coverageSignature": item.coverage_signature, "contextId": item.context_id, "qualifiedName": item.qualified_name,
        "duplicationLines": item.duplication_lines,
    })
}

pub(super) fn violation_json(item: &SonarViolation) -> Value {
    json!({
        "rule": item.rule, "message": item.message, "severity": item.severity, "location": location_json(&item.location),
        "startColumn": item.start_column, "endColumn": item.end_column,
    })
}

fn location_json(item: &Location) -> Value {
    json!({ "file": item.file, "startLine": item.start_line, "endLine": item.end_line })
}

pub(super) fn values(item: &Value) -> &[Value] {
    item.as_array().map_or(&[], Vec::as_slice)
}

fn text(item: &Value, key: &str) -> String {
    optional_text(item, key).unwrap_or_default()
}

fn optional_text(item: &Value, key: &str) -> Option<String> {
    item[key].as_str().map(str::to_owned)
}

fn texts(item: &Value, key: &str) -> Vec<String> {
    values(&item[key])
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn non_null<'a>(item: &'a Value, key: &str) -> Option<&'a Value> {
    item.get(key).filter(|value| !value.is_null())
}

fn yes(item: &Value, key: &str) -> bool {
    item[key].as_bool().unwrap_or(false)
}

fn number(item: &Value, key: &str) -> i32 {
    optional_number(item, key).unwrap_or_default()
}

fn optional_number(item: &Value, key: &str) -> Option<i32> {
    item[key].as_i64()?.try_into().ok()
}
