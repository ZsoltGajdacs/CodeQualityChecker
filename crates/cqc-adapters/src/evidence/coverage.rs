use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};

use cqc_app::{Diagnostic, DiagnosticScope, Language};
pub use cqc_domain::MethodCoverage;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::discovery::text;

use super::EvidenceError;

const SCHEMA: &str = "2";
const SCHEMA_ERROR: &str =
    "Coverage evidence schema must be 2. Refresh evidence with explicit execution.";
const COUNTER_ERROR: &str = "Invalid coverage counters or method identity.";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CoverageEvidence {
    pub source_fingerprint: String,
    pub configuration_fingerprint: String,
    pub successful: bool,
    pub tool_versions: BTreeMap<String, String>,
    pub methods: Vec<MethodCoverage>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(
    remote = "MethodCoverage",
    default,
    deny_unknown_fields,
    rename_all = "camelCase"
)]
struct MethodWire {
    pub method_id: String,
    #[serde(deserialize_with = "counter")]
    pub covered_branches: i32,
    #[serde(deserialize_with = "counter")]
    pub total_branches: i32,
    #[serde(deserialize_with = "counter")]
    pub covered_lines: i32,
    #[serde(deserialize_with = "counter")]
    pub total_lines: i32,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct CoverageWire {
    schema_version: Option<String>,
    source_fingerprint: Option<String>,
    configuration_fingerprint: Option<String>,
    successful: bool,
    tool_versions: Option<BTreeMap<String, String>>,
    methods: Option<Vec<ReadMethod>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PublishedCoverage<'a> {
    schema_version: &'static str,
    source_fingerprint: &'a str,
    configuration_fingerprint: &'a str,
    successful: bool,
    tool_versions: &'a BTreeMap<String, String>,
    methods: Vec<WriteMethod<'a>>,
}

#[derive(Deserialize)]
#[serde(transparent)]
struct ReadMethod(#[serde(with = "MethodWire")] MethodCoverage);

struct WriteMethod<'a>(&'a MethodCoverage);

impl Serialize for WriteMethod<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        MethodWire::serialize(self.0, serializer)
    }
}

const FIELDS: &[&str] = &[
    "schemaVersion",
    "sourceFingerprint",
    "configurationFingerprint",
    "successful",
    "toolVersions",
    "methods",
];
const METHOD_FIELDS: &[&str] = &[
    "methodId",
    "coveredBranches",
    "totalBranches",
    "coveredLines",
    "totalLines",
];

impl CoverageEvidence {
    pub fn from_json(json: &[u8]) -> Result<Self, EvidenceError> {
        let json = json.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(json);
        let json = std::str::from_utf8(json)
            .map_or_else(|_| Cow::Owned(text::decode(json)), Cow::Borrowed);
        let mut document: Value = serde_json::from_str(&json)?;
        let object = document
            .as_object_mut()
            .ok_or_else(|| EvidenceError::invalid("Coverage evidence must be an object."))?;
        canonicalize(object, FIELDS);
        if let Some(methods) = object.get_mut("methods").and_then(Value::as_array_mut) {
            for method in methods {
                let counters = method
                    .as_object_mut()
                    .ok_or_else(|| EvidenceError::invalid(COUNTER_ERROR))?;
                canonicalize(counters, METHOD_FIELDS);
            }
        }
        let wire: CoverageWire = serde_json::from_value(document)?;
        if wire.schema_version.as_deref() != Some(SCHEMA) {
            return Err(EvidenceError::invalid(SCHEMA_ERROR));
        }
        let (Some(methods), Some(tool_versions)) = (wire.methods, wire.tool_versions) else {
            return Err(EvidenceError::invalid(
                "Coverage methods and tool versions are required.",
            ));
        };
        let evidence = Self {
            source_fingerprint: wire.source_fingerprint.unwrap_or_default(),
            configuration_fingerprint: wire.configuration_fingerprint.unwrap_or_default(),
            successful: wire.successful,
            tool_versions,
            methods: methods.into_iter().map(|method| method.0).collect(),
        };
        evidence.validate()?;
        Ok(evidence)
    }

    pub fn to_json(&self) -> Result<Vec<u8>, EvidenceError> {
        self.validate()?;
        Ok(serde_json::to_vec_pretty(&PublishedCoverage {
            schema_version: SCHEMA,
            source_fingerprint: &self.source_fingerprint,
            configuration_fingerprint: &self.configuration_fingerprint,
            successful: self.successful,
            tool_versions: &self.tool_versions,
            methods: self.methods.iter().map(WriteMethod).collect(),
        })?)
    }

    pub fn matches(&self, source_fingerprint: &str, configuration_fingerprint: &str) -> bool {
        self.successful
            && self.source_fingerprint == source_fingerprint
            && self.configuration_fingerprint == configuration_fingerprint
    }

    fn validate(&self) -> Result<(), EvidenceError> {
        if self.methods.iter().any(|method| !valid_method(method)) {
            return Err(EvidenceError::invalid(COUNTER_ERROR));
        }
        let mut ids = HashSet::with_capacity(self.methods.len());
        if self
            .methods
            .iter()
            .any(|method| !ids.insert(&method.method_id))
        {
            return Err(EvidenceError::invalid(
                "Coverage evidence contains duplicate method identities.",
            ));
        }
        Ok(())
    }

    pub(super) fn retain_matching_identities(
        &mut self,
        versions: &[(Language, &str)],
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        for (language, version) in versions {
            let prefix = format!("{}:", language.as_str());
            let key = format!("{prefix}methodIdentity");
            if self
                .tool_versions
                .get(&key)
                .is_some_and(|actual| actual == version)
            {
                continue;
            }
            let before = self.methods.len();
            self.methods
                .retain(|method| !method.method_id.starts_with(&prefix));
            if self.methods.len() != before {
                diagnostics.push(Diagnostic {
                    code: "coverage.identity_stale",
                    message: "Coverage uses an older method identity. Run explicit execution to refresh it.".into(),
                    file: None,
                    language: Some(*language),
                    extension: None,
                    scope: DiagnosticScope::Project,
                });
            }
        }
    }
}

fn valid_method(method: &MethodCoverage) -> bool {
    !method.method_id.trim().is_empty()
        && (0..=method.total_branches).contains(&method.covered_branches)
        && (0..=method.total_lines).contains(&method.covered_lines)
}

fn counter<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i32, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Integer {
        Value(i32),
        Text(String),
    }
    match Integer::deserialize(deserializer)? {
        Integer::Value(value) => Ok(value),
        Integer::Text(value) => value.parse().map_err(serde::de::Error::custom),
    }
}

fn canonicalize(object: &mut Map<String, Value>, fields: &[&str]) {
    *object = std::mem::take(object)
        .into_iter()
        .map(|(key, value)| {
            let key = fields
                .iter()
                .find(|field| field.eq_ignore_ascii_case(&key))
                .map_or(key, |field| (*field).to_owned());
            (key, value)
        })
        .collect();
}
