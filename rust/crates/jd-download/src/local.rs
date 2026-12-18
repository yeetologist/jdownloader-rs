use crate::monitor;
use http::{HeaderName, HeaderValue, StatusCode};
use jd_form::cancel::CancelToken;
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::Path,
    thread,
    time::{Duration, Instant},
};

const CONNECTIONS: usize = 16;
const MAX_SNAPSHOT: u64 = 16 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(200);
const HEADERS: &str = "Connection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nCross-Origin-Resource-Policy: same-origin\r\n";

pub fn serve(root: &Path, port: u16, token: &CancelToken) -> io::Result<()> {
    serve_bound(root, &bind(port)?, token)
}

pub fn bind(port: u16) -> io::Result<TcpListener> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

pub fn serve_bound(root: &Path, listener: &TcpListener, token: &CancelToken) -> io::Result<()> {
    let host = listener.local_addr()?.to_string();
    writeln!(io::stdout().lock(), "Listening on http://{host}")?;
    let stop = CancelToken::default();
    thread::scope(|scope| {
        let mut workers: Vec<thread::ScopedJoinHandle<'_, ()>> = Vec::new();
        let result = loop {
            if token.is_cancelled() {
                break Ok(());
            }
            match listener.accept() {
                Ok((stream, peer)) => {
                    workers.retain(|worker| !worker.is_finished());
                    if !peer.ip().is_loopback() || workers.len() >= CONNECTIONS {
                        continue;
                    }
                    let worker = thread::Builder::new().spawn_scoped(scope, || {
                        let _ = handle(stream, root, &host, &stop);
                    });
                    match worker {
                        Ok(worker) => workers.push(worker),
                        Err(error) => break Err(error),
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(20));
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::ConnectionAborted
                    ) => {}
                Err(e) => break Err(e),
            }
        };
        stop.cancel();
        result
    })
}

enum Route {
    Status,
    Events,
    Subscribe,
}

fn route(request: &[u8], host: &str) -> Result<Route, StatusCode> {
    let bad = StatusCode::BAD_REQUEST;
    let text = std::str::from_utf8(request).map_err(|_| bad)?;
    let mut lines = text.split("\r\n");
    let mut parts = lines.next().ok_or(bad)?.split(' ');
    if parts.next() != Some("GET") {
        return Err(StatusCode::METHOD_NOT_ALLOWED);
    }
    let path = parts.next().ok_or(bad)?;
    if parts.next() != Some("HTTP/1.1") || parts.next().is_some() {
        return Err(bad);
    }
    let mut found_host = false;
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(bad)?;
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| bad)?;
        let value = value.trim_matches([' ', '\t']);
        HeaderValue::from_bytes(value.as_bytes()).map_err(|_| bad)?;
        match name.as_str() {
            "host" if !found_host && value == host => found_host = true,
            "host" | "transfer-encoding" | "upgrade" => return Err(bad),
            "content-length" if value != "0" => return Err(bad),
            "origin" | "referer" => return Err(StatusCode::FORBIDDEN),
            name if name.starts_with("sec-fetch-") => return Err(StatusCode::FORBIDDEN),
            _ => {}
        }
    }
    if !found_host {
        return Err(bad);
    }
    match path {
        "/status" => Ok(Route::Status),
        "/events" => Ok(Route::Events),
        "/subscribe" => Ok(Route::Subscribe),
        _ => Err(StatusCode::NOT_FOUND),
    }
}

fn request(stream: &mut TcpStream, host: &str, stop: &CancelToken) -> Result<Route, StatusCode> {
    let start = Instant::now();
    let mut bytes = [0; 8192];
    let mut used = 0;
    while !stop.is_cancelled() && start.elapsed() < TIMEOUT {
        let previous = used;
        match stream.read(&mut bytes[used..]) {
            Ok(0) => return Err(StatusCode::BAD_REQUEST),
            Ok(n) => used += n,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(_) => return Err(StatusCode::BAD_REQUEST),
        }
        if bytes[previous.saturating_sub(3)..used]
            .windows(4)
            .any(|w| w == b"\r\n\r\n")
        {
            let header = bytes[..used]
                .strip_suffix(b"\r\n\r\n")
                .ok_or(StatusCode::BAD_REQUEST)?;
            return route(header, host);
        }
        if used == bytes.len() {
            return Err(StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE);
        }
    }
    Err(StatusCode::REQUEST_TIMEOUT)
}

