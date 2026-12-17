use http::{
    HeaderMap, HeaderValue, Response, StatusCode,
    header::{CONTENT_RANGE, IF_RANGE, RANGE, RETRY_AFTER},
};
use jd_download::{
    backoff::{Error, get},
    transport::Client,
};
use jd_form::cancel::CancelToken;
use std::{
    io::{self, BufRead, BufReader, ErrorKind, Read, Write},
    net::{Ipv4Addr, TcpListener},
    thread,
    time::{Duration, Instant},
};

fn serve(
    replies: &'static [&'static str],
) -> io::Result<(String, thread::JoinHandle<io::Result<Vec<String>>>)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let url = format!("http://{}/file", listener.local_addr()?);
    let server = thread::spawn(move || {
        let mut requests = Vec::new();
        for reply in replies {
            let (mut socket, _) = listener.accept()?;
            socket.set_read_timeout(Some(Duration::from_secs(5)))?;
            let mut reader = BufReader::new(&socket);
            let mut request = String::new();
            while !request.ends_with("\r\n\r\n") {
                if reader.read_line(&mut request)? == 0 {
                    return Err(ErrorKind::UnexpectedEof.into());
                }
            }
            requests.push(request.to_ascii_lowercase());
            socket.write_all(reply.as_bytes())?;
        }
        Ok(requests)
    });
    Ok((url, server))
}

#[test]
fn throttled_range_get_repeats_with_validators_after_server_delay() -> io::Result<()> {
    let (url, server) = serve(&[
        "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 1\r\nContent-Length: 4\r\n\r\nslow",
        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 2-4/5\r\nContent-Length: 3\r\n\r\ncde",
    ])?;
    let client = Client::new()?;
    let mut headers = HeaderMap::new();
    headers.insert(RANGE, HeaderValue::from_static("bytes=2-4"));
    headers.insert(IF_RANGE, HeaderValue::from_static("\"tag\""));
    let mut received: Option<Instant> = None;
    let mut response = get(&CancelToken::default(), || {
        if let Some(first) = received {
            assert!(first.elapsed() >= Duration::from_secs(1));
        }
        let result = client.get(&url, &headers);
        received = Some(Instant::now());
        result
    })?;
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(response.headers()[CONTENT_RANGE], "bytes 2-4/5");
    let mut data = String::new();
    response.body_mut().read_to_string(&mut data)?;
    assert_eq!(data, "cde");
    for request in server
        .join()
        .map_err(|_| io::Error::other("server failed"))??
    {
        assert!(request.starts_with("get /file http/1.1\r\n"));
        assert!(request.contains("\r\nrange: bytes=2-4\r\n"));
        assert!(request.contains("\r\nif-range: \"tag\"\r\n"));
    }
    Ok(())
}

#[test]
fn exhausted_attempts_return_last_status_headers_and_body() -> io::Result<()> {
    let (url, server) = serve(&[
        "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n",
        "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n",
        "HTTP/1.1 503 Unavailable\r\nRetry-After: 1\r\nContent-Length: 4\r\n\r\nbusy",
    ])?;
    let client = Client::new()?;
    let mut response = get(&CancelToken::default(), || {
        client.get(&url, &HeaderMap::new())
    })?;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()[RETRY_AFTER], "1");
    let mut data = String::new();
    response.body_mut().read_to_string(&mut data)?;
    assert_eq!(data, "busy");
    assert_eq!(
        server
            .join()
            .map_err(|_| io::Error::other("server failed"))??
            .len(),
        3
    );
    Ok(())
}

#[test]
fn partial_body_failure_does_not_reissue_get() -> io::Result<()> {
    let (url, server) = serve(&["HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\na"])?;
    let client = Client::new()?;
    let mut calls = 0;
    let mut response = get(&CancelToken::default(), || {
        calls += 1;
        client.get(&url, &HeaderMap::new())
    })?;
    let mut bytes = Vec::new();
    assert!(response.body_mut().read_to_end(&mut bytes).is_err());
    assert_eq!(bytes, b"a");
    assert_eq!(calls, 1);
    server
        .join()
        .map_err(|_| io::Error::other("server failed"))??;
    Ok(())
}

