mod downstream;
mod matching;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use cqc_app::{DiscoveryControl, DiscoveryError};
use roxmltree::{Document, ParsingOptions};
use serde_json::{Value, json};

use super::{diagnostic, invalid, ordinal, unique};

pub(super) use downstream::Downstream;

pub(in crate::workers) fn read(
    build: &Value,
    methods: &[Value],
    control: &DiscoveryControl,
) -> Result<(Value, Value), DiscoveryError> {
    let mut diagnostics = Vec::new();
    let mut counters = Vec::new();
    let reports = build["reports"]
        .as_array()
        .ok_or_else(|| invalid("Invalid Maven coverage reports."))?;
    for report in reports {
        control.check()?;
        let report = report
            .as_str()
            .ok_or_else(|| invalid("Invalid Maven coverage report path."))?;
        let owner = build["reportModules"][report].as_str();
        let mut matcher = MatchReport::new(owner, methods);
        matcher.read(Path::new(report), control)?;
        counters.extend(matcher.counters);
        diagnostics.extend(matcher.diagnostics);
    }
    let mut counters = unique(counters).into_iter().collect::<Vec<_>>();
    counters.sort_by(|first, second| ordinal(&first.0, &second.0));
    Ok((
        json!(
            counters
                .into_iter()
                .map(|(_, counter)| counter)
                .collect::<Vec<_>>()
        ),
        json!(diagnostics),
    ))
}

struct MatchReport<'a> {
    methods: BTreeMap<&'a str, Vec<&'a str>>,
    owner: Option<&'a str>,
    counters: Vec<(String, Value)>,
    diagnostics: Vec<Value>,
}

impl<'a> MatchReport<'a> {
    fn new(owner: Option<&'a str>, methods: &'a [Value]) -> Self {
        let mut entries = BTreeMap::<_, Vec<_>>::new();
        let context = owner.map(|owner| format!("{owner}#main"));
        for method in methods
            .iter()
            .filter(|method| method["contextId"].as_str() == context.as_deref())
        {
            if let Some(id) = method["id"].as_str() {
                let signature = method["coverageSignature"].as_str().unwrap_or(id);
                entries
                    .entry(signature.strip_prefix("java:").unwrap_or(signature))
                    .or_default()
                    .push(id);
            }
        }
        Self {
            methods: entries,
            owner,
            counters: Vec::new(),
            diagnostics: Vec::new(),
        }
    }

    fn read(&mut self, path: &Path, control: &DiscoveryControl) -> Result<(), DiscoveryError> {
        let xml = fs::read_to_string(path).map_err(|error| DiscoveryError::io(path, error))?;
        let report = jacoco_xml(&xml)?;
        for class in report
            .descendants()
            .filter(|node| node.has_tag_name("class"))
        {
            control.check()?;
            let type_id = class
                .attribute("name")
                .unwrap_or_default()
                .replace('/', ".");
            for entry in class.children().filter(|node| node.has_tag_name("method")) {
                self.measure(&type_id, entry)?;
            }
        }
        Ok(())
    }

    fn measure(
        &mut self,
        type_id: &str,
        entry: roxmltree::Node<'_, '_>,
    ) -> Result<(), DiscoveryError> {
        let Some(signature) = matching::Signature::from_method(type_id, entry)? else {
            return Ok(());
        };
        match signature.matches(&self.methods) {
            [id] => self
                .counters
                .push(((*id).to_owned(), matching::counters(id, entry)?)),
            [] => {}
            _ => self.ambiguous(&signature.key()),
        }
        Ok(())
    }

    fn ambiguous(&mut self, signature: &str) {
        let mut warning = diagnostic(
            "java.coverage_signature_ambiguous",
            format!("Multiple authored methods match JaCoCo signature {signature}."),
            self.owner,
        );
        warning["construct"] = json!(signature);
        self.diagnostics.push(warning);
    }
}

fn jacoco_xml(xml: &str) -> Result<Document<'_>, DiscoveryError> {
    let options = ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    Document::parse_with_options(xml, options).map_err(|error| invalid(error.to_string()))
}
