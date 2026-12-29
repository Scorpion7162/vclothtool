use super::*;
use crate::progress::{self, Cancellation};
use std::{
    collections::HashMap,
    io::{self, BufRead, Write},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

pub(crate) fn is_read_only_request(request: &Value) -> bool {
    match request["method"].as_str() {
        Some(
            "initialize"
            | "notifications/initialized"
            | "notifications/cancelled"
            | "tools/list"
            | "ping",
        ) => true,
        Some("tools/call") => request["params"]["name"]
            .as_str()
            .and_then(|name| lookup(name).ok())
            .is_some_and(|(definition, _)| definition["annotations"]["readOnlyHint"] == true),
        _ => false,
    }
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn tool_result(mut content: Value) -> Value {
    let mut result = json!({});
    if let Some(text) = content["text"].as_str()
        && text.len() <= 256 * 1024
        && let Ok(value @ Value::Object(_)) = serde_json::from_str(text)
    {
        result["structuredContent"] = value;
    }
    if let Some(failed) = content
        .as_object_mut()
        .and_then(|obj| obj.remove("isError"))
    {
        result["isError"] = failed;
    }
    let images = content.as_object_mut().and_then(|obj| obj.remove("images"));
    let mut blocks = vec![content];
    if let Some(Value::Array(images)) = images {
        blocks.extend(images);
    }
    result["content"] = Value::Array(blocks);
    result
}

pub(crate) fn respond(request: &Value) -> Option<Value> {
    let id = &request["id"];
    if !request["method"].is_string()
        || request.get("jsonrpc").is_some_and(|v| v != "2.0")
        || request
            .get("id")
            .is_some_and(|id| !(id.is_string() || id.is_i64() || id.is_u64()))
    {
        return Some(error(&Value::Null, -32600, "Invalid Request"));
    }
    request.get("id")?;
    let params = &request["params"];
    let result = match request["method"].as_str() {
        Some("initialize") => {
            let version = params["protocolVersion"]
                .as_str()
                .filter(|v| {
                    matches!(
                        *v,
                        "2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25"
                    )
                })
                .unwrap_or("2025-11-25");
            json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"vclothtool","version":env!("CARGO_PKG_VERSION")}})
        }
        Some("ping") => json!({}),
        Some("tools/list") => {
            if params.get("cursor").is_some() {
                return Some(error(id, -32602, "Unknown tools cursor"));
            }
            catalog().clone()
        }
        Some("tools/call") => match call(params) {
            Ok(content) => tool_result(content),
            Err(e) => {
                let message = format!("{e:#}");
                json!({"isError":true,"content":[{"type":"text","text":message}],
                    "structuredContent":{"error":message,"tool":params["name"].as_str()}})
            }
        },
        _ => return Some(error(id, -32601, "Method not found")),
    };
    let mut response = json!({"jsonrpc":"2.0","id":id});
    response["result"] = result;
    Some(response)
}

// A token belongs to one transport instance. Register before queuing so a
// cancellation arriving behind a slow write can also stop a waiting request.
#[derive(Default, Clone)]
pub(crate) struct Requests(Arc<Mutex<HashMap<Value, Cancellation>>>);

pub(crate) struct Pending {
    requests: Requests,
    id: Value,
    cancel: Cancellation,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.requests.0.lock().unwrap().remove(&self.id);
    }
}

impl Requests {
    pub(crate) fn register(
        &self,
        request: &Value,
        max_active: usize,
    ) -> std::result::Result<Option<Pending>, Value> {
        let mut active = self.0.lock().unwrap();
        if request.get("id").is_none()
            && request["method"] == "notifications/cancelled"
            && request.get("jsonrpc").is_none_or(|v| v == "2.0")
            && let Some(token) = active.get(&request["params"]["requestId"])
        {
            token.cancel();
        }
        let id = &request["id"];
        if request["method"] != "tools/call" || !(id.is_string() || id.is_i64() || id.is_u64()) {
            return Ok(None);
        }
        if active.len() >= max_active {
            return Err(error(
                id,
                -32000,
                "Server busy. Retry after an active call finishes.",
            ));
        }
        if active.contains_key(id) {
            return Err(error(id, -32600, "Request ID already in use"));
        }
        let cancel = Cancellation::default();
        active.insert(id.clone(), cancel.clone());
        Ok(Some(Pending {
            requests: self.clone(),
            id: id.clone(),
            cancel,
        }))
    }

    pub(crate) fn stop(&self) {
        for token in self.0.lock().unwrap().values() {
            token.cancel();
        }
    }
}

pub(crate) fn progress_token(request: &Value) -> Option<&Value> {
    request["params"]["_meta"]
        .get("progressToken")
        .filter(|v| v.is_string() || v.is_number())
}

