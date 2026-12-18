use http::StatusCode;
use jd_download::metadata::{Error, Metadata, check};
use reqwest::Url;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener},
    thread,
    time::Duration,
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn fetch(path: &str, reply: &str) -> Result<std::result::Result<Metadata, Error>> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let url = Url::parse(&format!("http://{}{path}", listener.local_addr()?))?;
    thread::scope(|scope| {
        let server = scope.spawn(move || -> io::Result<()> {
            let (mut socket, _) = listener.accept()?;
            socket.set_read_timeout(Some(Duration::from_secs(5)))?;
            let lines = BufReader::new(&socket)
                .lines()
                .take_while(|line| !matches!(line, Ok(text) if text.is_empty()))
                .collect::<io::Result<Vec<_>>>()?;
            assert_eq!(lines[0], format!("GET {path} HTTP/1.1"));
            for expected in ["range: bytes=0-0", "accept-encoding: identity"] {
                assert!(lines.iter().any(|line| line.eq_ignore_ascii_case(expected)));
            }
            write!(socket, "HTTP/1.1 {reply}\r\nConnection: close\r\n\r\n")?;
            match socket.read(&mut [0]) {
                Ok(0) => Ok(()),
                Err(error) if error.kind() == io::ErrorKind::ConnectionReset => Ok(()),
                Err(error) => Err(error),
                Ok(_) => Err(io::Error::other("unexpected request data")),
            }
        });
        let result = check(&url);
        server
            .join()
            .map_err(|_| io::Error::other("server failed"))??;
        Ok(result)
    })
}

#[test]
fn partial_uses_total_and_prefers_extended_utf8_without_form_decoding() -> Result {
    let metadata = fetch(
        "/private/original.bin",
        "206 Partial Content\r\nContent-Range: bytes 0-0/9876543210\r\nContent-Length: 1\r\n\
         Content-Type: Application/Octet-Stream; note=\"https://secret.invalid/\"\r\n\
         Content-Disposition: attachment; filename=plain.bin; FILENAME*=Utf-8'en'%E2%98%83%20a+b.bin",
    )??;
    assert_eq!(metadata.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(metadata.length, Some(9_876_543_210));
    assert_eq!(metadata.content_type(), Some("application/octet-stream"));
    assert_eq!(metadata.filename(), Some("☃ a+b.bin"));
    assert_eq!(
        metadata.to_string(),
        "status=206 available=true type=application/octet-stream length=9876543210 filename=☃ a+b.bin"
    );
    Ok(())
}

#[test]
fn ignored_range_returns_without_waiting_for_body() -> Result {
    let metadata = fetch(
        "/original",
        "200 OK\r\nContent-Length: 5000000000\r\nContent-Disposition: inline; filename=\"my; file.txt\"",
    )??;
    assert!(metadata.available);
    assert_eq!(metadata.length, Some(5_000_000_000));
    assert_eq!(metadata.filename(), Some("my; file.txt"));
    Ok(())
}

#[test]
fn unknown_lengths_are_not_inferred_from_slice_or_missing_headers() -> Result {
    for reply in [
        "206 Partial Content\r\nContent-Range: bytes 0-0/*\r\nContent-Length: 1",
        "200 OK",
    ] {
        let metadata = fetch("/", reply)??;
        assert!(metadata.available);
        assert_eq!(metadata.length, None);
        assert_eq!(metadata.filename(), None);
        assert!(metadata.to_string().contains("length=unknown"));
    }
    Ok(())
}

#[test]
fn empty_and_missing_do_not_use_error_document_metadata() -> Result {
    for (status, available, length) in [
        (
            "416 Range Not Satisfiable\r\nContent-Range: bytes */0",
            true,
            Some(0),
        ),
        ("202 Accepted", false, None),
        ("404 Not Found", false, None),
        ("503 Unavailable", false, None),
    ] {
        let reply = format!(
            "{status}\r\nContent-Length: 90\r\nContent-Type: text/html\r\nContent-Disposition: attachment; filename=error.html"
        );
        let metadata = fetch("/some%20file.txt", &reply)??;
        assert_eq!(metadata.available, available);
        assert_eq!(metadata.length, length);
        assert_eq!(metadata.content_type(), None);
        assert_eq!(metadata.filename(), Some("some file.txt"));
    }
    Ok(())
}

#[test]
fn unsafe_or_ambiguous_dispositions_fall_back_to_direct() -> Result {
    for params in [
        "filename=\"../secret\"",
        "filename=\"folder\\secret\"",
        "filename=NUL.txt",
        "filename=.hidden",
        "filename=-option",
        "filename=\"a; filename=secret",
        "filename=a; FILENAME=b",
        "filename=a\r\nContent-Disposition: attachment; filename=b",
        "filename*=UTF-8''..%2Fsecret",
        "filename*=UTF-8''%250a",
        "filename*=UTF-8''%FF",
        "filename*=UTF-8''a%0Ab",
        "filename*=UTF-8''a%E2%80%A8b",
        "filename*=UTF-8''a%E2%80%AEb",
        "filename*=UTF-8''https%3A%2F%2Fsecret.invalid",
    ] {
        let reply = format!("200 OK\r\nContent-Disposition: attachment; {params}");
        let metadata = fetch("/safe.txt", &reply)??;
        assert_eq!(metadata.filename(), Some("safe.txt"), "{params}");
    }
    let metadata = fetch("/a%E2%80%A9b", "200 OK")??;
    assert_eq!(metadata.filename(), None);
    Ok(())
}

#[test]
fn malformed_extended_value_allows_safe_plain_name() -> Result {
    let metadata = fetch(
        "/",
        "200 OK\r\nContent-Disposition: attachment; filename*=UTF-8''bad%Z0; filename=good.txt",
    )??;
    assert_eq!(metadata.filename(), Some("good.txt"));
    Ok(())
}

#[test]
fn inconsistent_range_and_failed_redirect_are_redacted() -> Result {
    for reply in [
        "206 Partial Content\r\nContent-Range: bytes 1-1/10",
        "206 Partial Content\r\nContent-Range: bytes 0-0/10\r\nContent-Length: 10",
        "416 Range Not Satisfiable\r\nContent-Range: bytes */10",
        "302 Found\r\nLocation: https://secret.invalid/",
    ] {
        let error = fetch("/secret", reply)?.unwrap_err();
        assert!(!format!("{error:?} {error}").contains("secret"));
    }
    let url = Url::parse("http://user:secret@127.0.0.1/")?;
    assert_eq!(check(&url), Err(Error::InvalidUrl));
    Ok(())
}
