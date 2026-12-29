use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use tiny_http::{Header, Method, Request, Response, Server};
use uuid::Uuid;

const MAX_BODY: u64 = 65_536;
const ACTIVE_CALLS: usize = 4;

pub struct LocalServer {
    server: Arc<Server>,
    address: SocketAddr,
    token: String,
    stopping: Arc<AtomicBool>,
    desktop: crate::mcp::desktop::Connection,
    requests: crate::mcp::Requests,
}

impl LocalServer {
    #[cfg(test)]
    pub fn start() -> Result<Self> {
        Self::start_with_desktop(async_channel::bounded(1).0)
    }

    pub fn start_with_desktop(desktop: crate::mcp::desktop::Connection) -> Result<Self> {
        let socket = TcpListener::bind(("127.0.0.1", 0)).context("Binding local MCP")?;
        let address = socket.local_addr()?;
        let server = Arc::new(
            Server::from_listener(socket, None)
                .map_err(|error| anyhow::anyhow!("Starting local MCP: {error}"))?,
        );
        let token = Uuid::new_v4().to_string();
        let authorization = format!("Bearer {token}");
        let stopping = Arc::new(AtomicBool::new(false));
        let write_lock = Arc::new(Mutex::new(()));
        let (send, receive) = mpsc::sync_channel::<Request>(16);
        let receive = Arc::new(Mutex::new(receive));
        let requests = crate::mcp::Requests::default();
        // Keep one worker available for cancellation even when all writes queue.
        for worker_id in 0..=ACTIVE_CALLS {
            let worker_requests = requests.clone();
            let worker_stopping = stopping.clone();
            let worker_auth = authorization.clone();
            let worker_rx = receive.clone();
            let worker_write = write_lock.clone();
            let connection = desktop.clone();
            thread::Builder::new()
                .name(format!("mcp-worker-{worker_id}"))
                .spawn(move || {
                    crate::mcp::desktop::bind(connection);
                    loop {
                        let request = {
                            let Ok(rx) = worker_rx.lock() else { break };
                            rx.recv()
                        };
                        let Ok(request) = request else { break };
                        if worker_stopping.load(Ordering::Acquire) {
                            break;
                        }
                        handle(
                            request,
                            address.port(),
                            &worker_auth,
                            &worker_stopping,
                            &worker_write,
                            &worker_requests,
                        );
                    }
                })?;
        }
        let incoming = Arc::downgrade(&server);
        let listener_stopping = stopping.clone();
        thread::Builder::new()
            .name("mcp-listener".into())
            .spawn(move || {
                while !listener_stopping.load(Ordering::Acquire) {
                    let Some(server) = incoming.upgrade() else {
                        break;
                    };
                    let received = server.recv_timeout(Duration::from_millis(100));
                    drop(server);
                    let Ok(request) = received else { break };
                    let Some(request) = request else { continue };
                    match send.try_send(request) {
                        Ok(()) => {}
                        Err(mpsc::TrySendError::Full(request)) => {
                            let _ = request.respond(Response::empty(503));
                        }
                        Err(mpsc::TrySendError::Disconnected(_)) => break,
                    }
                }
            })?;
        Ok(Self {
            server,
            address,
            token,
            stopping,
            desktop,
            requests,
        })
    }

    pub fn endpoint(&self) -> String {
        format!("http://{}/mcp", self.address)
    }

    pub fn token(&self) -> &str {
        &self.token
    }
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        self.requests.stop();
        self.desktop.close();
        self.server.unblock();
    }
}

fn single_header<'a>(request: &'a Request, field: &'static str) -> Option<&'a str> {
    let mut values = request
        .headers()
        .iter()
        .filter(|header| header.field.equiv(field));
    let first = values.next()?;
    values.next().is_none().then(|| first.value.as_str())
}

fn acquire_write<'a>(
    write_lock: &'a Mutex<()>,
    stopping: &AtomicBool,
) -> Option<std::sync::MutexGuard<'a, ()>> {
    let guard = write_lock.lock().unwrap_or_else(|e| e.into_inner());
    // Shutdown may have started while another request held the write lock.
    (!stopping.load(Ordering::Acquire)).then_some(guard)
}

// tiny_http buffers small response bodies. Flush each SSE chunk immediately.
fn event(writer: &mut impl Write, message: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(message)?;
    write!(writer, "{:x}\r\ndata: ", body.len() + 8)?;
    writer.write_all(&body)?;
    writer.write_all(b"\n\n\r\n")?;
    writer.flush()
}

