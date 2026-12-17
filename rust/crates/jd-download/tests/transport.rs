use http::{
    HeaderMap, HeaderValue, StatusCode,
    header::{ACCEPT_ENCODING, AUTHORIZATION, COOKIE, HOST, IF_RANGE, PROXY_AUTHORIZATION, RANGE},
};
use jd_download::transport::Client;
use std::{
    io::{self, BufRead, BufReader, ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    thread,
    time::Duration,
};

const WAIT: Duration = Duration::from_secs(5);

type Server = thread::JoinHandle<io::Result<()>>;

fn serve(
    reply: impl FnOnce(TcpStream, String) -> io::Result<()> + Send + 'static,
) -> io::Result<(String, Server)> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    let url = format!("http://{}/file?synthetic=hidden", listener.local_addr()?);
    let server = thread::spawn(move || {
        let (socket, _) = listener.accept()?;
        socket.set_read_timeout(Some(WAIT))?;
        socket.set_write_timeout(Some(WAIT))?;
        let mut reader = BufReader::new(socket);
        let mut request = String::new();
        while !request.ends_with("\r\n\r\n") {
            if reader.read_line(&mut request)? == 0 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
        }
        reply(reader.into_inner(), request.to_ascii_lowercase())
    });
    Ok((url, server))
}

#[tokio::test(flavor = "current_thread")]
async fn streams_before_completion_inside_runtime() -> io::Result<()> {
    let (release, wait) = mpsc::channel();
    let (url, server) = serve(move |mut socket, request| {
        assert!(request.starts_with("get /file?synthetic=hidden http/1.1\r\n"));
        assert!(request.contains("\r\naccept-encoding: identity\r\n"));
        assert!(!request.contains("cookie:"));
        assert!(!request.contains("authorization:"));
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 131075\r\n\r\nabc")?;
        wait.recv_timeout(WAIT).map_err(io::Error::other)?;
        socket.write_all(&vec![42; 131_072])
    })?;
    let client = Client::new()?;
    let response = client.get(&url, &HeaderMap::new())?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-length"], "131075");
    let mut body = response.into_body();
    assert_eq!(body.read(&mut [])?, 0);
    let mut prefix = [0; 3];
    body.read_exact(&mut prefix[..1])?;
    body.read_exact(&mut prefix[1..])?;
    assert_eq!(&prefix, b"abc");
    release.send(()).map_err(io::Error::other)?;
    let mut rest = Vec::new();
    body.read_to_end(&mut rest)?;
    assert_eq!(rest, vec![42; 131_072]);
    assert_eq!(body.read(&mut prefix)?, 0);
    server.join().unwrap()
}

#[test]
fn exposes_status_and_raw_encoded_body_without_redirect() -> io::Result<()> {
    let (url, server) = serve(|mut socket, _| {
        socket.write_all(b"HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Encoding: gzip\r\nContent-Length: 3\r\n\r\nraw")
    })?;
    let mut response = Client::new()?.get(&url, &HeaderMap::new())?;
    assert_eq!(response.status(), StatusCode::FOUND);
    assert_eq!(response.headers()["location"], "/next");
    assert_eq!(response.headers()["content-encoding"], "gzip");
    let mut body = String::new();
    response.body_mut().read_to_string(&mut body)?;
    assert_eq!(body, "raw");
    server.join().unwrap()
}

#[test]
fn forwards_range_headers_and_reads_chunked_body() -> io::Result<()> {
    let (url, server) = serve(|mut socket, request| {
        assert!(request.contains("\r\nrange: bytes=1-2\r\n"));
        assert!(request.contains("\r\nif-range: \"tag\"\r\n"));
        assert_eq!(request.matches("accept-encoding:").count(), 1);
        socket.write_all(b"HTTP/1.1 206 Partial Content\r\nTransfer-Encoding: chunked\r\nContent-Range: bytes 1-2/3\r\n\r\n1\r\nb\r\n1\r\nc\r\n0\r\n\r\n")
    })?;
    let mut headers = HeaderMap::new();
    headers.insert(RANGE, HeaderValue::from_static("bytes=1-2"));
    headers.insert(IF_RANGE, HeaderValue::from_static("\"tag\""));
    headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    let mut response = Client::new()?.get(&url, &headers)?;
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(response.headers()["content-range"], "bytes 1-2/3");
    let mut body = Vec::new();
    response.body_mut().read_to_end(&mut body)?;
    assert_eq!(body, b"bc");
    server.join().unwrap()
}

#[test]
fn refuses_credentials_and_encoding_overrides() -> io::Result<()> {
    let client = Client::new()?;
    for url in [
        "file:///hidden",
        "http://hidden:pass@127.0.0.1/",
        "https://hidden@127.0.0.1/",
        "http://@127.0.0.1/",
    ] {
        let error = client.get(url, &HeaderMap::new()).err().unwrap();
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
        assert!(!format!("{error:?}").contains("hidden"));
    }
    for name in [
        AUTHORIZATION,
        PROXY_AUTHORIZATION,
        COOKIE,
        HOST,
        ACCEPT_ENCODING,
    ] {
        let mut headers = HeaderMap::new();
        headers.insert(name, HeaderValue::from_static("hidden"));
        let error = client.get("http://127.0.0.1/", &headers).err().unwrap();
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
        assert!(!format!("{error:?}").contains("hidden"));
    }
    Ok(())
}

