use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    process::{Child, Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

const TIMEOUT: Duration = Duration::from_secs(20);

struct Drain(Child);

impl Drop for Drain {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drain {
    fn interrupt(mut self) -> io::Result<()> {
        self.0.kill()?;
        assert!(!self.0.wait()?.success());
        Ok(())
    }

    fn finish(mut self) -> io::Result<()> {
        let deadline = Instant::now() + TIMEOUT;
        while Instant::now() < deadline {
            if let Some(status) = self.0.try_wait()? {
                assert!(status.success(), "start exited with {status}");
                return Ok(());
            }
            thread::sleep(Duration::from_millis(10));
        }
        Err(io::ErrorKind::TimedOut.into())
    }
}

struct Journey {
    root: TempDir,
    server: TcpListener,
}

impl Journey {
    fn collect(paths: &[&str]) -> io::Result<Self> {
        let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        server.set_nonblocking(true)?;
        let base = format!("http://{}/files/", server.local_addr()?);
        let root = tempfile::tempdir()?;
        let mut input = fs::File::create(root.path().join("index.html"))?;
        for path in paths {
            writeln!(input, r#"<a href="{path}">download</a>"#)?;
        }
        drop(input);
        let journey = Self { root, server };
        journey.run(&["grab", "index.html", "--base", &base])?;
        assert_eq!(journey.run(&["links"])?.lines().count(), paths.len());
        Ok(journey)
    }

    fn cli(&self) -> Command {
        let mut cli = Command::new(env!("CARGO_BIN_EXE_jd-cli"));
        cli.current_dir(self.root.path())
            .args(["--state", "state"])
            .stdin(Stdio::null());
        cli
    }

    fn run(&self, args: &[&str]) -> io::Result<String> {
        let Output {
            status,
            stdout,
            stderr,
        } = self.cli().args(args).output()?;
        assert!(
            status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&stderr)
        );
        String::from_utf8(stdout).map_err(io::Error::other)
    }

    fn states(&self, expected: &[&str]) -> io::Result<()> {
        let list = self.run(&["list"])?;
        assert_eq!(list.lines().count(), expected.len(), "{list}");
        for (id, (line, state)) in list.lines().zip(expected).enumerate() {
            assert!(line.starts_with(&format!("{} {state} ", id + 1)), "{list}");
        }
        Ok(())
    }

    fn wait_for_progress(&self, expected: &str) -> io::Result<()> {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let status = self.run(&["status"])?;
            if status.lines().any(|line| line.starts_with(expected)) {
                return Ok(());
            }
            assert!(
                Instant::now() < deadline,
                "waiting for {expected}: {status}"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn start(&self) -> io::Result<Drain> {
        self.cli()
            .args(["start", "--jobs", "1"])
            .stdout(Stdio::null())
            .spawn()
            .map(Drain)
    }

    fn request(&self, path: &str) -> io::Result<TcpStream> {
        let deadline = Instant::now() + TIMEOUT;
        let mut socket = loop {
            match self.server.accept() {
                Ok((socket, _)) => break socket,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(e) => return Err(e),
            }
        };
        socket.set_nonblocking(false)?;
        socket.set_read_timeout(Some(TIMEOUT))?;
        socket.set_write_timeout(Some(TIMEOUT))?;
        let mut lines = BufReader::new(&socket).lines();
        assert_eq!(
            lines.next().transpose()?,
            Some(format!("GET /files/{path} HTTP/1.1"))
        );
        for line in lines {
            if line?.is_empty() {
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\n"
                )?;
                return Ok(socket);
            }
        }
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

#[test]
fn partial_promotion_recovers_a_name_collision_after_inbox_and_package_edits() -> io::Result<()> {
    let app = Journey::collect(&["en/readme.txt", "fr/readme.txt", "index.bin"])?;
    app.run(&["add-package", "docs", "--folder", "original"])?;
    let promotion = app
        .cli()
        .args(["add-links", "all", "--package", "docs"])
        .output()?;
    assert_eq!(promotion.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&promotion.stderr).contains("link 2:"));
    app.states(&["Queued", "Queued"])?;
    app.run(&["remove-links", "1,3"])?;
    assert!(app.run(&["links"])?.trim().ends_with("/fr/readme.txt"));
    app.run(&[
        "edit-package",
        "docs",
        "--name",
        "manuals",
        "--folder",
        "translated",
    ])?;
    app.run(&["add-links", "all", "--package", "manuals"])?;
    app.run(&["remove-links", "all"])?;
    assert_eq!(app.run(&["links"])?, "");

    let drain = app.start()?;
    app.request("en/readme.txt")?.write_all(b"text")?;
    app.request("index.bin")?.write_all(b"\x00idx")?;
    app.request("fr/readme.txt")?.write_all(b"lire")?;
    drain.finish()?;
    app.states(&["Completed", "Completed", "Completed"])?;
    let root = app.root.path();
    assert_eq!(fs::read(root.join("original/readme.txt"))?, b"text");
    assert_eq!(fs::read(root.join("original/index.bin"))?, b"\x00idx");
    assert_eq!(fs::read(root.join("translated/readme.txt"))?, b"lire");
    Ok(())
}

#[test]
fn killed_batch_recovers_publication_and_honors_pending_controls() -> io::Result<()> {
    let app = Journey::collect(&["done", "partial", "later", "never"])?;
    app.run(&["add-links", "all"])?;
    let root = app.root.path();
    let drain = app.start()?;
    app.request("done")?.write_all(b"done")?;
    let mut partial = app.request("partial")?;
    partial.write_all(b"x")?;
    app.wait_for_progress("2 Running 1/4 ")?;
    assert!(!root.join("partial").try_exists()?);
    assert_eq!(fs::read(root.join("done"))?, b"done");
    assert!(app.run(&["pause", "3"])?.contains("requested"));
    assert!(app.run(&["cancel", "4"])?.contains("requested"));
    drain.interrupt()?;
    drop(partial);

    app.states(&["Completed", "Queued", "Paused", "Cancelled"])?;
    assert!(!root.join("partial").try_exists()?);
    let restarted = app.start()?;
    app.request("partial")?.write_all(b"full")?;
    restarted.finish()?;
    app.states(&["Completed", "Completed", "Paused", "Cancelled"])?;
    assert_eq!(fs::read(root.join("partial"))?, b"full");
    assert!(!root.join("later").try_exists()?);
    app.run(&["resume", "3"])?;
    let resumed = app.start()?;
    app.request("later")?.write_all(b"last")?;
    resumed.finish()?;
    app.states(&["Completed", "Completed", "Completed", "Cancelled"])?;
    assert_eq!(fs::read(root.join("done"))?, b"done");
    assert_eq!(fs::read(root.join("later"))?, b"last");
    assert!(!root.join("never").try_exists()?);
    Ok(())
}
