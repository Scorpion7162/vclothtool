use super::*;

pub(super) fn tools() -> Vec<Value> {
    let mut definition = tool(
        "batch",
        "Run 1–32 tool calls in order. All schemas are checked first. Published results survive later failures. No nested batches. Image results reference content indexes.",
        false,
        json!({
            "calls":{"type":"array","minItems":1,"maxItems":32,"items":{"type":"object","properties":{
                "name":{"type":"string","minLength":1},"arguments":{"type":"object"}
            },"required":["name"],"additionalProperties":false}},
            "stop_on_error":{"type":"boolean","default":true}
        }),
        &["calls"],
    );
    definition["annotations"]["destructiveHint"] = json!(true);
    vec![definition]
}

pub(super) fn call(_: &str, args: &Value) -> Result<Value> {
    let calls = args["calls"].as_array().context("Expected calls")?;
    let mut prepared = Vec::with_capacity(calls.len());
    for (index, params) in calls.iter().enumerate() {
        ensure!(params["name"] != "batch", "Nested batch at calls[{index}]");
        prepared.push(prepare(params).with_context(|| format!("calls[{index}]"))?);
    }
    let mut rows = Vec::new();
    let mut images = Vec::new();
    let mut failures = 0;
    let mut bytes = 0;
    let mut stop_reason = None;
    for (index, (name, arguments, handler)) in prepared.into_iter().enumerate() {
        crate::progress::report(format_args!("Batch {}/{}: {name}", index + 1, calls.len()));
        let mut row = json!({"name":name,"index":index});
        let outcome = crate::progress::checkpoint().and_then(|_| handler(name, arguments));
        match outcome {
            Ok(content) if content["type"] == "image" => {
                bytes += content["data"].as_str().map_or(0, str::len);
                images.push(content);
                row["content_index"] = json!(images.len());
            }
            Ok(content) => {
                let text = content["text"].as_str().context("Missing tool response")?;
                bytes += text.len();
                row["result"] = serde_json::from_str(text)?;
            }
            Err(err) => {
                failures += 1;
                row["error"] = json!(format!("{err:#}"));
            }
        }
        rows.push(row);
        if rows.len() < calls.len() {
            stop_reason = if crate::progress::next_batch_step().is_err() {
                Some("cancelled")
            } else if failures != 0 && args["stop_on_error"] != false {
                Some("error")
            } else if bytes >= 16 * 1024 * 1024 {
                Some("response_limit")
            } else {
                None
            };
            if stop_reason.is_some() {
                break;
            }
        }
    }
    let mut report = json!({"completed":rows.len(),"skipped":calls.len()-rows.len(),"failures":failures,"stop_reason":stop_reason});
    let partial = failures > 0 || rows.len() < calls.len();
    report["results"] = Value::Array(rows);
    let mut content = text_content(&report)?;
    if partial {
        content["isError"] = Value::Bool(true)
    }
    if !images.is_empty() {
        content["images"] = Value::Array(images)
    }
    Ok(content)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preflight_and_partial_execution() -> Result<()> {
        let root = tempfile::tempdir()?;
        let project = root.path().join("new");
        let create = json!({"name":"create_project","arguments":{"destination":project}});
        let check = json!({"name":"inspect_project","arguments":{"project":project}});
        let run = |calls: Value, stop: bool| {
            respond(&json!({"id":1,"method":"tools/call","params":{"name":"batch","arguments":{"calls":calls,"stop_on_error":stop}}})).unwrap()["result"].clone()
        };
        for bad in [
            json!({"name":"batch"}),
            json!({"name":"no_such_tool"}),
            json!({"name":"inspect_project","arguments":{"project":false}}),
        ] {
            assert_eq!(run(json!([create, bad]), true)["isError"], true);
            assert!(!project.exists());
        }
        let failed = run(json!([create, create, check]), true);
        assert_eq!(failed["isError"], true);
        assert_eq!(failed["structuredContent"]["completed"], 2);
        assert_eq!(failed["structuredContent"]["skipped"], 1);
        assert_eq!(failed["structuredContent"]["stop_reason"], "error");
        let continued = run(json!([create, check]), false);
        assert_eq!(continued["structuredContent"]["failures"], 1);
        assert_eq!(
            continued["structuredContent"]["results"][1]["result"]["items"],
            json!([])
        );
        Ok(())
    }

    #[test]
    fn optional_list_paging_preserves_legacy_results() -> Result<()> {
        let rows = [2, 3, 4];
        assert_eq!(list_rows(&json!({}), "rows", &rows)?, json!({"rows":rows}));
        assert_eq!(
            list_rows(&json!({"limit":1,"offset":1}), "rows", &rows)?,
            json!({"rows":[3],"total":3,"offset":1,"next_offset":2})
        );
        assert_eq!(
            list_rows(&json!({"offset":u64::MAX}), "rows", &rows)?["rows"],
            json!([])
        );
        assert!(list_rows(&json!({"limit":0}), "rows", &rows).is_err());
        Ok(())
    }
}
