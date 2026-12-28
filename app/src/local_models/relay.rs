//! A small door on this PC only, between OpenCode and the models:
//! `/m/<port>/v1/…` goes on to that model's server, `/o/<key>/…` to
//! another program's ([`super::others`]). A model that is not
//! loaded is loaded first, a model that cannot be is answered with the
//! reason in plain words, and the speed is read from the answers.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::{Value, json};

use super::{LOCAL_MODELS, LocalModel, others, server};

/// Longest request head taken.
const HEAD_LIMIT: usize = 64 * 1024;
/// The end of an answer, where its numbers are.
const TAIL: usize = 16 * 1024;

/// The relay's port; it is opened on the first call. 0 when it cannot be.
pub fn port() -> u16 {
    static PORT: OnceLock<u16> = OnceLock::new();
    *PORT.get_or_init(|| {
        let open = || -> std::io::Result<u16> {
            let listener = TcpListener::bind(("127.0.0.1", 0))?;
            let port = listener.local_addr()?.port();
            std::thread::Builder::new().name("local-model-relay".into()).spawn(move || {
                for client in listener.incoming().flatten() {
                    std::thread::spawn(move || serve(client));
                }
            })?;
            Ok(port)
        };
        open().unwrap_or_else(|e| {
            crate::diagnostics::log(&format!("local model relay: {e}"));
            0
        })
    })
}

fn serve(mut client: TcpStream) {
    let Some((head, rest)) = read_head(&mut client) else { return };
    let (to, head) = match route(&head) {
        Ok(found) => found,
        Err((status, why)) => return refuse(&mut client, status, why),
    };
    // 400 and not 503: OpenCode and Bhippi would try a 503 again and again.
    let upstream = match &to {
        To::Own(model) => server::load(model).and_then(|()| {
            let gone = |_| format!("{} is not answering. Send the message again.", model.name);
            TcpStream::connect(("127.0.0.1", server::port(model))).map_err(gone)
        }),
        To::Other(other) => TcpStream::connect((other.host.as_str(), other.port)).map_err(|_| {
            others::look(other);
            others::not_there(other)
        }),
    };
    let upstream = match upstream {
        Ok(upstream) => upstream,
        Err(why) => return refuse(&mut client, "400 Bad Request", &why),
    };
    if let Err(e) = pass(&mut client, upstream, &to, &head, &rest) {
        crate::diagnostics::log(&format!("local model relay: {e}"));
    }
}

/// The request up to the empty line, and what came after it already.
fn read_head(client: &mut TcpStream) -> Option<(String, Vec<u8>)> {
    client.set_read_timeout(Some(Duration::from_secs(30))).ok()?;
    let mut got = Vec::new();
    let mut buffer = [0; 8 * 1024];
    loop {
        let n = client.read(&mut buffer).ok().filter(|n| *n > 0)?;
        got.extend_from_slice(&buffer[..n]);
        if let Some(at) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = got.split_off(at + 4);
            return Some((String::from_utf8(got).ok()?, rest));
        }
        if got.len() > HEAD_LIMIT {
            return None;
        }
    }
}

