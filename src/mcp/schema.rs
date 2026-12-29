//! Validate the JSON Schema subset published by the tool catalogue. Domain
//! checks (indices, asset compatibility, staging) stay with each operation.
use anyhow::{Result, bail, ensure};
use regex::Regex;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
    sync::{LazyLock, Mutex},
};

pub(super) fn validate(schema: &Value, args: &Value) -> Result<()> {
    let mut path = String::from("arguments");
    check(schema, args, &mut path).map_err(|error| anyhow::anyhow!("{path}: {error}"))
}

fn matches_type(kind: &Value, value: &Value) -> bool {
    match kind.as_str() {
        Some("integer") => value.is_u64() || value.is_i64(),
        Some("number") => value.is_number(),
        Some("string") => value.is_string(),
        Some("object") => value.is_object(),
        Some("boolean") => value.is_boolean(),
        Some("array") => value.is_array(),
        Some("null") => value.is_null(),
        _ => kind
            .as_array()
            .is_some_and(|types| types.iter().any(|t| matches_type(t, value))),
    }
}

// Only the server's schemas supply patterns. Cache once across HTTP workers.
fn matches_pattern(pattern: &str, text: &str) -> Result<bool> {
    static PATTERNS: LazyLock<Mutex<HashMap<String, Regex>>> = LazyLock::new(Default::default);
    let mut patterns = PATTERNS.lock().unwrap_or_else(|err| err.into_inner());
    if !patterns.contains_key(pattern) {
        patterns.insert(pattern.to_owned(), Regex::new(pattern)?);
    }
    let re = patterns[pattern].clone();
    drop(patterns);
    Ok(re.is_match(text))
}

fn length(schema: &Value, n: usize, min: &str, max: &str) -> Result<()> {
    if let Some(low) = schema[min].as_u64() {
        ensure!(n as u64 >= low, "{min} is {low}, got {n}");
    }
    if let Some(high) = schema[max].as_u64() {
        ensure!(n as u64 <= high, "{max} is {high}, got {n}");
    }
    Ok(())
}