fn monitor_row(line: &str) -> bool {
    fn number(field: &str) -> bool {
        !field.is_empty() && field.bytes().all(|b| b.is_ascii_digit())
    }
    let mut fields = line.split(' ');
    matches!(fields.next(), Some(id) if number(id))
        && matches!(
            fields.next(),
            Some("Queued" | "Running" | "Paused" | "Cancelled" | "Completed" | "Failed")
        )
        && fields
            .next()
            .and_then(|n| n.split_once('/'))
            .is_some_and(|(done, total)| number(done) && (total == "--" || number(total)))
        && fields.next() == Some("bytes")
        && fields
            .next()
            .and_then(|s| s.strip_prefix('('))
            .is_some_and(number)
        && fields.next() == Some("B/s,")
        && fields.next() == Some("ETA")
        && fields
            .next()
            .and_then(|s| s.strip_suffix(')'))
            .is_some_and(|eta| eta == "--" || eta.strip_suffix('s').is_some_and(number))
        && fields.next().is_none()
}

fn snapshot(root: &Path, route: &Route) -> io::Result<String> {
    match root.join("queue.snapshot").symlink_metadata() {
        Ok(meta) if meta.is_file() && meta.len() <= MAX_SNAPSHOT => {}
        Ok(_) => return Err(io::ErrorKind::InvalidData.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        Err(e) => return Err(e),
    }
    let text = match route {
        Route::Status => monitor::status(root)?,
        Route::Events | Route::Subscribe => monitor::events(root)?,
    };
    if !text.lines().all(monitor_row) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(text)
}

fn handle(mut stream: TcpStream, root: &Path, host: &str, stop: &CancelToken) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(POLL))?;
    stream.set_write_timeout(Some(POLL))?;
    let response = request(&mut stream, host, stop).and_then(|route| {
        let body = snapshot(root, &route).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        Ok((route, body))
    });
    let (status, body) = match response {
        Ok((Route::Subscribe, history)) => return subscribe(stream, root, history, stop),
        Ok((_, body)) => (StatusCode::OK, body),
        Err(status) => (status, String::new()),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\n{HEADERS}Content-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )?;
    send(&mut stream, body.as_bytes(), stop)
}

fn send(stream: &mut TcpStream, mut bytes: &[u8], stop: &CancelToken) -> io::Result<()> {
    let start = Instant::now();
    while !bytes.is_empty() && !stop.is_cancelled() {
        if start.elapsed() >= TIMEOUT {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let n = stream.write(bytes)?;
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        bytes = &bytes[n..];
    }
    Ok(())
}

fn subscribe(
    mut stream: TcpStream,
    root: &Path,
    mut history: String,
    stop: &CancelToken,
) -> io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 200 OK\r\n{HEADERS}Content-Type: text/event-stream\r\n\r\n"
    )?;
    let mut previous = String::new();
    let mut sent = Instant::now();
    loop {
        if previous != history {
            let old: Vec<_> = previous.lines().collect();
            let new: Vec<_> = history.lines().collect();
            let overlap = (0..=old.len().min(new.len()))
                .rev()
                .find(|&n| old.ends_with(&new[..n]))
                .unwrap_or_default();
            let mut batch = Vec::new();
            for row in &new[overlap..] {
                write!(batch, "data: {row}\n\n")?;
            }
            send(&mut stream, &batch, stop)?;
            previous = history;
            sent = Instant::now();
        } else if sent.elapsed() >= TIMEOUT {
            stream.write_all(b": keep-alive\n\n")?;
            sent = Instant::now();
        }
        thread::sleep(POLL);
        if stop.is_cancelled() {
            break;
        }
        history = snapshot(root, &Route::Events)?;
    }
    Ok(())
}
