use std::{
    collections::HashMap,
    fmt::Write as _,
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

pub const SCALE: usize = 1024;

struct Route {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    cookies: Vec<(String, String)>,
    status: u16,
    mime: String,
    body: String,
    set_cookie: Option<String>,
}

pub fn fixtures(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

pub fn bad() -> io::Error {
    io::Error::other("malformed fixture")
}

fn route(line: &str) -> io::Result<Route> {
    let (left, right) = line.split_once(" -> ").ok_or_else(bad)?;
    let mut l = left.split(' ');
    let method = l.next().ok_or_else(bad)?.to_owned();
    let path = l.next().ok_or_else(bad)?.to_owned();
    let (mut query, mut cookies) = (Vec::new(), Vec::new());
    for cond in l {
        let (kind, kv) = cond.split_once(':').ok_or_else(bad)?;
        let (k, v) = kv.split_once('=').ok_or_else(bad)?;
        let pair = (k.to_owned(), v.to_owned());
        if kind == "q" {
            query.push(pair);
        } else {
            cookies.push(pair);
        }
    }
    let mut r = right.split(' ');
    let status = r.next().and_then(|s| s.parse().ok()).ok_or_else(bad)?;
    let mime = r.next().ok_or_else(bad)?.to_owned();
    let body = r.next().ok_or_else(bad)?.to_owned();
    let set_cookie = r
        .next()
        .and_then(|c| c.strip_prefix("set-cookie:"))
        .map(str::to_owned);
    Ok(Route {
        method,
        path,
        query,
        cookies,
        status,
        mime,
        body,
        set_cookie,
    })
}

fn routes(dir: &Path) -> io::Result<Vec<Route>> {
    fs::read_to_string(dir.join("routes.txt"))?
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(route)
        .collect()
}

pub fn media(len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| u8::try_from((i * 31 + 7) % 251).unwrap_or_default())
        .collect()
}

#[derive(Default)]
pub struct Seen {
    pub interrupted: AtomicBool,
    pub resumed_from: Mutex<Vec<usize>>,
    pub media_paths: Mutex<Vec<String>>,
    pub active: Mutex<HashMap<String, (usize, usize)>>,
}

impl Seen {
    fn enter(&self, path: &str) {
        if let Ok(mut map) = self.active.lock() {
            let slot = map.entry(path.to_owned()).or_default();
            slot.0 += 1;
            slot.1 = slot.1.max(slot.0);
        }
    }

    fn leave(&self, path: &str) {
        if let Ok(mut map) = self.active.lock()
            && let Some(slot) = map.get_mut(path)
        {
            slot.0 = slot.0.saturating_sub(1);
        }
    }
}

pub struct Server {
    pub port: u16,
    stop: Arc<AtomicBool>,
    pub seen: Arc<Seen>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn serve(name: &str) -> io::Result<Server> {
    let dir = fixtures(name);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let stop = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(Seen::default());
    let routes = Arc::new(routes(&dir)?);
    let (s, k) = (Arc::clone(&stop), Arc::clone(&seen));
    thread::spawn(move || {
        while !s.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let (routes, seen) = (Arc::clone(&routes), Arc::clone(&k));
                    let dir = dir.clone();
                    thread::spawn(move || {
                        let _ = handle(stream, &routes, &seen, &dir);
                    });
                }
                Err(_) => thread::sleep(Duration::from_millis(5)),
            }
        }
    });
    Ok(Server { port, stop, seen })
}

