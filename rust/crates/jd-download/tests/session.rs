use http::{HeaderMap, StatusCode};
use jd_download::session::Session;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::Duration,
};

fn request(socket: TcpStream) -> io::Result<(TcpStream, String)> {
    socket.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(socket);
    let mut text = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if line == "\r\n" {
            break;
        }
        text.push_str(&line);
    }
    Ok((reader.into_inner(), text))
}

#[test]
fn follows_same_origin_redirect_and_scopes_cookie_session() -> io::Result<()> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    let address = listener.local_addr()?;
    let server = thread::spawn(move || -> io::Result<()> {
        let (socket, _) = listener.accept()?;
        let (mut socket, first) = request(socket)?;
        assert!(first.starts_with("GET /start HTTP/1.1"));
        assert!(!first.to_ascii_lowercase().contains("cookie:"));
        socket.write_all(b"HTTP/1.1 302 Found\r\nLocation: /next\r\nSet-Cookie: sid=synthetic; Path=/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
        let (socket, _) = listener.accept()?;
        let (mut socket, second) = request(socket)?;
        assert!(second.starts_with("GET /next HTTP/1.1"));
        assert!(
            second
                .to_ascii_lowercase()
                .contains("cookie: sid=synthetic\r\n")
        );
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\npass")?;
        socket.flush()
    });
    let mut session = Session::new()?;
    let url = format!("http://{address}/start");
    let mut response = session.get(&url, &HeaderMap::new())?;
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = String::new();
    response.body_mut().read_to_string(&mut body)?;
    assert_eq!(body, "pass");
    server
        .join()
        .map_err(|_| io::Error::other("server failed"))??;
    Ok(())
}

#[test]
fn rejects_unsafe_redirects_and_conditional_range_without_leaks() -> io::Result<()> {
    let mut session = Session::new()?;
    let Err(error) = session.get("http://user:secret@127.0.0.1/hidden", &HeaderMap::new()) else {
        return Err(io::Error::other("credentials accepted"));
    };
    assert!(!error.to_string().contains("secret"));
    let mut headers = HeaderMap::new();
    headers.insert(
        http::header::IF_RANGE,
        "\"tag\"".parse().map_err(io::Error::other)?,
    );
    let Err(error) = session.get("http://127.0.0.1/", &headers) else {
        return Err(io::Error::other("missing range accepted"));
    };
    assert!(!error.to_string().contains("tag"));
    Ok(())
}
