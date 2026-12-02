use std::process::Output;

use cqc_app::Language;
use serde_json::{Value, json};

const INSTALL_MATCHING: &str = " Install matching server and worker artifacts.";

pub(super) fn empty() -> Value {
    json!({
        "types": [], "methods": [], "dependencies": [], "diagnostics": [], "semanticComplete": true,
        "schemaVersion": "2", "contexts": [], "syntaxGaps": [], "executables": [], "classDeclarations": []
    })
}

pub(super) fn failure_code(language: Language, missing: bool) -> &'static str {
    match (language, missing) {
        (Language::CSharp, _) => "analyzer_failed",
        (Language::Java, true) => "java.worker_missing",
        (Language::Java, false) => "java.worker_failed",
        (Language::TypeScript, true) => "typescript.worker_missing",
        (Language::TypeScript, false) => "typescript.worker_failed",
    }
}

pub(super) fn unavailable(language: Language, code: &str, message: impl Into<String>) -> Value {
    let mut facts = empty();
    facts["semanticComplete"] = json!(false);
    facts["diagnostics"] = json!([{
        "code": code, "message": message.into(), "language": language.as_str(),
        "workerIsAnalyzerFailure": language != Language::CSharp
    }]);
    facts
}

pub(super) fn decode(language: Language, output: Output, source_only: bool, files: usize) -> Value {
    match language {
        Language::CSharp => csharp_response(output)
            .unwrap_or_else(|message| unavailable(language, "analyzer_failed", message)),
        Language::Java => decode_java(output, source_only),
        Language::TypeScript => decode_typescript(output, source_only, files),
    }
}

pub(super) fn csharp_response(output: Output) -> Result<Value, String> {
    let code = status_code(&output);
    if output.stdout.is_empty() {
        return Err(format!(
            "C# worker returned no response (exit {code}): {}",
            stderr(&output)
        ));
    }
    let mut response: Value =
        serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())?;
    if response["schemaVersion"] != "1" {
        return Err("C# worker response schemaVersion must be 1.".to_owned());
    }
    if let Some(message) = response["error"].as_str() {
        return Err(message.to_owned());
    }
    if !output.status.success() || response["result"].is_null() {
        return Err(format!(
            "C# worker returned an invalid response (exit {code})."
        ));
    }
    Ok(response["result"].take())
}

fn decode_java(output: Output, source_only: bool) -> Value {
    let language = Language::Java;
    if !output.status.success() {
        return unavailable(
            language,
            failure_code(language, false),
            format!("Java analyzer failed: {}", stderr(&output)),
        );
    }
    let mut facts: Value = match serde_json::from_slice(&output.stdout) {
        Ok(facts) => facts,
        Err(error) => {
            return unavailable(language, failure_code(language, false), error.to_string());
        }
    };
    let expected_version = if source_only { "3" } else { "2" };
    if facts["schemaVersion"] != expected_version {
        return java_protocol(format!(
            "Java worker schemaVersion must be {expected_version}."
        ));
    }
    if let Some(message) = invalid_java_facts(&facts) {
        return java_protocol(message);
    }
    for gap in items_mut(&mut facts, "syntaxGaps") {
        if gap["code"] == "syntax.parse" {
            gap["workerDiagnosticCode"] = json!("java.parse");
        }
    }
    facts
}

fn invalid_java_facts(facts: &Value) -> Option<&'static str> {
    if !facts["executables"].is_array() {
        return Some("Java analyzer did not return structural executable facts.");
    }
    let evidence_missing = ["types", "methods"].into_iter().any(|key| {
        facts[key]
            .as_array()
            .is_none_or(|entries| entries.iter().any(|entry| entry["evidence"].is_null()))
    });
    if evidence_missing {
        return Some("Java facts require explicit evidence.");
    }
    let count_missing = ["methods", "executables"]
        .into_iter()
        .flat_map(|key| items(facts, key))
        .any(|entry| {
            entry["duplicationLines"]
                .as_i64()
                .is_none_or(|count| count < 0)
        });
    count_missing.then_some("Java facts require duplication line counts.")
}

fn java_protocol(message: impl std::fmt::Display) -> Value {
    unavailable(
        Language::Java,
        "java.worker_protocol",
        format!("{message}{INSTALL_MATCHING}"),
    )
}

fn decode_typescript(output: Output, source_only: bool, files: usize) -> Value {
    let language = Language::TypeScript;
    if !output.status.success() {
        return unavailable(
            language,
            failure_code(language, false),
            format!(
                "TypeScript worker exited with code {}. {}",
                status_code(&output),
                stderr(&output)
            ),
        );
    }
    let facts = match serde_json::from_slice(&output.stdout) {
        Ok(facts) if valid_typescript_facts(&facts, files) => facts,
        _ => return typescript_protocol_failure(),
    };
    typescript_facts(facts, source_only)
}

pub(super) fn typescript_protocol_failure() -> Value {
    unavailable(
        Language::TypeScript,
        "typescript.worker_protocol",
        format!("Invalid TypeScript worker facts.{INSTALL_MATCHING}"),
    )
}

pub(super) fn typescript_facts(mut facts: Value, source_only: bool) -> Value {
    annotate_typescript_gaps(&mut facts);
    if !source_only {
        facts["diagnostics"].as_array_mut().expect("validated diagnostic array").push(json!({
            "code": "typescript.test_coverage_unavailable",
            "message": "The TypeScript integration supports static complexity, duplication and dependencies. Test execution, test-quality scoring and coverage collection are unavailable.",
            "language": "typescript"
        }));
    }
    facts
}

fn annotate_typescript_gaps(facts: &mut Value) {
    for gap in items_mut(facts, "syntaxGaps").filter(|gap| gap["code"] == "typescript.parse") {
        gap["workerMessage"] = gap["construct"].clone();
    }
}

pub(super) fn valid_typescript_facts(facts: &Value, files: usize) -> bool {
    facts["schemaVersion"] == "2"
        && items(facts, "types").len() == files
        && [
            "types",
            "methods",
            "executables",
            "dependencies",
            "contexts",
            "syntaxGaps",
            "diagnostics",
        ]
        .into_iter()
        .all(|key| facts[key].is_array())
}

fn items<'a>(facts: &'a Value, key: &str) -> &'a [Value] {
    facts[key].as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn items_mut<'a>(facts: &'a mut Value, key: &str) -> impl Iterator<Item = &'a mut Value> {
    facts[key].as_array_mut().into_iter().flatten()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).trim().to_owned()
}

fn status_code(output: &Output) -> i32 {
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;
    #[cfg(unix)]
    let signal = output.status.signal().map(|signal| 128 + signal);
    #[cfg(not(unix))]
    let signal = None;
    output.status.code().or(signal).unwrap_or(-1)
}