fn check(schema: &Value, value: &Value, path: &mut String) -> Result<()> {
    if let Some(kind) = schema.get("type")
        && !matches_type(kind, value)
    {
        let field = path.rsplit('.').next().unwrap_or(path);
        if let Some(name) = kind.as_str() {
            bail!("Expected {name} {field}");
        }
        bail!("Expected one of {kind}");
    }
    if let Some(choices) = schema["enum"].as_array()
        && !choices.contains(value)
    {
        if let Some(name) = value.as_str().filter(|name| name.len() <= 64) {
            let mut options = choices.iter().filter_map(Value::as_str).collect::<Vec<_>>();
            if let Some(last) = options.pop()
                && !options.is_empty()
            {
                bail!(
                    "unknown variant `{name}`. Choose {} or {last}",
                    options.join(", ")
                );
            }
        }
        bail!("Expected one of {}", schema["enum"]);
    }
    if let Some(expected) = schema.get("const") {
        ensure!(expected == value, "Expected {expected}");
    }
    match value {
        Value::Object(fields) => {
            let required = |keys: &Value| -> Result<()> {
                for key in keys
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    ensure!(fields.contains_key(key), "missing field `{key}`");
                }
                Ok(())
            };
            required(&schema["required"])?;
            length(schema, fields.len(), "minProperties", "maxProperties")?;
            for (key, item) in fields {
                let parent = path.len();
                path.push('.');
                if key.len() <= 128 {
                    path.push_str(key);
                } else {
                    path.extend(key.chars().take(32));
                    path.push('…');
                }
                if let Some(keys) = schema["dependentRequired"].get(key) {
                    required(keys)?;
                }
                let sub = schema["properties"]
                    .get(key)
                    .unwrap_or(&schema["additionalProperties"]);
                ensure!(sub != false, "Unknown field");
                if sub.is_object() {
                    check(sub, item, path)?;
                }
                path.truncate(parent);
            }
        }
        Value::Array(items) => {
            length(schema, items.len(), "minItems", "maxItems")?;
            let mut seen = (schema["uniqueItems"] == true).then(HashSet::new);
            for (i, item) in items.iter().enumerate() {
                let parent = path.len();
                write!(path, "[{i}]")?;
                if let Some(set) = &mut seen {
                    ensure!(set.insert(item), "Duplicate array entry");
                }
                if let Some(sub) = schema.get("items") {
                    check(sub, item, path)?;
                }
                path.truncate(parent);
            }
        }
        Value::Number(num) => {
            for key in ["minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum"] {
                if let Some(bound) = schema.get(key) {
                    let ordering = match (num.as_u64(), bound.as_u64()) {
                        (Some(a), Some(b)) => a.cmp(&b),
                        _ => num
                            .as_f64()
                            .and_then(|a| a.partial_cmp(&bound.as_f64()?))
                            .ok_or_else(|| anyhow::anyhow!("Invalid {key}"))?,
                    };
                    let valid = match key {
                        "minimum" => ordering.is_ge(),
                        "maximum" => ordering.is_le(),
                        "exclusiveMinimum" => ordering.is_gt(),
                        _ => ordering.is_lt(),
                    };
                    ensure!(valid, "{key} is {bound}, got {num}");
                }
            }
        }
        Value::String(s) => {
            if schema.get("minLength").is_some() || schema.get("maxLength").is_some() {
                length(schema, s.chars().count(), "minLength", "maxLength")?;
            }
            if let Some(pattern) = schema["pattern"].as_str()
                && !matches_pattern(pattern, s)?
            {
                if matches!(pattern, "^[0-9a-f]{64}$" | "^[a-f0-9]{64}$") {
                    bail!(
                        "{} must contain 64 lowercase hexadecimal digits",
                        path.rsplit('.').next().unwrap_or(path)
                    );
                }
                bail!("Expected a string matching {pattern}");
            }
        }
        _ => {}
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(options) = schema[key].as_array() {
            let mut matching = options
                .iter()
                .filter(|sub| check(sub, value, &mut path.clone()).is_ok());
            ensure!(
                matching.next().is_some(),
                "Expected a match for {key} {}",
                schema[key]
            );
            ensure!(
                key != "oneOf" || matching.next().is_none(),
                "Expected exactly one matching option"
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn declared(name: &str) -> Value {
        super::super::catalog()["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == name)
            .unwrap()["inputSchema"]
            .clone()
    }

    #[test]
    fn catalog_only_uses_supported_constraints() {
        fn inspect(schema: &Value, tool: &str) {
            for (key, value) in schema.as_object().unwrap().iter() {
                match key.as_str() {
                    "pattern" => {
                        matches_pattern(value.as_str().unwrap(), "").unwrap();
                    }
                    "default" => {
                        validate(schema, value).unwrap_or_else(|e| panic!("{tool} default: {e}"))
                    }
                    "properties" => {
                        for field in value.as_object().unwrap().values() {
                            inspect(field, tool);
                        }
                    }
                    "required" if schema.get("properties").is_some() => {
                        for name in value.as_array().unwrap() {
                            assert!(
                                schema["properties"].get(name.as_str().unwrap()).is_some(),
                                "{tool} missing {name}"
                            );
                        }
                    }
                    "items" => inspect(value, tool),
                    "additionalProperties" if value.is_object() => inspect(value, tool),
                    "oneOf" | "anyOf" => {
                        for option in value.as_array().unwrap() {
                            inspect(option, tool);
                        }
                    }
                    "description"
                    | "type"
                    | "enum"
                    | "const"
                    | "additionalProperties"
                    | "required"
                    | "dependentRequired"
                    | "uniqueItems"
                    | "minItems"
                    | "maxItems"
                    | "minLength"
                    | "maxLength"
                    | "minProperties"
                    | "maxProperties"
                    | "minimum"
                    | "maximum"
                    | "exclusiveMinimum"
                    | "exclusiveMaximum" => {}
                    _ => panic!("{tool} has unsupported schema keyword {key}"),
                }
            }
        }
        for tool in super::super::catalog()["tools"].as_array().unwrap() {
            inspect(&tool["inputSchema"], tool["name"].as_str().unwrap());
        }
    }

    #[test]
    fn alternatives_and_invalid_arguments() -> Result<()> {
        let schema = json!({
            "type":"object",
            "properties":{"file":{"type":"string","minLength":1},"active":{"const":true}},
            "additionalProperties":false,
            "oneOf":[{"required":["file"]},{"required":["active"]}]
        });
        validate(&schema, &json!({"active":true}))?;
        validate(&schema, &json!({"file":"local"}))?;
        for value in [
            json!(null),
            json!([]),
            json!({}),
            json!({"active":false}),
            json!({"file":""}),
            json!({"file":"a","active":true}),
        ] {
            assert!(validate(&schema, &value).is_err(), "{value}");
        }
        let mut bad = json!({});
        bad["large".repeat(20_000)] = json!(true);
        assert!(validate(&schema, &bad).unwrap_err().to_string().len() < 256);
        Ok(())
    }

    #[test]
    fn nested_edit_errors_identify_the_field() -> Result<()> {
        let edit = declared("edit_project");
        let valid = json!({"project":"a","destination":"b","item":0,"lens":{"name":"smoke","intensity":0.1},
            "shaders":[{"index":0,"intensity":0}],"embedded_textures":[{"name":"a","new_name":"b"}]});
        validate(&edit, &valid)?;
        for (key, replacement, location) in [
            ("item", json!(1.2), "item"),
            ("item", json!(-1), "item"),
            ("tags", json!(["one", "one"]), "tags[1]"),
            ("collection", json!("bad/id"), "collection"),
            ("lens", json!({"intensity":0.5}), "lens.intensity"),
            ("lens", json!({"intensitty":0.5}), "lens.intensitty"),
            ("shaders", json!([{"index":0}]), "shaders[0]"),
            (
                "shaders",
                json!([{"index":0,"falloff":1e12}]),
                "shaders[0].falloff",
            ),
            (
                "embedded_textures",
                json!([{"name":"orphan"}]),
                "embedded_textures[0]",
            ),
            ("unused", json!(true), "unused"),
        ] {
            let mut invalid = valid.clone();
            invalid[key] = replacement;
            let error = validate(&edit, &invalid).unwrap_err().to_string();
            assert!(
                error.starts_with(&format!("arguments.{location}:")),
                "{error}"
            );
        }
        Ok(())
    }

    #[test]
    fn respects_nullable_settings_labels_and_exact_integer_bounds() -> Result<()> {
        validate(
            &declared("set_project_details"),
            &json!({"project":"a","destination":"b",
            "texture_limit":null,"map_limits":[null,4096,512],"title":"é".repeat(128)}),
        )?;
        let bulk = declared("bulk_edit_project");
        let mut edit =
            json!({"project":"a","destination":"b","items":[0],"fitting":{"heel_height":null}});
        validate(&bulk, &edit)?;
        edit["fitting"]["hide_hair"] = json!(true);
        assert!(validate(&bulk, &edit).is_err());
        let tattoo = declared("edit_tattoo");
        validate(&tattoo, &json!({"destination":"b","labels":{"en":"shirt"}}))?;
        assert!(validate(&tattoo, &json!({"destination":"b","labels":{"en":1}})).is_err());
        let revision = json!({"type":"integer","maximum":u64::MAX-1});
        validate(&revision, &json!(u64::MAX - 1))?;
        assert!(validate(&revision, &json!(u64::MAX)).is_err());
        validate(&json!({"type":"number","minimum":0}), &json!(-0.0))?;
        Ok(())
    }

    #[test]
    fn preserves_error_hints_from_older_clients() {
        for (name, args, detail) in [
            (
                "import_grzy_project",
                json!({"source":"a","destination":"b","link_assets":"no"}),
                "Expected boolean link_assets",
            ),
            (
                "inspect_grzy_project",
                json!({"source":"a","expected_revision":"abc"}),
                "expected_revision must contain 64 lowercase hexadecimal digits",
            ),
            (
                "preview_item",
                json!({"project":"a","item":0,"background":"missing"}),
                "Choose studio, gray, white or black",
            ),
            (
                "set_texture_encoding",
                json!({"project":"a","destination":"b"}),
                "missing field `items`",
            ),
            (
                "create_project",
                json!({"destination":"b","tattoo_outputs":["unknown_shop"]}),
                "unknown variant `unknown_shop`",
            ),
        ] {
            let error = validate(&declared(name), &args).unwrap_err().to_string();
            assert!(error.contains(detail), "{error}");
        }
    }
}