#[test]
fn redacts_request_and_stream_failures() -> io::Result<()> {
    let client = Client::new()?;
    let (url, server) = serve(|mut socket, _| socket.write_all(b"invalid hidden\r\n\r\n"))?;
    let error = client.get(&url, &HeaderMap::new()).err().unwrap();
    assert!(!format!("{error:?} {error}").contains("hidden"));
    server.join().unwrap()?;
    let (url, server) = serve(|mut socket, _| {
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nabc")
    })?;
    let mut body = client.get(&url, &HeaderMap::new())?.into_body();
    let error = body.read_to_end(&mut Vec::new()).unwrap_err();
    assert!(!format!("{error:?} {error}").contains("hidden"));
    server.join().unwrap()
}

#[test]
fn dropping_reader_closes_stalled_connection() -> io::Result<()> {
    let (url, server) = serve(|mut socket, _| {
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\n")?;
        assert_eq!(socket.read(&mut [0])?, 0);
        Ok(())
    })?;
    drop(Client::new()?.get(&url, &HeaderMap::new())?);
    server.join().unwrap()
}

#[test]
fn reuses_idle_connection_for_sequential_gets() -> io::Result<()> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    let url = format!("http://{}/file", listener.local_addr()?);
    let server = thread::spawn(move || -> io::Result<usize> {
        let (socket, _) = listener.accept()?;
        socket.set_read_timeout(Some(WAIT))?;
        let mut reader = BufReader::new(socket.try_clone()?);
        let mut writer = socket;
        let mut served = 0;
        for _ in 0..3 {
            let mut request = String::new();
            while !request.ends_with("\r\n\r\n") {
                if reader.read_line(&mut request)? == 0 {
                    return Ok(served);
                }
            }
            writer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")?;
            served += 1;
        }
        Ok(served)
    });
    let client = Client::new()?;
    for _ in 0..3 {
        let mut body = String::new();
        client
            .get(&url, &HeaderMap::new())?
            .into_body()
            .read_to_string(&mut body)?;
        assert_eq!(body, "ok");
    }
    drop(client);
    assert_eq!(server.join().unwrap()?, 3);
    Ok(())
}

#[test]
fn partially_read_body_does_not_poison_next_request() -> io::Result<()> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    let url = format!("http://{}/file", listener.local_addr()?);
    let server = thread::spawn(move || -> io::Result<()> {
        for _ in 0..2 {
            let (socket, _) = listener.accept()?;
            socket.set_read_timeout(Some(WAIT))?;
            let mut reader = BufReader::new(socket.try_clone()?);
            let mut request = String::new();
            while !request.ends_with("\r\n\r\n") {
                if reader.read_line(&mut request)? == 0 {
                    return Err(ErrorKind::UnexpectedEof.into());
                }
            }
            let mut writer = socket;
            writer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nabc")?;
            let _ = writer.write_all(b"def");
        }
        Ok(())
    });
    let client = Client::new()?;
    let mut first = client.get(&url, &HeaderMap::new())?.into_body();
    let mut prefix = [0; 1];
    first.read_exact(&mut prefix)?;
    drop(first);
    let mut body = String::new();
    client
        .get(&url, &HeaderMap::new())?
        .into_body()
        .read_to_string(&mut body)?;
    assert_eq!(body, "abcdef");
    server.join().unwrap()
}

#[test]
fn unread_body_does_not_block_parallel_requests() -> io::Result<()> {
    let (ready, started) = mpsc::channel();
    let (slow, slow_server) = serve(move |mut socket, _| {
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 131072\r\n\r\n")?;
        socket.write_all(&vec![42; 131_072])?;
        ready.send(()).map_err(io::Error::other)
    })?;
    let (fast, fast_server) =
        serve(|mut socket, _| socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok"))?;
    let client = Client::new()?;
    let held = client.get(&slow, &HeaderMap::new())?;
    started.recv_timeout(WAIT).map_err(io::Error::other)?;
    let (sent, done) = mpsc::channel();
    let reader = thread::spawn(move || -> io::Result<()> {
        let mut body = String::new();
        client
            .get(&fast, &HeaderMap::new())?
            .into_body()
            .read_to_string(&mut body)?;
        sent.send(body).map_err(io::Error::other)
    });
    let result = done.recv_timeout(WAIT);
    drop(held);
    assert_eq!(result.map_err(io::Error::other)?, "ok");
    reader.join().unwrap()?;
    slow_server.join().unwrap()?;
    fast_server.join().unwrap()
}