fn pairs(raw: &str) -> Vec<(String, String)> {
    url::form_urlencoded::parse(raw.as_bytes())
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

struct Request {
    method: String,
    path: String,
    params: Vec<(String, String)>,
    cookies: Vec<(String, String)>,
    headers: HashMap<String, String>,
}

fn read_request(stream: &TcpStream) -> io::Result<Request> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_owned();
    let target = parts.next().unwrap_or_default().to_owned();
    let mut headers = HashMap::new();
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h == "\r\n" {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }
    let length = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let mut params = pairs(query);
    params.extend(pairs(&String::from_utf8_lossy(&body)));
    let cookies = headers
        .get("cookie")
        .map(|c| {
            c.split(';')
                .filter_map(|p| p.trim().split_once('='))
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect()
        })
        .unwrap_or_default();
    Ok(Request {
        method,
        path: path.to_owned(),
        params,
        cookies,
        headers,
    })
}

fn handle(stream: TcpStream, routes: &[Route], seen: &Seen, dir: &Path) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    let req = read_request(&stream)?;
    let route = routes.iter().find(|r| {
        r.method == req.method
            && r.path == req.path
            && r.query.iter().all(|q| req.params.contains(q))
            && r.cookies.iter().all(|c| req.cookies.contains(c))
    });
    let mut out = stream;
    let Some(route) = route else {
        return out.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    };
    let mut head = format!(
        "HTTP/1.1 {} X\r\nContent-Type: {}\r\nConnection: close\r\n",
        route.status, route.mime
    );
    if let Some(c) = &route.set_cookie {
        let _ = write!(head, "Set-Cookie: {c}; path=/\r\n");
    }
    if let Some(location) = route.body.strip_prefix("redirect:") {
        let _ = write!(head, "Location: {location}\r\nContent-Length: 0\r\n\r\n");
        return out.write_all(head.as_bytes());
    }
    if let Some(n) = route.body.strip_prefix("media:") {
        let data = media(n.parse::<usize>().map_err(|_| bad())? * SCALE);
        seen.enter(&req.path);
        let result = send_media(&mut out, head, &data, &req, seen);
        seen.leave(&req.path);
        return result;
    }
    let payload = if route.body == "-" {
        Vec::new()
    } else {
        fs::read(dir.join(&route.body))?
    };
    let _ = write!(head, "Content-Length: {}\r\n\r\n", payload.len());
    out.write_all(head.as_bytes())?;
    out.write_all(&payload)
}

fn send_media(
    out: &mut TcpStream,
    mut head: String,
    data: &[u8],
    req: &Request,
    seen: &Seen,
) -> io::Result<()> {
    if let Ok(mut paths) = seen.media_paths.lock() {
        paths.push(req.path.clone());
    }
    head.push_str(
        "Accept-Ranges: bytes\r\nETag: \"cf1\"\r\nLast-Modified: Tue, 01 Dec 2026 00:00:00 GMT\r\n",
    );
    let last = data.len().saturating_sub(1);
    let range = req
        .headers
        .get("range")
        .and_then(|r| r.strip_prefix("bytes="))
        .and_then(|r| r.split_once('-'))
        .and_then(|(s, e)| {
            let s = s.parse::<usize>().ok()?;
            Some((s, e.parse::<usize>().map_or(last, |e| e.min(last))))
        })
        .filter(|(s, e)| s <= e);
    let slice = match range {
        Some((s, e)) => {
            if s > 0
                && let Ok(mut resumed) = seen.resumed_from.lock()
            {
                resumed.push(s);
            }
            head = head.replacen(" 200 X", " 206 X", 1);
            let _ = write!(head, "Content-Range: bytes {s}-{e}/{}\r\n", data.len());
            &data[s..=e]
        }
        None => data,
    };
    let _ = write!(head, "Content-Length: {}\r\n\r\n", slice.len());
    out.write_all(head.as_bytes())?;
    if range.is_some_and(|(s, _)| s == 0)
        && slice.len() > 100_000
        && !seen.interrupted.swap(true, Ordering::SeqCst)
    {
        out.write_all(&slice[..slice.len() / 2])?;
        out.flush()?;
        seen.leave(&req.path);
        thread::sleep(Duration::from_secs(20));
        seen.enter(&req.path);
        return Ok(());
    }
    out.write_all(slice)
}