/// Where a request goes on to.
enum To {
    Own(&'static LocalModel),
    Other(others::Server),
}

/// Where a request goes, and the request as that server gets it.
fn route(head: &str) -> Result<(To, String), (&'static str, &'static str)> {
    let not_found = ("404 Not Found", "no such model");
    let (line, headers) = head.split_once("\r\n").ok_or(not_found)?;
    let mut words = line.split(' ');
    let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    // A web page in some browser has no business here.
    if headers.lines().any(|h| h.to_ascii_lowercase().starts_with("origin:")) {
        return Err(("403 Forbidden", "not for web pages"));
    }
    let part = |start: &str| path.strip_prefix(start).and_then(|p| p.split_once('/'));
    let (to, path) = if let Some((port, path)) = part("/m/") {
        let model = LOCAL_MODELS.iter().find(|m| m.port.to_string() == port).ok_or(not_found)?;
        (To::Own(model), format!("/{path}"))
    } else {
        let (key, path) = part("/o/").ok_or(not_found)?;
        let other = others::find(key).ok_or(not_found)?;
        let path = format!("{}/{path}", other.base);
        (To::Other(other), path)
    };
    let mut out = format!("{method} {path} HTTP/1.1\r\n");
    for header in headers.lines().filter(|h| !h.is_empty()) {
        if !header.to_ascii_lowercase().starts_with("connection:") {
            out.push_str(header);
            out.push_str("\r\n");
        }
    }
    // One request on each connection, so the answer ends with it.
    out.push_str("Connection: close\r\n\r\n");
    Ok((to, out))
}

fn refuse(client: &mut TcpStream, status: &str, why: &str) {
    let body = json!({ "error": { "message": why, "type": "invalid_request_error" } }).to_string();
    let _ = write!(
        client,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
}

fn pass(
    client: &mut TcpStream,
    mut server: TcpStream,
    to: &To,
    head: &str,
    rest: &[u8],
) -> std::io::Result<()> {
    server.write_all(head.as_bytes())?;
    server.write_all(rest)?;
    client.set_read_timeout(None)?;
    // The rest of the request; when the client goes away (Stop), the server
    // hears it and stops writing.
    let (mut from, mut on) = (client.try_clone()?, server.try_clone()?);
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut from, &mut on);
        let _ = on.shutdown(Shutdown::Both);
    });
    let mut tail = Vec::new();
    let mut buffer = [0; 16 * 1024];
    let done = loop {
        let n = match server.read(&mut buffer) {
            Ok(0) | Err(_) => break Ok(()),
            Ok(n) => n,
        };
        tail.extend_from_slice(&buffer[..n]);
        if tail.len() > 2 * TAIL {
            tail.drain(..tail.len() - TAIL);
        }
        if let Err(e) = client.write_all(&buffer[..n]) {
            // The user stopped it: nothing went wrong.
            break if e.kind() == std::io::ErrorKind::WriteZero { Err(e) } else { Ok(()) };
        }
    };
    let _ = client.shutdown(Shutdown::Both);
    let _ = server.shutdown(Shutdown::Both);
    if let To::Own(model) = to
        && let Some((reading, writing)) = speeds(&String::from_utf8_lossy(&tail))
    {
        server::note(model, |f| {
            f.reading = reading.or(f.reading);
            f.writing = writing.or(f.writing);
        });
    }
    done
}

/// Tokens a second from the `timings` at the end of an answer: reading (only
/// when enough was read to tell) and writing.
fn speeds(tail: &str) -> Option<(Option<f64>, Option<f64>)> {
    let at = tail.rfind("\"timings\":")? + "\"timings\":".len();
    let timings = serde_json::Deserializer::from_str(&tail[at..]).into_iter::<Value>().next()?;
    let timings = timings.ok()?;
    let speed = |count: &str, speed: &str, least: u64| {
        timings[speed]
            .as_f64()
            .filter(|s| s.is_finite() && *s > 0. && timings[count].as_u64() >= Some(least))
    };
    Some((
        speed("prompt_n", "prompt_per_second", 64),
        speed("predicted_n", "predicted_per_second", 8),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_goes_to_its_model_and_web_pages_do_not_get_in() {
        let head = "POST /m/8080/v1/chat/completions HTTP/1.1\r\nHost: x\r\n\
                    Connection: keep-alive\r\nContent-Length: 2\r\n\r\n";
        let (to, out) = route(head).unwrap();
        assert!(matches!(to, To::Own(m) if m.id == "qwen4"));
        assert_eq!(
            out,
            "POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nContent-Length: 2\r\n\
             Connection: close\r\n\r\n"
        );
        let (to, out) = route("GET /o/ollama/models HTTP/1.1\r\n\r\n").unwrap();
        assert!(matches!(to, To::Other(o) if o.port == 11434));
        assert!(out.starts_with("GET /v1/models HTTP/1.1\r\n"));
        let status = |head: &str| route(head).err().map(|e| e.0);
        assert_eq!(status("GET /m/22/v1 HTTP/1.1\r\n\r\n"), Some("404 Not Found"));
        assert_eq!(status("GET / HTTP/1.1\r\n\r\n"), Some("404 Not Found"));
        let page = "POST /m/8080/v1 HTTP/1.1\r\nOrigin: https://x.example\r\n\r\n";
        assert_eq!(status(page), Some("403 Forbidden"));
    }

    #[test]
    fn speeds_come_from_the_end_of_an_answer() {
        let tail = "data: {\"choices\":[],\"timings\":{\"prompt_n\":1537,\
                    \"prompt_per_second\":70.6,\"predicted_n\":100,\
                    \"predicted_per_second\":2.5}}\n\ndata: [DONE]\n\n";
        assert_eq!(speeds(tail), Some((Some(70.6), Some(2.5))));
        let short = "\"timings\":{\"prompt_n\":18,\"prompt_per_second\":7.4,\
                     \"predicted_n\":100,\"predicted_per_second\":2.7}";
        assert_eq!(speeds(short), Some((None, Some(2.7))), "18 tokens tell nothing");
        assert_eq!(speeds("data: [DONE]"), None);
    }
}
