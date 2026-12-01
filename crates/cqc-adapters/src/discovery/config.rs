use std::io;
use std::path::Path;

use cqc_app::DiscoveryError;
use serde_json::{Map, Value};

use super::{full_path, glob::Glob, invalid, text};

const INVALID_POLICY: &str =
    "Invalid component policy. Declare components before referring to them.";

pub(super) fn exclusions(
    root: &Path,
    explicit: Option<&Path>,
) -> Result<Vec<Glob>, DiscoveryError> {
    let path = explicit.map_or_else(|| root.join(".cqc.json"), |path| full_path(root, path));
    let config = match read(&path, explicit.is_some())? {
        Some(config) => {
            general_settings(&config, explicit.is_none()).map_err(|error| error.at(&path))?
        }
        None => Vec::new(),
    };
    if explicit.is_none() {
        let path = root.join(".cqc/config.json");
        if let Some(project) = read(&path, false)? {
            project_settings(&project).map_err(|error| error.at(&path))?;
        }
    }
    Ok(config)
}

fn read(path: &Path, required: bool) -> Result<Option<Map<String, Value>>, DiscoveryError> {
    let data = match text::read(path) {
        Ok(data) => data,
        Err(error) if !required && error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(ConfigError::Shape(error.to_string()).at(path)),
    };
    let value: Value = serde_json::from_str(&data)
        .map_err(|error| ConfigError::Shape(error.to_string()).at(path))?;
    Ok(Some(object(&value).map_err(|error| error.at(path))?))
}

fn object(value: &Value) -> Result<Map<String, Value>, ConfigError> {
    let object = value
        .as_object()
        .ok_or_else(|| shape("Configuration must be an object."))?;
    Ok(object
        .iter()
        .map(|(key, value)| (key.to_ascii_lowercase(), value.clone()))
        .collect())
}

fn general_settings(config: &Map<String, Value>, legacy: bool) -> Result<Vec<Glob>, ConfigError> {
    if legacy && config.contains_key("hotspots") {
        return Err(shape(
            "Set 'hotspots' in .cqc/config.json or pass this file as configPath.",
        ));
    }
    for (field, value) in config {
        match field.as_str() {
            "complexitythreshold"
            | "testlinesthreshold"
            | "duplicateminlines"
            | "duplicateminnodes" => threshold(field, value, Threshold::PositiveInteger)?,
            "crapthreshold" => threshold(field, value, Threshold::Interval(f64::MAX))?,
            "duplicatesimilarity" => threshold(field, value, Threshold::Interval(1.0))?,
            "hotspots" => hotspots(value)?,
            "components" | "alloweddependencies" | "forbiddendependencies" | "exclude" => {}
            _ => return Err(unknown(field)),
        }
    }
    component_policy(config)?;
    let excludes = string_array(config.get("exclude"))?;
    if excludes.iter().any(|pattern| pattern.trim().is_empty()) {
        return Err(ConfigError::Policy);
    }
    Ok(excludes.into_iter().map(Glob::new).collect())
}

fn project_settings(config: &Map<String, Value>) -> Result<(), ConfigError> {
    for (field, value) in config {
        match field.as_str() {
            "hotspots" => hotspots(value)?,
            _ => return Err(unknown(field)),
        }
    }
    Ok(())
}

fn component_policy(config: &Map<String, Value>) -> Result<(), ConfigError> {
    let components = string_map(config.get("components"))?;
    if components.iter().any(|(name, patterns)| {
        name.trim().is_empty() || patterns.iter().any(|pattern| pattern.trim().is_empty())
    }) {
        return Err(ConfigError::Policy);
    }
    let allowed = string_map(config.get("alloweddependencies"))?;
    if allowed.iter().any(|(name, links)| {
        !components.contains_key(name)
            || links
                .iter()
                .any(|target| *target != "*" && !components.contains_key(target))
    }) {
        return Err(ConfigError::Policy);
    }
    if let Some(forbidden) = config.get("forbiddendependencies") {
        validate_forbidden(forbidden, &components)?;
    }
    Ok(())
}

