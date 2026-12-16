use jd_download::{
    catalog::State,
    checkpoint::JobId,
    local::serve,
    monitor::{self, Monitor},
};
use jd_form::cancel::CancelToken;
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::Path,
    thread,
    time::{Duration, Instant},
};
use tempfile::tempdir;

const LIMIT: Duration = Duration::from_secs(5);

struct Stop(CancelToken);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

fn run(test: impl FnOnce(&Path, SocketAddr, &CancelToken) -> io::Result<()>) -> io::Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let addr = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?;
    let token = CancelToken::default();
    thread::scope(|scope| {
        let server = scope.spawn(|| serve(root, addr.port(), &token));
        let stop = Stop(token.clone());
        let start = Instant::now();
        while TcpStream::connect(addr).is_err() {
            if server.is_finished() || start.elapsed() > LIMIT {
                return Err(io::ErrorKind::TimedOut.into());
            }
            thread::sleep(Duration::from_millis(10));
        }
        test(root, addr, &token)?;
        drop(stop);
        server
            .join()
            .map_err(|_| io::Error::other("server thread failed"))?
    })
}

fn send(addr: SocketAddr, request: &str) -> io::Result<TcpStream> {
    let mut stream = TcpStream::connect(addr)?;
    stream.set_read_timeout(Some(LIMIT))?;
    stream.set_write_timeout(Some(LIMIT))?;
    stream.write_all(request.as_bytes())?;
    Ok(stream)
}

fn response(addr: SocketAddr, request: &str) -> io::Result<String> {
    let mut reply = String::new();
    send(addr, request)?.read_to_string(&mut reply)?;
    Ok(reply)
}

fn get(addr: SocketAddr, path: &str) -> String {
    format!("GET /{path} HTTP/1.1\r\nhOsT: {addr}\r\n\r\n")
}

#[test]
fn snapshots_are_read_only_and_match_monitor() -> io::Result<()> {
    run(|root, addr, _| {
        let empty = response(addr, &get(addr, "status"))?;
        assert!(empty.starts_with("HTTP/1.1 200 OK"));
        assert!(empty.ends_with("Content-Length: 0\r\n\r\n"));
        assert_eq!(fs::read_dir(root)?.count(), 0);
        let writer = Monitor::open(root)?;
        writer.update(JobId(42), State::Queued, 0, None)?;
        writer.update(JobId(42), State::Completed, 32, Some(32))?;
        for (path, expected) in [
            ("status", monitor::status(root)?),
            ("events", monitor::events(root)?),
        ] {
            let text = response(addr, &get(addr, path))?;
            let (headers, body) = text.split_once("\r\n\r\n").unwrap();
            assert!(headers.starts_with("HTTP/1.1 200 OK"));
            assert!(headers.contains("Cache-Control: no-store"));
            assert!(!headers.contains("Access-Control-Allow"));
            assert_eq!(body, expected);
        }
        Ok(())
    })
}

#[test]
fn rejects_browser_requests_bad_authorities_and_non_gets() -> io::Result<()> {
    run(|root, addr, _| {
        Monitor::open(root)?.update(JobId(1), State::Queued, 0, None)?;
        for (request, status) in [
            (String::from("GET /status HTTP/1.1\r\n\r\n"), 400),
            (
                String::from("GET /status HTTP/1.1\r\nHost: invalid.test\r\n\r\n"),
                400,
            ),
            (
                get(addr, "status").replace(&addr.to_string(), "127.0.0.1:0"),
                400,
            ),
            (get(addr, "status").replace("GET", "POST"), 405),
            (get(addr, "../queue.snapshot"), 404),
            (get(addr, "events?file=test"), 404),
            ("x".repeat(8192), 431),
        ] {
            let reply = response(addr, &request)?;
            assert!(reply.starts_with(&format!("HTTP/1.1 {status} ")));
            assert!(reply.ends_with("\r\n\r\n"));
        }
        for (field, status) in [
            ("Origin: null", 403),
            ("oRiGin: https://invalid.test", 403),
            ("Referer: invalid", 403),
            ("Sec-Fetch-Site: cross-site", 403),
            ("Host: invalid.test", 400),
            ("Content-Length: 1", 400),
            ("Transfer-Encoding: chunked", 400),
        ] {
            let request = format!("GET /subscribe HTTP/1.1\r\nHost: {addr}\r\n{field}\r\n\r\n");
            assert!(response(addr, &request)?.starts_with(&format!("HTTP/1.1 {status} ")));
        }
        Ok(())
    })
}

#[test]
fn invalid_snapshots_are_not_exposed() -> io::Result<()> {
    run(|root, addr, _| {
        let snapshot = root.join("queue.snapshot");
        fs::write(&snapshot, "synthetic-private\n\nsynthetic-private\n")?;
        for path in ["status", "events", "subscribe"] {
            let reply = response(addr, &get(addr, path))?;
            assert!(reply.starts_with("HTTP/1.1 503 "));
            assert!(!reply.contains("private"));
        }
        #[cfg(unix)]
        {
            let target = root.join("other");
            fs::remove_file(&snapshot)?;
            std::os::unix::fs::symlink(target, snapshot)?;
            assert!(response(addr, &get(addr, "status"))?.starts_with("HTTP/1.1 503 "));
        }
        Ok(())
    })
}

#[test]
fn stream_follows_rolling_history_while_serving_other_clients_and_stops() -> io::Result<()> {
    run(|root, addr, token| {
        let writer = Monitor::open(root)?;
        for n in 1..=128 {
            writer.update(JobId(n), State::Queued, 0, None)?;
        }
        let mut stream = BufReader::new(send(addr, &get(addr, "subscribe"))?);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert_ne!(stream.read_line(&mut headers)?, 0);
        }
        assert!(headers.contains("Content-Type: text/event-stream"));
        let mut lines = stream.lines();
        for row in monitor::events(root)?.lines() {
            assert_eq!(lines.next().unwrap()?, format!("data: {row}"));
            assert_eq!(lines.next().unwrap()?, "");
        }
        let mut idle = send(addr, "GET /status HTTP/1.1\r\n")?;
        writer.update(JobId(1), State::Running, 1, Some(2))?;
        writer.update(JobId(1), State::Completed, 2, Some(2))?;
        assert!(response(addr, &get(addr, "status"))?.contains("1 Completed"));
        for state in ["Running", "Completed"] {
            assert!(
                lines
                    .next()
                    .unwrap()?
                    .starts_with(&format!("data: 1 {state} "))
            );
            assert_eq!(lines.next().unwrap()?, "");
        }
        token.cancel();
        assert!(lines.next().is_none());
        idle.read_to_end(&mut Vec::new())?;
        Ok(())
    })
}

#[test]
fn partial_headers_time_out_and_do_not_block_other_clients() -> io::Result<()> {
    run(|_, addr, _| {
        let mut idle = send(addr, "GET /events HTTP/1.1\r\n")?;
        let mut partial = send(addr, &format!("GET /events HTTP/1.1\r\nHost: {addr}\r\n\r"))?;
        thread::sleep(Duration::from_millis(50));
        partial.write_all(b"\n")?;
        let mut reply = String::new();
        partial.read_to_string(&mut reply)?;
        assert!(reply.starts_with("HTTP/1.1 200 OK"));
        reply.clear();
        idle.read_to_string(&mut reply)?;
        assert!(reply.starts_with("HTTP/1.1 408 "));
        Ok(())
    })
}
