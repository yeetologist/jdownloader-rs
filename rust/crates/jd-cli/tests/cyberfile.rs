use std::{
    collections::HashMap,
    fmt::Write as _,
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const SCALE: usize = 1024;
const FIL1_SHA256: &str = "379cdd7df5c9b8e70ebb3b2535045494b6e3d128480a8fb4b4eff8a6df0ba682";
const PW01_SHA256: &str = "7cc2d9540bb9cdb2bcda3383965fd693c045d83e90fff2130fbb40c5fb9d5d3c";
const SECRET: &str = "s3cret";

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

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/cyberfile")
}

fn bad() -> io::Error {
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

fn routes() -> io::Result<Vec<Route>> {
    fs::read_to_string(fixtures().join("routes.txt"))?
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(route)
        .collect()
}

fn media(len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| u8::try_from((i * 31 + 7) % 251).unwrap_or_default())
        .collect()
}

#[derive(Default)]
struct Seen {
    interrupted: AtomicBool,
    resumed_from: Mutex<Vec<usize>>,
    media_paths: Mutex<Vec<String>>,
    active: Mutex<HashMap<String, (usize, usize)>>,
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

struct Server {
    port: u16,
    stop: Arc<AtomicBool>,
    seen: Arc<Seen>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn serve() -> io::Result<Server> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let stop = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(Seen::default());
    let routes = Arc::new(routes()?);
    let (s, k) = (Arc::clone(&stop), Arc::clone(&seen));
    thread::spawn(move || {
        while !s.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let (routes, seen) = (Arc::clone(&routes), Arc::clone(&k));
                    thread::spawn(move || {
                        let _ = handle(stream, &routes, &seen);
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

fn handle(stream: TcpStream, routes: &[Route], seen: &Seen) -> io::Result<()> {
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
        fs::read(fixtures().join(&route.body))?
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
    if range.is_none_or(|(s, _)| s == 0)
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

struct Cli {
    state: PathBuf,
    cwd: PathBuf,
    port: u16,
}

impl Cli {
    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_jd-cli"));
        c.current_dir(&self.cwd)
            .env("JD_CYBERFILE_LOOPBACK_PORT", self.port.to_string())
            .env("JD_DESKTOP_ERRORS", "1")
            .arg("--state")
            .arg(&self.state)
            .args(args);
        c
    }

    fn run(&self, args: &[&str], input: &str) -> io::Result<Output> {
        let mut child = self
            .command(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        child
            .stdin
            .take()
            .ok_or_else(bad)?
            .write_all(input.as_bytes())?;
        child.wait_with_output()
    }

    fn ok(&self, args: &[&str], input: &str) -> io::Result<String> {
        let out = self.run(args, input)?;
        assert!(
            out.status.success(),
            "{args:?} code={:?} stderr={}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn link_id(&self, needle: &str) -> io::Result<String> {
        self.ok(&["links"], "")?
            .lines()
            .find(|l| l.ends_with(needle))
            .and_then(|l| l.split(' ').next())
            .map(str::to_owned)
            .ok_or_else(|| io::Error::other(format!("{needle} missing")))
    }
}

fn passwords(urls: &[&str]) -> String {
    let mut s = String::new();
    for url in urls {
        let _ = writeln!(s, "{{\"url\":\"{url}\",\"password\":\"{SECRET}\"}}");
    }
    s.push('\n');
    s
}

fn walk(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.push(path);
            }
        }
    }
    out
}

fn paste_and_expand(cli: &Cli, seen: &Seen) -> TestResult {
    let pasted = "see https://cyberfile.su/Fil1 and https://www.cyberfile.me/Fil1/Demo_Video_-_Part_One.mp4\n\
                  https://cyberfile.me/shared/ShareA https://cyberfile.me/account\n";
    let collected = cli.ok(&["grab", "-"], pasted)?;
    assert!(collected.contains("Collected"), "{collected}");
    let links = cli.ok(&["links"], "")?;
    assert!(
        links.contains("https://cyberfile.me/shared/ShareA"),
        "{links}"
    );
    assert_eq!(links.matches("/Fil1").count(), 1, "{links}");
    assert!(seen.media_paths.lock().map_err(|_| bad())?.is_empty());

    let locked = "https://cyberfile.me/folder/fedcba9876543210fedcba9876543210";
    let input = format!(
        "{}https://cyberfile.me/shared/ShareA\nhttps://cyberfile.su/shared/ShareA\n",
        passwords(&[locked])
    );
    let expanded = cli.ok(
        &["--cyberfile-passwords-stdin", "grab", "-", "--expand"],
        &input,
    )?;
    assert!(
        expanded.contains("106 CyberFile links from 1 expanded pages"),
        "{expanded}"
    );
    assert!(expanded.contains("skipped 1 duplicates"), "{expanded}");
    assert!(
        expanded
            .lines()
            .any(|l| l == "cyberfile-protected https://cyberfile.me/Pw01 0"),
        "{expanded}"
    );
    assert_eq!(expanded.matches("cyberfile-protected").count(), 1);
    assert!(!expanded.contains(SECRET));
    let links = cli.ok(&["links"], "")?;
    for leaf in ["/AbCd", "/abcd", "/S001", "/S101", "/Pw01"] {
        assert!(links.lines().any(|l| l.ends_with(leaf)), "{leaf}: {links}");
    }
    assert!(!links.contains("/folder/"), "{links}");
    let again = cli.ok(&["grab", "-"], "https://www.cyberfile.su/AbCd\n")?;
    assert!(again.contains("Collected 0 new links"), "{again}");
    Ok(())
}

fn check_and_promote(cli: &Cli, file_pw: &str) -> TestResult<String> {
    let fil1 = cli.link_id("/Fil1")?;
    let check = cli.ok(&["check", &fil1], "")?;
    assert!(check.contains("available=true"), "{check}");
    cli.ok(
        &["--cyberfile-passwords-stdin", "grab", "-"],
        "\nhttps://cyberfile.me/Gone\n",
    )?;
    let gone = cli.link_id("/Gone")?;
    assert!(cli.ok(&["check", &gone], "")?.contains("available=false"));

    cli.ok(&["add-link", &fil1, "--sha256", FIL1_SHA256], "")?;
    let pw01 = cli.link_id("/Pw01")?;
    let denied = cli.run(&["add-link", &pw01], "")?;
    assert_eq!(
        denied.status.code(),
        Some(63),
        "{}",
        String::from_utf8_lossy(&denied.stderr)
    );
    cli.ok(
        &[
            "--cyberfile-passwords-stdin",
            "add-link",
            &pw01,
            "--sha256",
            PW01_SHA256,
        ],
        file_pw,
    )?;
    Ok(fil1)
}

fn interrupt_and_resume(cli: &Cli, seen: &Seen, file_pw: &str) -> TestResult {
    let mut first = cli
        .command(&["--cyberfile-passwords-stdin", "start", "--connections", "4"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    first
        .stdin
        .take()
        .ok_or_else(bad)?
        .write_all(file_pw.as_bytes())?;
    for _ in 0..500 {
        if seen.interrupted.load(Ordering::SeqCst) {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(seen.interrupted.load(Ordering::SeqCst));
    thread::sleep(Duration::from_millis(300));
    first.kill()?;
    first.wait()?;

    cli.ok(
        &["--cyberfile-passwords-stdin", "start", "--connections", "4"],
        file_pw,
    )?;
    let done = fs::read(cli.cwd.join("Demo_Video_-_Part_One.mp4"))?;
    assert_eq!(done, media(1536 * SCALE));
    let resumed = seen.resumed_from.lock().map_err(|_| bad())?.clone();
    assert!(resumed.iter().any(|s| *s > 0), "restarted from zero");
    let nested = cli
        .cwd
        .join("My Share & More")
        .join("Locked")
        .join("secret.bin");
    assert_eq!(fs::read(nested)?, media(33 * SCALE));
    for (path, (_, peak)) in seen.active.lock().map_err(|_| bad())?.iter() {
        assert!(*peak <= 1, "{path} used {peak} parallel connections");
    }
    Ok(())
}

fn duplicates_history_and_secrets(cli: &Cli, fil1: &str) -> TestResult {
    cli.ok(&["remove-links", fil1], "")?;
    let repeat = cli.run(&["grab", "-"], "https://cyberfile.su/Fil1/other.mp4\n")?;
    assert!(repeat.status.success());
    assert!(String::from_utf8_lossy(&repeat.stderr).contains("duplicate"));
    assert!(cli.ok(&["filtered"], "")?.contains("/Fil1/other.mp4"));
    let history = cli.ok(&["history"], "")?;
    assert_eq!(history.matches("Completed").count(), 2, "{history}");
    assert!(!history.contains(SECRET));
    let filtered = cli.ok(&["history", "--provider", "cyberfile"], "")?;
    assert!(filtered.contains("Demo_Video_-_Part_One.mp4"), "{filtered}");
    assert!(filtered.contains("secret.bin"), "{filtered}");
    let other = cli.ok(&["history", "--provider", "filester"], "")?;
    assert!(!other.contains("secret.bin"), "{other}");
    for entry in walk(&cli.state) {
        let bytes = fs::read(&entry).unwrap_or_default();
        assert!(
            !bytes.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()),
            "password persisted in {}",
            entry.display()
        );
    }
    Ok(())
}

#[test]
fn paste_expand_promote_interrupt_resume_and_history() -> TestResult {
    let server = serve()?;
    let dir = tempfile::tempdir()?;
    let cli = Cli {
        state: dir.path().join("state"),
        cwd: dir.path().join("downloads"),
        port: server.port,
    };
    fs::create_dir_all(&cli.cwd)?;
    let file_pw = passwords(&["https://cyberfile.me/Pw01"]);
    paste_and_expand(&cli, &server.seen)?;
    let fil1 = check_and_promote(&cli, &file_pw)?;
    interrupt_and_resume(&cli, &server.seen, &file_pw)?;
    duplicates_history_and_secrets(&cli, &fil1)
}