fn validate_forbidden(
    forbidden: &Value,
    components: &std::collections::BTreeMap<&str, Vec<&str>>,
) -> Result<(), ConfigError> {
    for value in forbidden.as_array().ok_or(ConfigError::Policy)? {
        let pair = string_array(Some(value))?;
        if pair.len() != 2 || !pair.iter().all(|target| components.contains_key(target)) {
            return Err(ConfigError::Policy);
        }
    }
    Ok(())
}

fn string_map(
    value: Option<&Value>,
) -> Result<std::collections::BTreeMap<&str, Vec<&str>>, ConfigError> {
    let Some(value) = value else {
        return Ok(std::collections::BTreeMap::new());
    };
    value
        .as_object()
        .ok_or(ConfigError::Policy)?
        .iter()
        .map(|(key, value)| Ok((key.as_str(), string_array(Some(value))?)))
        .collect()
}

fn string_array(value: Option<&Value>) -> Result<Vec<&str>, ConfigError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    value
        .as_array()
        .ok_or(ConfigError::Policy)?
        .iter()
        .map(|value| value.as_str().ok_or(ConfigError::Policy))
        .collect()
}

enum Threshold {
    PositiveInteger,
    Interval(f64),
}

fn threshold(field: &str, value: &Value, kind: Threshold) -> Result<(), ConfigError> {
    let (valid, expected) = match kind {
        Threshold::PositiveInteger => (
            int_json(value)
                .or_else(|| value.as_str()?.parse().ok())
                .map(|number| number >= 1),
            "an integer",
        ),
        Threshold::Interval(maximum) => (
            value
                .as_f64()
                .or_else(|| value.as_str()?.parse().ok())
                .map(|number| (0.0..=maximum).contains(&number)),
            "a number",
        ),
    };
    match valid {
        Some(true) => Ok(()),
        Some(false) => Err(ConfigError::Threshold),
        None => Err(shape(format!("Setting '{field}' must be {expected}."))),
    }
}

fn hotspots(value: &Value) -> Result<(), ConfigError> {
    if !value.is_object() {
        return Err(shape("Setting 'hotspots' must be an object."));
    }
    for (field, value) in object(value)? {
        let (key, defaults) = match field.as_str() {
            "editcommits" => ("hotspots.editCommits", (10, 30)),
            "constructorparameters" => ("hotspots.constructorParameters", (7, 10)),
            "classlines" => ("hotspots.classLines", (400, 800)),
            _ => return Err(unknown(&field)),
        };
        bounds(key, &value, defaults)?;
    }
    Ok(())
}

fn bounds(key: &str, value: &Value, (mut lower, mut upper): (i32, i32)) -> Result<(), ConfigError> {
    for (field, value) in object(value)? {
        let target = match field.as_str() {
            "lower" => &mut lower,
            "upper" => &mut upper,
            _ => return Err(unknown(&field)),
        };
        *target = int_json(&value)
            .filter(|number| *number >= 0)
            .ok_or_else(|| {
                shape(format!(
                    "Setting '{key}.{field}' must be a non-negative integer."
                ))
            })?;
    }
    if upper <= lower {
        return Err(shape(format!(
            "Setting '{key}.upper' must exceed '{key}.lower'."
        )));
    }
    Ok(())
}

fn int_json(value: &Value) -> Option<i32> {
    value.as_i64().and_then(|number| number.try_into().ok())
}

fn unknown(field: &str) -> ConfigError {
    shape(format!("Unrecognized setting '{field}'."))
}

fn shape(message: impl Into<String>) -> ConfigError {
    ConfigError::Shape(message.into())
}

enum ConfigError {
    Shape(String),
    Threshold,
    Policy,
}

impl ConfigError {
    fn at(self, path: &Path) -> DiscoveryError {
        match self {
            Self::Shape(message) => {
                invalid(format!("Configuration '{}': {message}", path.display()))
            }
            Self::Threshold => invalid("Invalid quality threshold."),
            Self::Policy => invalid(INVALID_POLICY),
        }
    }
}
