use std::collections::BTreeMap;
use std::fmt::Write;

use cqc_domain::{HotspotRange, HotspotThresholds, QualityConfig};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

pub(super) fn configuration(config: &QualityConfig) -> String {
    let value = json!({
        "complexityThreshold": config.complexity_threshold,
        "crapThreshold": config.crap_threshold,
        "testLinesThreshold": config.test_lines_threshold,
        "duplicateSimilarity": config.duplicate_similarity,
        "duplicateMinLines": config.duplicate_min_lines,
        "duplicateMinNodes": config.duplicate_min_nodes,
        "hotspots": hotspots(config.hotspots),
        "components": ordered_map(&config.components),
        "allowedDependencies": ordered_map(&config.allowed_dependencies),
        "forbiddenDependencies": config.forbidden_dependencies,
        "exclude": config.exclude,
    });
    digest(&value)
}

pub(crate) fn digest(value: &Value) -> String {
    format!("{:x}", Sha256::digest(canonical(value).as_bytes()))
}

pub(crate) fn default_project_config_json() -> String {
    canonical(&json!({"hotspots": hotspots(HotspotThresholds::default())}))
}

fn canonical(value: &Value) -> String {
    let mut canonical = String::new();
    write_value(&mut canonical, value, 0);
    canonical
}

fn hotspots(hotspots: HotspotThresholds) -> Value {
    json!({
        "editCommits": range(hotspots.edit_commits),
        "constructorParameters": range(hotspots.constructor_parameters),
        "classLines": range(hotspots.class_lines),
    })
}

fn range(range: HotspotRange) -> Value {
    json!({"lower": range.lower, "upper": range.upper})
}

fn ordered_map(entries: &BTreeMap<String, Vec<String>>) -> Map<String, Value> {
    let mut entries: Vec<_> = entries.iter().collect();
    entries.sort_by(|(left, _), (right, _)| left.encode_utf16().cmp(right.encode_utf16()));
    entries
        .into_iter()
        .map(|(key, value)| (key.clone(), json!(value)))
        .collect()
}

fn write_value(output: &mut String, value: &Value, depth: usize) {
    match value {
        Value::Object(object) => write_object(output, object, depth),
        Value::Array(values) => write_array(output, values, depth),
        Value::String(value) => write_string(output, value),
        Value::Number(number) if number.is_f64() => {
            write_double(output, number.as_f64().expect("finite double"))
        }
        Value::Number(number) => write!(output, "{number}").expect("append to String"),
        Value::Bool(value) => write!(output, "{value}").expect("append to String"),
        Value::Null => output.push_str("null"),
    }
}

fn write_object(output: &mut String, object: &Map<String, Value>, depth: usize) {
    output.push('{');
    for (index, (key, value)) in object.iter().enumerate() {
        entry(output, index, depth);
        write_string(output, key);
        output.push_str(": ");
        write_value(output, value, depth + 1);
    }
    close(output, object.is_empty(), depth, '}');
}

fn write_array(output: &mut String, values: &[Value], depth: usize) {
    output.push('[');
    for (index, value) in values.iter().enumerate() {
        entry(output, index, depth);
        write_value(output, value, depth + 1);
    }
    close(output, values.is_empty(), depth, ']');
}

fn entry(output: &mut String, index: usize, depth: usize) {
    if index != 0 {
        output.push(',');
    }
    indent(output, depth + 1);
}

fn close(output: &mut String, empty: bool, depth: usize, delimiter: char) {
    if !empty {
        indent(output, depth);
    }
    output.push(delimiter);
}

fn indent(output: &mut String, depth: usize) {
    output.push('\n');
    output.extend(std::iter::repeat_n(' ', depth * 2));
}

fn write_string(output: &mut String, value: &str) {
    output.push('"');
    for character in value.chars() {
        match character {
            '\\' => output.push_str(r"\\"),
            '\n' => output.push_str(r"\n"),
            '\r' => output.push_str(r"\r"),
            '\t' => output.push_str(r"\t"),
            '\u{08}' => output.push_str(r"\b"),
            '\u{0c}' => output.push_str(r"\f"),
            ' '..='~' if !matches!(character, '<' | '>' | '&' | '\'' | '"' | '+' | '`') => {
                output.push(character)
            }
            _ => {
                for unit in character.encode_utf16(&mut [0; 2]) {
                    write!(output, "\\u{unit:04X}").expect("append to String");
                }
            }
        }
    }
    output.push('"');
}

fn write_double(output: &mut String, value: f64) {
    // The .NET JSON writer uses round-trip general formatting with a two-digit minimum exponent.
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific.split_once('e').expect("scientific double");
    let exponent: i32 = exponent.parse().expect("numeric exponent");
    if (-4..17).contains(&exponent) {
        write!(output, "{value}").expect("append to String");
    } else {
        write!(output, "{mantissa}E{exponent:+03}").expect("append to String");
    }
}
