use std::collections::BTreeMap;

use cqc_app::DiscoveryError;
use roxmltree::Node;
use serde_json::{Value, json};

use super::super::invalid;

pub(super) struct Signature<'a> {
    type_id: &'a str,
    member: &'a str,
    parameters: Vec<String>,
}

impl<'a> Signature<'a> {
    pub fn from_method(
        type_id: &'a str,
        method: Node<'a, '_>,
    ) -> Result<Option<Self>, DiscoveryError> {
        let member = match method.attribute("name").unwrap_or_default() {
            "" | "<clinit>" => return Ok(None),
            "<init>" => ".ctor",
            member => member,
        };
        let parameters = Descriptor(method.attribute("desc").unwrap_or_default()).parameters()?;
        Ok(Some(Self {
            type_id,
            member,
            parameters,
        }))
    }

    pub fn key(&self) -> String {
        self.key_with(&self.parameters)
    }

    pub fn matches<'f>(&self, methods: &'f BTreeMap<&str, Vec<&'f str>>) -> &'f [&'f str] {
        let key = self.key();
        let legacy = key.replace('$', ".");
        methods
            .get(key.as_str())
            .or_else(|| methods.get(legacy.as_str()))
            .or_else(|| {
                let inner = self.without_enclosing_instance()?;
                let key = self.key_with(inner).replace('$', ".");
                methods.get(key.as_str())
            })
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    fn without_enclosing_instance(&self) -> Option<&[String]> {
        let (enclosing, _) = self.type_id.rsplit_once('$')?;
        let (parameter, rest) = self.parameters.split_first()?;
        (self.member == ".ctor" && parameter == enclosing).then_some(rest)
    }

    fn key_with(&self, parameters: &[String]) -> String {
        format!("{}.{}({})", self.type_id, self.member, parameters.join(","))
    }
}

struct Descriptor<'a>(&'a str);

impl<'a> Descriptor<'a> {
    fn parameters(self) -> Result<Vec<String>, DiscoveryError> {
        let (_, descriptor) = self
            .0
            .split_once('(')
            .ok_or_else(|| invalid("Invalid JVM method descriptor."))?;
        let (mut types, _) = descriptor
            .split_once(')')
            .ok_or_else(|| invalid("Invalid JVM method descriptor."))?;
        let mut parameters = Vec::new();
        while !types.is_empty() {
            let (parameter, remainder) = Self(types).parameter()?;
            parameters.push(parameter);
            types = remainder;
        }
        Ok(parameters)
    }

    fn parameter(self) -> Result<(String, &'a str), DiscoveryError> {
        let scalar = self.0.trim_start_matches('[');
        let arrays = self.0.len() - scalar.len();
        let (name, rest) = if let Some(object) = scalar.strip_prefix('L') {
            let (name, rest) = object
                .split_once(';')
                .ok_or_else(|| invalid("Invalid JVM object descriptor."))?;
            (name.replace('/', "."), rest)
        } else {
            let (name, rest) = Self(scalar).primitive()?;
            (name.to_owned(), rest)
        };
        Ok((format!("{name}{}", "[]".repeat(arrays)), rest))
    }

    fn primitive(self) -> Result<(&'static str, &'a str), DiscoveryError> {
        const TYPES: [(&str, &str); 8] = [
            ("Z", "boolean"),
            ("B", "byte"),
            ("C", "char"),
            ("S", "short"),
            ("I", "int"),
            ("J", "long"),
            ("F", "float"),
            ("D", "double"),
        ];
        TYPES
            .into_iter()
            .find_map(|(code, name)| self.0.strip_prefix(code).map(|rest| (name, rest)))
            .ok_or_else(|| invalid("Invalid JVM descriptor."))
    }
}

pub(super) fn counters(id: &str, method: Node<'_, '_>) -> Result<Value, DiscoveryError> {
    let (branches, total_branches) = counter(method, "BRANCH")?;
    let (lines, total_lines) = counter(method, "LINE")?;
    Ok(json!({
        "methodId": id, "coveredBranches": branches, "totalBranches": total_branches,
        "coveredLines": lines, "totalLines": total_lines,
    }))
}

fn counter(method: Node<'_, '_>, name: &str) -> Result<(i32, i32), DiscoveryError> {
    let mut counters = method
        .children()
        .filter(|child| child.has_tag_name("counter") && child.attribute("type") == Some(name));
    let Some(counter) = counters.next() else {
        return Ok((0, 0));
    };
    if counters.next().is_some() {
        return Err(invalid(format!("Duplicate JaCoCo {name} counter.")));
    }
    let covered = count(counter, "covered")?;
    let total = covered
        .checked_add(count(counter, "missed")?)
        .ok_or_else(|| invalid("JaCoCo counter overflow."))?;
    Ok((covered, total))
}

fn count(counter: Node<'_, '_>, attribute: &str) -> Result<i32, DiscoveryError> {
    counter
        .attribute(attribute)
        .unwrap_or("0")
        .parse()
        .map_err(|_| invalid("Invalid JaCoCo counter."))
}
