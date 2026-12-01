pub(crate) mod fingerprint;

pub(crate) use fingerprint::default_project_config_json;

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use cqc_app::DiscoveryError;
use cqc_domain::{HotspotRange, HotspotThresholds, QualityConfig};
use serde_json::{Map, Value};

use super::{full_path, invalid, text};

const INVALID_POLICY: &str =
    "Invalid component policy. Declare components before referring to them.";

pub fn load_quality_config(
    root: &Path,
    explicit: Option<&Path>,
) -> Result<(QualityConfig, String), DiscoveryError> {
    let path = explicit.map_or_else(|| root.join(".cqc.json"), |path| full_path(root, path));
    let mut quality = match read(&path, explicit.is_some())? {
        Some(config) => {
            general_settings(&config, explicit.is_none()).map_err(|error| error.at(&path))?
        }
        None => QualityConfig::default(),
    };
    if explicit.is_none() {
        let path = root.join(".cqc/config.json");
        if let Some(project) = read(&path, false)? {
            quality.hotspots = project_settings(&project).map_err(|error| error.at(&path))?;
        }
    }
    let fingerprint = fingerprint::configuration(&quality);
    Ok((quality, fingerprint))
}

fn read(path: &Path, required: bool) -> Result<Option<Map<String, Value>>, DiscoveryError> {
    let data = match text::read(path) {
        Ok(data) => data,
        Err(error)
            if !required
                && matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
        {
            return Ok(None);
        }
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

fn general_settings(
    config: &Map<String, Value>,
    legacy: bool,
) -> Result<QualityConfig, ConfigError> {
    if legacy && config.contains_key("hotspots") {
        return Err(shape(
            "Set 'hotspots' in .cqc/config.json or pass this file as configPath.",
        ));
    }
    let mut quality = QualityConfig::default();
    for (field, value) in config {
        apply(&mut quality, field, value)?;
    }
    validate_policy(&quality)?;
    Ok(quality)
}

fn apply(quality: &mut QualityConfig, field: &str, value: &Value) -> Result<(), ConfigError> {
    match field {
        "complexitythreshold" => quality.complexity_threshold = positive_integer(field, value)?,
        "testlinesthreshold" => quality.test_lines_threshold = positive_integer(field, value)?,
        "duplicateminlines" => quality.duplicate_min_lines = positive_integer(field, value)?,
        "duplicateminnodes" => quality.duplicate_min_nodes = positive_integer(field, value)?,
        "crapthreshold" => quality.crap_threshold = interval(field, value, f64::MAX)?,
        "duplicatesimilarity" => quality.duplicate_similarity = interval(field, value, 1.0)?,
        "hotspots" => quality.hotspots = hotspots(value)?,
        "components" => quality.components = string_map(value)?,
        "alloweddependencies" => quality.allowed_dependencies = string_map(value)?,
        "forbiddendependencies" => {
            quality.forbidden_dependencies = value
                .as_array()
                .ok_or(ConfigError::Policy)?
                .iter()
                .map(string_array)
                .collect::<Result<_, _>>()?
        }
        "exclude" => quality.exclude = string_array(value)?,
        _ => return Err(unknown(field)),
    }
    Ok(())
}

fn project_settings(config: &Map<String, Value>) -> Result<HotspotThresholds, ConfigError> {
    if let Some(field) = config.keys().find(|field| field.as_str() != "hotspots") {
        return Err(unknown(field));
    }
    config
        .get("hotspots")
        .map_or_else(|| Ok(HotspotThresholds::default()), hotspots)
}

fn validate_policy(quality: &QualityConfig) -> Result<(), ConfigError> {
    let components = &quality.components;
    let valid_target = |name: &String| components.contains_key(name);
    if components.keys().any(|name| name.trim().is_empty())
        || quality.allowed_dependencies.iter().any(|(name, links)| {
            !valid_target(name)
                || links
                    .iter()
                    .any(|target| target != "*" && !valid_target(target))
        })
        || quality
            .forbidden_dependencies
            .iter()
            .any(|pair| pair.len() != 2 || !pair.iter().all(valid_target))
    {
        return Err(ConfigError::Policy);
    }
    Ok(())
}

fn string_map(value: &Value) -> Result<BTreeMap<String, Vec<String>>, ConfigError> {
    value
        .as_object()
        .ok_or(ConfigError::Policy)?
        .iter()
        .map(|(key, value)| Ok((key.clone(), string_array(value)?)))
        .collect()
}

fn string_array(value: &Value) -> Result<Vec<String>, ConfigError> {
    value
        .as_array()
        .ok_or(ConfigError::Policy)?
        .iter()
        .map(|value| {
            value
                .as_str()
                .filter(|value| !value.trim().is_empty())
                .map(str::to_owned)
                .ok_or(ConfigError::Policy)
        })
        .collect()
}

fn positive_integer(field: &str, value: &Value) -> Result<i32, ConfigError> {
    let number = int_json(value).or_else(|| value.as_str()?.parse().ok());
    valid_threshold(field, number, |number| number >= 1, "an integer")
}

fn interval(field: &str, value: &Value, maximum: f64) -> Result<f64, ConfigError> {
    let number = value.as_f64().or_else(|| value.as_str()?.parse().ok());
    valid_threshold(
        field,
        number,
        |number| (0.0..=maximum).contains(&number),
        "a number",
    )
}

fn valid_threshold<T: Copy>(
    field: &str,
    number: Option<T>,
    valid: impl FnOnce(T) -> bool,
    expected: &str,
) -> Result<T, ConfigError> {
    let number = number.ok_or_else(|| shape(format!("Setting '{field}' must be {expected}.")))?;
    if !valid(number) {
        return Err(ConfigError::Threshold);
    }
    Ok(number)
}

fn hotspots(value: &Value) -> Result<HotspotThresholds, ConfigError> {
    if !value.is_object() {
        return Err(shape("Setting 'hotspots' must be an object."));
    }
    let mut hotspots = HotspotThresholds::default();
    for (field, value) in object(value)? {
        let (key, range) = match field.as_str() {
            "editcommits" => ("hotspots.editCommits", &mut hotspots.edit_commits),
            "constructorparameters" => (
                "hotspots.constructorParameters",
                &mut hotspots.constructor_parameters,
            ),
            "classlines" => ("hotspots.classLines", &mut hotspots.class_lines),
            _ => return Err(unknown(&field)),
        };
        bounds(key, &value, range)?;
    }
    Ok(hotspots)
}

fn bounds(key: &str, value: &Value, range: &mut HotspotRange) -> Result<(), ConfigError> {
    for (field, value) in object(value)? {
        let bound = match field.as_str() {
            "lower" => &mut range.lower,
            "upper" => &mut range.upper,
            _ => return Err(unknown(&field)),
        };
        *bound = int_json(&value)
            .filter(|number| *number >= 0)
            .ok_or_else(|| {
                shape(format!(
                    "Setting '{key}.{field}' must be a non-negative integer."
                ))
            })?;
    }
    if range.upper <= range.lower {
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
