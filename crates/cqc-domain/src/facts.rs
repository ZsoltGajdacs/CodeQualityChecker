use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Location {
    pub file: String,
    pub start_line: i32,
    pub end_line: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EvidenceState {
    pub syntax: bool,
    pub identity: bool,
    pub calls: bool,
    pub dependencies: bool,
    pub verified_context: bool,
    pub blockers: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnalysisContext {
    pub id: String,
    pub module_path: String,
    pub source_set: String,
    pub reachable_contexts: Vec<String>,
    pub verified: bool,
    pub blockers: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyntaxGap {
    pub file: String,
    pub language: String,
    pub context_id: Option<String>,
    pub code: String,
    pub diagnostic_code: Option<String>,
    pub message: Option<String>,
    pub unknown_entities: bool,
    pub location: Option<Location>,
    pub construct: Option<String>,
    pub type_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: String,
    pub message: String,
    pub file: Option<String>,
    pub language: Option<String>,
    pub is_analyzer_failure: bool,
    pub location: Option<Location>,
    pub construct: Option<String>,
    pub scope: Option<String>,
    pub extension: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypeFact {
    pub id: String,
    pub language: String,
    pub location: Location,
    pub is_abstract: bool,
    pub is_test: bool,
    pub complete: bool,
    pub context_id: Option<String>,
    pub qualified_name: Option<String>,
    pub namespace_name: Option<String>,
    pub evidence: Option<EvidenceState>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MethodFact {
    pub id: String,
    pub type_id: String,
    pub language: String,
    pub location: Location,
    pub complexity: i32,
    pub executable_lines: i32,
    pub is_test: bool,
    pub is_fixture: bool,
    pub is_parameterized: bool,
    pub assertions: i32,
    pub calls: Vec<String>,
    pub fingerprints: Vec<String>,
    pub node_count: i32,
    pub complete: bool,
    pub coverage_signature: Option<String>,
    pub context_id: Option<String>,
    pub qualified_name: Option<String>,
    pub evidence: Option<EvidenceState>,
    pub duplication_lines: Option<i32>,
    pub source_identity: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecutableFact {
    pub id: String,
    pub type_id: String,
    pub language: String,
    pub location: Location,
    pub kind: Option<String>,
    pub complexity: i32,
    pub fingerprints: Vec<String>,
    pub node_count: i32,
    pub duplication_lines: Option<i32>,
    pub source_identity: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DependencyFact {
    pub from: String,
    pub to: String,
    pub location: Location,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClassDeclarationFact {
    pub id: String,
    pub language: String,
    pub location: Location,
    pub constructor_parameters: i32,
    pub complete: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SonarViolation {
    pub rule: String,
    pub message: String,
    pub severity: String,
    pub location: Location,
    pub start_column: Option<i32>,
    pub end_column: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SonarScan {
    pub violations: Vec<SonarViolation>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnalysisFacts {
    pub types: Vec<TypeFact>,
    pub methods: Vec<MethodFact>,
    pub dependencies: Vec<DependencyFact>,
    pub diagnostics: Vec<Diagnostic>,
    pub semantic_complete: bool,
    pub schema_version: String,
    pub contexts: Vec<AnalysisContext>,
    pub syntax_gaps: Vec<SyntaxGap>,
    pub executables: Vec<ExecutableFact>,
    pub class_declarations: Vec<ClassDeclarationFact>,
    pub sonar: Option<SonarScan>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MethodCoverage {
    pub method_id: String,
    pub covered_branches: i32,
    pub total_branches: i32,
    pub covered_lines: i32,
    pub total_lines: i32,
}