impl Pending {
    pub(crate) fn run(
        self,
        request: &Value,
        notify: Option<impl FnMut(&Value) -> io::Result<()> + Send>,
    ) -> Value {
        let run =
            || progress::with_cancellation(Some(self.cancel.clone()), || respond(request).unwrap());
        let (Some(token), Some(mut notify)) = (progress_token(request), notify) else {
            return run();
        };
        let status = progress::Progress::default();
        let observer = status.clone();
        let name = request["params"]["name"].as_str().unwrap_or("tool");
        *status.lock().unwrap() = name.to_owned();
        thread::scope(|scope| {
            let (done, wait) = mpsc::channel::<()>();
            let mut send = move |count: u64, message: &str| {
                notify(&json!({"jsonrpc":"2.0","method":"notifications/progress",
                "params":{"progressToken":token,"progress":count,"message":message}}))
            };
            let _ = send(0, name);
            scope.spawn(move || {
                let mut last = name.to_owned();
                let mut count = 0;
                while let Err(mpsc::RecvTimeoutError::Timeout) =
                    wait.recv_timeout(Duration::from_millis(200))
                {
                    let message = observer.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    if last != message {
                        count += 1;
                        if send(count, &message).is_err() {
                            break;
                        }
                        last = message;
                    }
                }
            });
            let result = progress::with_progress(status, run);
            drop(done);
            result
        })
    }
}

fn write_message(message: &Value) -> io::Result<()> {
    let mut output = io::stdout().lock();
    serde_json::to_writer(&mut output, message)?;
    writeln!(output)?;
    output.flush()
}

pub fn serve() -> Result<()> {
    // Preserve pipelined request order. Only the reader processes cancellation.
    let (send, receive) = mpsc::sync_channel(32);
    let worker = thread::Builder::new()
        .name("mcp-stdio".into())
        .spawn(move || -> Result<()> {
            for message in receive {
                let reply = match message {
                    Ok((request, Some(pending))) => {
                        Some(Pending::run(pending, &request, Some(write_message)))
                    }
                    Ok((request, None)) => respond(&request),
                    Err(reply) => Some(reply),
                };
                if let Some(reply) = reply {
                    write_message(&reply)?
                }
            }
            Ok(())
        })?;
    let requests = Requests::default();
    for line in io::stdin().lock().split(b'\n') {
        let message = match serde_json::from_slice::<Value>(&line?) {
            Ok(request) => {
                let pending = requests.register(&request, usize::MAX);
                if request.get("id").is_none() && request["method"].is_string() {
                    continue;
                }
                pending.map(|job| (request, job))
            }
            Err(_) => Err(error(&Value::Null, -32700, "Parse error")),
        };
        send.send(message)
            .map_err(|_| anyhow::anyhow!("MCP output closed"))?;
    }
    drop(send);
    worker
        .join()
        .map_err(|_| anyhow::anyhow!("MCP worker stopped"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_cancellation_is_scoped_to_the_listener_and_id() {
        let active = Requests::default();
        let other = Requests::default();
        let request = json!({"id":"x","method":"tools/call","params":{"name":"get_diagnostics"}});
        let pending = active.register(&request, 1).unwrap().unwrap();
        assert!(active.register(&request, 2).is_err());
        let mut cancel = json!({"method":"notifications/cancelled","params":{"requestId":1}});
        active.register(&cancel, 1).unwrap();
        cancel["params"]["requestId"] = json!("x");
        other.register(&cancel, 1).unwrap();
        assert!(!pending.cancel.is_cancelled());
        active.register(&cancel, 1).unwrap();
        let reply = pending.run(&request, None::<fn(&Value) -> io::Result<()>>);
        assert_eq!(reply["result"]["isError"], true);
        assert!(
            reply["result"]["structuredContent"]["error"]
                .as_str()
                .unwrap()
                .contains("Cancelled")
        );
        assert!(Cancellation::current().is_none());
        let next = active.register(&request, 1).unwrap().unwrap();
        assert!(!next.cancel.is_cancelled());
        active.stop();
        assert!(next.cancel.is_cancelled());
    }

    #[test]
    fn protocol_boundaries_and_catalogue_documentation() {
        for invalid in [
            json!([]),
            json!(1),
            json!({"id":[],"method":"ping"}),
            json!({"jsonrpc":"1.0","method":"ping"}),
        ] {
            assert_eq!(respond(&invalid).unwrap()["error"]["code"], -32600);
        }
        assert_eq!(
            respond(&json!({"id":1,"method":"other"})).unwrap()["error"]["code"],
            -32601
        );
        assert_eq!(
            respond(&json!({"id":2,"method":"tools/list","params":{"cursor":"bad"}})).unwrap()["error"]
                ["code"],
            -32602
        );
        let docs = include_str!("../../docs/mcp.md");
        for item in catalog()["tools"]
            .as_array()
            .unwrap()
            .iter()
            .chain(desktop::tools().iter())
        {
            let name = item["name"].as_str().unwrap();
            assert!(
                docs.contains(&format!("`{name}`")),
                "Missing {name} from MCP documentation"
            );
        }
        let text = text_content(&json!({"data":"x".repeat(256*1024)})).unwrap();
        let large = tool_result(text);
        assert!(large.get("structuredContent").is_none());
        assert!(large["content"][0]["text"].as_str().unwrap().len() > 256 * 1024);
    }
}