fn handle(
    mut request: Request,
    port: u16,
    authorization: &str,
    stopping: &AtomicBool,
    write_lock: &Mutex<()>,
    requests: &crate::mcp::Requests,
) {
    let host = single_header(&request, "Host");
    if request
        .headers()
        .iter()
        .any(|header| header.field.equiv("Origin"))
        || (host != Some(&format!("127.0.0.1:{port}"))
            && host != Some(&format!("localhost:{port}")))
    {
        let _ = request.respond(Response::empty(403));
        return;
    }
    if request.url() != "/mcp" {
        let _ = request.respond(Response::empty(404));
        return;
    }
    if single_header(&request, "Authorization") != Some(authorization) {
        let challenge = Header::from_bytes("WWW-Authenticate", "Bearer").unwrap();
        let _ = request.respond(Response::empty(401).with_header(challenge));
        return;
    }
    if request.method() != &Method::Post {
        let _ = request.respond(Response::empty(405));
        return;
    }
    let mut body = Vec::new();
    if request
        .as_reader()
        .take(MAX_BODY + 1)
        .read_to_end(&mut body)
        .is_err()
        || body.len() as u64 > MAX_BODY
    {
        let _ = request.respond(Response::empty(413));
        return;
    }
    if stopping.load(Ordering::Acquire) {
        let _ = request.respond(Response::empty(503));
        return;
    }
    let reply = match serde_json::from_slice::<Value>(&body) {
        Ok(value) => match requests.register(&value, ACTIVE_CALLS) {
            Err(reply) => Some(reply),
            Ok(None) => crate::mcp::respond(&value),
            Ok(Some(pending)) => {
                let _guard = if crate::mcp::is_read_only_request(&value) {
                    None
                } else {
                    let Some(guard) = acquire_write(write_lock, stopping) else {
                        let _ = request.respond(Response::empty(503));
                        return;
                    };
                    Some(guard)
                };
                if stopping.load(Ordering::Acquire) {
                    let _ = request.respond(Response::empty(503));
                    return;
                }
                if crate::mcp::progress_token(&value).is_some()
                    && single_header(&request, "Accept").is_some_and(|s| {
                        s.split(',')
                            .any(|v| v.trim().eq_ignore_ascii_case("text/event-stream"))
                    })
                {
                    let mut writer = request.into_writer();
                    if writer.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nCache-Control: no-cache\r\n\r\n").is_err() {
                        return;
                    }
                    let reply =
                        pending.run(&value, Some(|message: &Value| event(&mut writer, message)));
                    drop(_guard);
                    if event(&mut writer, &reply).is_ok() {
                        let _ = writer.write_all(b"0\r\n\r\n").and_then(|_| writer.flush());
                    }
                    return;
                }
                Some(pending.run(&value, None::<fn(&Value) -> io::Result<()>>))
            }
        },
        Err(_) => {
            Some(json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}))
        }
    };
    if let Some(reply) = reply {
        let mime = Header::from_bytes("Content-Type", "application/json").unwrap();
        let _ = request.respond(Response::from_string(reply.to_string()).with_header(mime));
    } else {
        let _ = request.respond(Response::empty(202));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpStream, time::Duration};

    fn request(server: &LocalServer, headers: &[(&str, &str)], body: &str) -> Result<String> {
        let mut socket = TcpStream::connect(server.address)?;
        socket.set_read_timeout(Some(Duration::from_secs(5)))?;
        write!(
            socket,
            "POST /mcp HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: {}\r\n",
            server.address,
            body.len()
        )?;
        for (name, value) in headers {
            write!(socket, "{name}: {value}\r\n")?;
        }
        write!(socket, "\r\n{body}")?;
        let mut response = String::new();
        socket.read_to_string(&mut response)?;
        Ok(response)
    }

    #[test]
    fn queued_writer_is_rejected_after_shutdown() {
        let write_lock = Mutex::new(());
        let stopping = AtomicBool::new(false);
        let active = acquire_write(&write_lock, &stopping).unwrap();
        let ready = std::sync::Barrier::new(2);
        thread::scope(|scope| {
            let queued = scope.spawn(|| {
                assert!(!stopping.load(Ordering::Acquire));
                ready.wait();
                acquire_write(&write_lock, &stopping).is_some()
            });
            ready.wait();
            stopping.store(true, Ordering::Release);
            drop(active);
            assert!(!queued.join().unwrap());
        });
    }

    #[test]
    fn live_catalog_is_scoped_to_its_window() -> Result<()> {
        let (send, receive) = async_channel::bounded(1);
        let server = LocalServer::start_with_desktop(send)?;
        let authorization = format!("Bearer {}", server.token());
        let auth = [("Authorization", authorization.as_str())];
        let list = r#"{"jsonrpc":"2.0","method":"tools/list","id":1}"#;
        let catalog = request(&server, &auth, list)?;
        assert!(catalog.contains("\"control_desktop\""));
        assert!(catalog.contains("\"desktop_state\""));
        assert!(catalog.contains("\"preview_desktop\""));
        let invalid = r#"{"jsonrpc":"2.0","method":"tools/call","id":2,"params":{"name":"control_desktop","arguments":{"action":"undo"}}}"#;
        assert!(request(&server, &auth, invalid)?.contains("expected_revision"));
        assert!(receive.is_empty());
        drop(server);
        assert!(receive.is_closed());
        Ok(())
    }

    #[test]
    fn sse_progress_is_opt_in_and_finishes_with_a_response() -> Result<()> {
        let server = LocalServer::start()?;
        let auth = format!("Bearer {}", server.token());
        let body = r#"{"id":"test","method":"tools/call","params":{"name":"get_diagnostics","arguments":{},"_meta":{"progressToken":0}}}"#;
        let json = request(&server, &[("Authorization", &auth)], body)?;
        assert!(json.contains("application/json"));
        assert!(!json.contains("notifications/progress"));
        let reply = request(
            &server,
            &[
                ("Authorization", &auth),
                ("Accept", "application/json, text/event-stream"),
            ],
            body,
        )?;
        assert!(reply.contains("text/event-stream"));
        let mut body = reply.split_once("\r\n\r\n").unwrap().1;
        let mut events = Vec::new();
        while body != "0\r\n\r\n" {
            let (length, chunk) = body.split_once("\r\n").unwrap();
            let (event, rest) = chunk.split_at(usize::from_str_radix(length, 16)?);
            events.push(serde_json::from_str::<Value>(
                event.strip_prefix("data: ").unwrap(),
            )?);
            body = rest.strip_prefix("\r\n").unwrap();
        }
        assert_eq!(events[0]["method"], "notifications/progress");
        assert_eq!(events[0]["params"]["progressToken"], 0);
        let result = events.last().unwrap();
        assert_eq!(result["id"], "test");
        assert_ne!(result["result"]["isError"], true);
        Ok(())
    }

    #[test]
    fn authenticated_loopback_transport() -> Result<()> {
        let server = LocalServer::start()?;
        assert!(server.address.ip().is_loopback());
        assert_eq!(server.endpoint(), format!("http://{}/mcp", server.address));
        let authorization = format!("Bearer {}", server.token());
        let auth = [("Authorization", authorization.as_str())];
        let list = r#"{"jsonrpc":"2.0","method":"tools/list","id":1}"#;
        assert!(request(&server, &[], list)?.starts_with("HTTP/1.1 401"));
        assert!(
            request(&server, &[("Authorization", "Bearer invalid")], list)?
                .starts_with("HTTP/1.1 401")
        );
        assert!(
            request(&server, &[auth[0], ("Origin", "http://localhost")], list)?
                .starts_with("HTTP/1.1 403")
        );
        assert!(
            request(&server, &[auth[0], ("Host", "example.invalid")], list)?
                .starts_with("HTTP/1.1 403")
        );
        let reply = request(&server, &auth, list)?;
        assert!(reply.starts_with("HTTP/1.1 200"));
        assert!(reply.contains("\"tools\""));
        assert!(
            request(
                &server,
                &auth,
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
            )?
            .starts_with("HTTP/1.1 202")
        );

        let address = server.address;
        let mut incomplete = TcpStream::connect(address)?;
        write!(
            incomplete,
            "POST /mcp HTTP/1.1\r\nHost: {address}\r\nAuthorization: {authorization}\r\nContent-Length: 4096\r\n\r\n"
        )?;
        drop(server);
        for _ in 0..20 {
            if TcpStream::connect_timeout(&address, Duration::from_millis(50)).is_err() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(20));
        }
        anyhow::bail!("Stopped endpoint is still accepting connections")
    }
}