#[test]
fn permanent_status_or_excessive_server_wait_stops_immediately() -> io::Result<()> {
    for (status, delay) in [
        (302, "0"),
        (403, "0"),
        (404, "0"),
        (416, "0"),
        (501, "0"),
        (503, "6"),
        (429, "18446744073709551616"),
    ] {
        let mut calls = 0;
        let response = get(&CancelToken::default(), || {
            calls += 1;
            Response::builder()
                .status(status)
                .header(RETRY_AFTER, delay)
                .body(Box::new(io::empty()) as Box<dyn Read + Send>)
                .map_err(io::Error::other)
        })?;
        assert_eq!(response.status(), status);
        assert_eq!(calls, 1);
    }
    Ok(())
}

#[test]
fn transport_failures_keep_kind_but_not_sensitive_details() -> io::Result<()> {
    for (kind, expected) in [(ErrorKind::TimedOut, 3), (ErrorKind::InvalidInput, 1)] {
        let mut calls = 0;
        let error = get(&CancelToken::default(), || {
            calls += 1;
            Err(io::Error::new(kind, "synthetic-secret"))
        })
        .err()
        .ok_or(io::ErrorKind::Other)?;
        assert_eq!(calls, expected);
        assert_eq!(error.kind(), kind);
        assert!(!format!("{error} {error:?}").contains("synthetic-secret"));
    }
    Ok(())
}

#[test]
fn cancellation_before_or_inside_fetch_wins_over_success() -> io::Result<()> {
    for before in [true, false] {
        let token = CancelToken::default();
        if before {
            token.cancel();
        }
        let mut called = false;
        let error = get(&token, || {
            called = true;
            token.cancel();
            Ok(Response::new(Box::new(io::empty())))
        })
        .err()
        .ok_or(io::ErrorKind::Other)?;
        assert_eq!(called, !before);
        assert!(matches!(
            error.get_ref().and_then(|e| e.downcast_ref::<Error>()),
            Some(Error::Cancelled)
        ));
    }
    Ok(())
}

#[test]
fn cancellation_interrupts_server_wait_without_another_attempt() -> io::Result<()> {
    let (url, server) =
        serve(&["HTTP/1.1 503 Unavailable\r\nRetry-After: 4\r\nContent-Length: 0\r\n\r\n"])?;
    let client = Client::new()?;
    let token = CancelToken::default();
    let mut canceller = None;
    let start = Instant::now();
    let error = get(&token, || {
        assert!(canceller.is_none());
        let response = client.get(&url, &HeaderMap::new())?;
        let signal = token.clone();
        canceller = Some(thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            signal.cancel();
        }));
        Ok(response)
    })
    .err()
    .ok_or(io::ErrorKind::Other)?;
    assert_eq!(error.kind(), ErrorKind::Interrupted);
    assert!(start.elapsed() < Duration::from_secs(2));
    canceller
        .ok_or(io::ErrorKind::Other)?
        .join()
        .map_err(|_| io::ErrorKind::Other)?;
    server
        .join()
        .map_err(|_| io::Error::other("server failed"))??;
    Ok(())
}

#[test]
fn configured_policy_limits_attempts() -> io::Result<()> {
    let (url, server) = serve(&["HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\n\r\n"])?;
    let client = Client::new()?;
    let policy = jd_download::retry::Policy {
        max_attempts: 1,
        ..jd_download::backoff::policy()
    };
    let response = jd_download::backoff::get_with(policy, &CancelToken::default(), || {
        client.get(&url, &HeaderMap::new())
    })?;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(server.join().map_err(|_| ErrorKind::Other)??.len(), 1);
    Ok(())
}
