//! A small dev server for web builds: static files plus the `/__keel/*`
//! endpoints the page shell posts reports and logs to.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::Sender;

use keel_core::{Code, Diagnostic};

use crate::args::ServeArgs;
use crate::{Coded, Output};

/// Something the page sent back.
#[derive(Debug)]
pub enum PageEvent {
    Log(String),
    Screenshot(Vec<u8>),
    /// `{"report": ..., "page": ...}` from the shell.
    Report(String),
}

pub fn command(args: &ServeArgs) -> Result<Output, Diagnostic> {
    if !args.dir.join("index.html").is_file() {
        return Err(Diagnostic::new(
            Code::READ_FAILED,
            format!(
                "{} has no index.html; run `keel web build` first",
                args.dir.display()
            ),
        ));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let addr = start(&args.dir, args.port, tx)?;
    eprintln!(
        "serving {} on http://{addr}/ (Ctrl+C to stop)",
        args.dir.display()
    );
    for event in rx {
        match event {
            PageEvent::Log(line) => eprintln!("page {line}"),
            PageEvent::Report(json) => eprintln!("page report {json}"),
            PageEvent::Screenshot(png) => eprintln!("page screenshot ({} bytes)", png.len()),
        }
    }
    unreachable!("the server thread never drops its sender")
}

/// Serves `dir` on 127.0.0.1:`port` (0 picks a free port) in a background
/// thread and forwards what the page posts to `events`.
pub fn start(dir: &Path, port: u16, events: Sender<PageEvent>) -> Result<SocketAddr, Diagnostic> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|err| format!("could not listen on port {port}: {err}"))
        .code(Code::BROWSER_FAILED)?;
    let addr = listener.local_addr().code(Code::BROWSER_FAILED)?;
    let dir = dir.to_path_buf();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let dir = dir.clone();
            let events = events.clone();
            std::thread::spawn(move || {
                // Browsers drop connections they no longer need; that is
                // not worth reporting.
                if let Err(err) = handle(stream, &dir, &events)
                    && !matches!(
                        err.kind(),
                        std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset
                    )
                {
                    eprintln!("server: {err}");
                }
            });
        }
    });
    Ok(addr)
}

fn handle(stream: TcpStream, dir: &Path, events: &Sender<PageEvent>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let mut parts = request_line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or("/"));

    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            content_length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; content_length];
    reader.read_exact(&mut body)?;

    let path = target.split(['?', '#']).next().unwrap_or("/");
    let mut stream = stream;
    match (method, path) {
        ("POST", "/__keel/log") => {
            let _ = events.send(PageEvent::Log(String::from_utf8_lossy(&body).into_owned()));
            respond(&mut stream, "204 No Content", "text/plain", b"")
        }
        ("POST", "/__keel/screenshot") => {
            let _ = events.send(PageEvent::Screenshot(body));
            respond(&mut stream, "204 No Content", "text/plain", b"")
        }
        ("POST", "/__keel/report") => {
            let _ = events.send(PageEvent::Report(
                String::from_utf8_lossy(&body).into_owned(),
            ));
            respond(&mut stream, "204 No Content", "text/plain", b"")
        }
        ("GET" | "HEAD", _) => {
            match resolve(dir, path).and_then(|p| std::fs::read(&p).ok().map(|d| (p, d))) {
                Some((file, data)) => {
                    let body = if method == "HEAD" { &[][..] } else { &data };
                    respond(&mut stream, "200 OK", content_type(&file), body)
                }
                None => respond(&mut stream, "404 Not Found", "text/plain", b"not found"),
            }
        }
        _ => respond(&mut stream, "405 Method Not Allowed", "text/plain", b""),
    }
}

/// Maps a URL path to a file inside `dir`, refusing anything that escapes it.
fn resolve(dir: &Path, url_path: &str) -> Option<PathBuf> {
    let relative = url_path.trim_start_matches('/');
    let relative = if relative.is_empty() || relative.ends_with('/') {
        format!("{relative}index.html")
    } else {
        relative.to_string()
    };
    let relative = Path::new(&relative);
    if relative
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        return None;
    }
    let path = dir.join(relative);
    path.is_file().then_some(path)
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        // Needed for WebAssembly.instantiateStreaming.
        Some("wasm") => "application/wasm",
        Some("json") => "application/json",
        Some("png") => "image/png",
        Some("css") => "text/css",
        _ => "application/octet-stream",
    }
}

fn respond(stream: &mut TcpStream, status: &str, kind: &str, body: &[u8]) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside_the_build() {
        let dir = std::env::temp_dir().join(format!("keel-serve-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("index.html"), "x").unwrap();
        std::fs::write(dir.join("sub/a.wasm"), "x").unwrap();

        assert_eq!(resolve(&dir, "/"), Some(dir.join("index.html")));
        assert_eq!(resolve(&dir, "/sub/a.wasm"), Some(dir.join("sub/a.wasm")));
        assert_eq!(resolve(&dir, "/../etc/passwd"), None);
        assert_eq!(resolve(&dir, "/sub/../index.html"), None);
        assert_eq!(resolve(&dir, "/missing.js"), None);
        assert_eq!(content_type(Path::new("a.wasm")), "application/wasm");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn serves_files_and_collects_posts() {
        let dir = std::env::temp_dir().join(format!("keel-serve-http-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("index.html"), "hello").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let addr = start(&dir, 0, tx).unwrap();

        let request = |raw: &str| {
            let mut s = TcpStream::connect(addr).unwrap();
            s.write_all(raw.as_bytes()).unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            out
        };
        let get = request("GET /?frames=1 HTTP/1.1\r\nHost: x\r\n\r\n");
        assert!(get.starts_with("HTTP/1.1 200 OK"), "{get}");
        assert!(get.ends_with("\r\n\r\nhello"));
        let post = request("POST /__keel/log HTTP/1.1\r\nContent-Length: 2\r\n\r\nhi");
        assert!(post.starts_with("HTTP/1.1 204"));
        match rx.recv().unwrap() {
            PageEvent::Log(line) => assert_eq!(line, "hi"),
            other => panic!("{other:?}"),
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
