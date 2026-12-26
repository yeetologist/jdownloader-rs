mod support {
    pub mod loopback;
}

use serde_json::Value;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::Ordering,
    thread,
    time::Duration,
};
use support::loopback::{SCALE, Seen, bad, media, serve};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Cli {
    state: PathBuf,
    cwd: PathBuf,
    port: u16,
}

impl Cli {
    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_jd-cli"));
        c.current_dir(&self.cwd)
            .env("JD_XFS_LOOPBACK_PORT", self.port.to_string())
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

    fn code(&self, args: &[&str], input: &str) -> io::Result<Option<i32>> {
        Ok(self.run(args, input)?.status.code())
    }

    fn rows(&self) -> TestResult<Vec<Value>> {
        let listing: Value = serde_json::from_str(&self.ok(&["links", "--json"], "")?)?;
        Ok(listing["links"].as_array().ok_or_else(bad)?.clone())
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

fn row<'a>(rows: &'a [Value], id: &str) -> Vec<&'a Value> {
    rows.iter().filter(|r| r["route"]["id"] == id).collect()
}

fn paste_aliases_and_unsupported(cli: &Cli, seen: &Seen) -> TestResult {
    let pasted = "get https://uploadrar.com/urfile000001 or https://www.uploadrar.net/urfile000001/synthetic-archive.rar.html\n\
                  https://uploadrar.com/embed-urfile000001.html https://lulu.st/lufile000001 https://luluvdo.com/e/lufile000001\n\
                  https://katfile.biz/kffile000001 https://katfile.biz/users/synthuser\n";
    let collected = cli.ok(&["grab", "-"], pasted)?;
    assert!(collected.contains("Collected"), "{collected}");
    let rows = cli.rows()?;
    assert_eq!(row(&rows, "uploadrar.com://urfile000001").len(), 1);
    assert_eq!(row(&rows, "lulustream.com://lufile000001").len(), 1);
    assert_eq!(row(&rows, "katfile.com://kffile000001").len(), 1);
    let lookalike = rows
        .iter()
        .find(|r| r["url"] == "https://katfile.biz/users/synthuser")
        .ok_or_else(bad)?;
    assert_eq!(lookalike["route"]["provider"], "direct");
    assert!(seen.media_paths.lock().map_err(|_| bad())?.is_empty());
    let again = cli.ok(&["grab", "-"], "https://cloud.getpczone.com/urfile000001\n")?;
    assert!(again.contains("Collected 0 new links"), "{again}");
    Ok(())
}

fn expand_folders(cli: &Cli) -> TestResult {
    let input = "https://katfile.com/users/synthuser\nhttps://katfile.com/users/brokenuser\nhttps://katfile.com/users/lockeduser\n";
    let out = cli.run(&["grab", "-", "--expand", "--json"], input)?;
    assert_eq!(
        out.status.code(),
        Some(83),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rows = cli.rows()?;
    let named = |id: &str| row(&rows, id).first().map(|r| r["meta"].clone());
    let inner = named("katfile.com://kfrow0000004").ok_or_else(bad)?;
    assert_eq!(inner["name"], "inner.iso");
    assert_eq!(inner["size"], 2_000_000_000_u64);
    assert_eq!(inner["package"], "Synth Pack/Sub Pack");
    assert_eq!(inner["provider"], "katfile");
    let second = named("katfile.com://kfrow0000002").ok_or_else(bad)?;
    assert_eq!(second["name"], "second-part.rar");
    assert!(
        named("katfile.com://kfrow0000006").is_some(),
        "good rows kept beside failures"
    );
    let locked = row(&rows, "katfile.com://users/lockeduser");
    assert_eq!(locked.len(), 1);
    assert_eq!(locked[0]["meta"]["availability"], "error");
    assert_eq!(locked[0]["meta"]["restriction"], "account");
    let files = rows
        .iter()
        .filter(|r| {
            r["route"]["id"]
                .as_str()
                .is_some_and(|i| i.starts_with("katfile.com://kfrow"))
        })
        .count();
    assert_eq!(files, 6);
    let retry = cli.run(
        &["grab", "-", "--expand"],
        "https://katfile.com/users/synthuser\n",
    )?;
    assert!(retry.status.success());
    assert!(String::from_utf8_lossy(&retry.stdout).contains("Collected 0 new links"));
    Ok(())
}

fn checks_and_restrictions(cli: &Cli) -> TestResult {
    let ur = cli.link_id("/urfile000001")?;
    let check = cli.ok(&["check", &ur], "")?;
    assert!(check.contains("available=true"), "{check}");
    assert!(
        check.contains("length=1572864") && check.contains("filename=synthetic-archive.rar"),
        "{check}"
    );
    cli.ok(&["grab", "-"], "https://katfile.com/kfprem000003\nhttps://katfile.com/kfgone000002\nhttps://lulustream.com/lunova000003\nhttps://katfile.com/kfchal000005\n")?;
    assert_eq!(
        cli.code(&["check", &cli.link_id("/kfprem000003")?], "")?,
        Some(81)
    );
    assert_eq!(
        cli.code(&["check", &cli.link_id("/kfchal000005")?], "")?,
        Some(82)
    );
    assert!(
        cli.ok(&["check", &cli.link_id("/kfgone000002")?], "")?
            .contains("available=false")
    );
    assert_eq!(
        cli.code(&["add-link", &cli.link_id("/kfprem000003")?], "")?,
        Some(81)
    );
    assert_eq!(
        cli.code(&["add-link", &cli.link_id("/kfgone000002")?], "")?,
        Some(74)
    );
    Ok(())
}

fn promote_interrupt_resume(cli: &Cli, seen: &Seen) -> TestResult {
    for needle in ["/urfile000001", "/lufile000001", "/kffile000001"] {
        cli.ok(&["add-link", &cli.link_id(needle)?], "")?;
    }
    let mut first = cli
        .command(&["start", "--connections", "1"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    for _ in 0..1000 {
        if seen.interrupted.load(Ordering::SeqCst) {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(seen.interrupted.load(Ordering::SeqCst));
    thread::sleep(Duration::from_millis(300));
    first.kill()?;
    first.wait()?;
    cli.ok(&["add-link", &cli.link_id("/lunova000003")?], "")?;
    let out = cli.run(&["start", "--connections", "4"], "")?;
    assert!(
        !out.status.success(),
        "unsupported stream-only video must fail clearly"
    );
    let files = [
        ("synthetic-archive.rar", 4096),
        ("kat-synthetic.7z", 3000),
        ("Synthetic Clip.mp4", 5000),
    ];
    for (name, len) in files {
        assert_eq!(fs::read(cli.cwd.join(name))?, media(len * SCALE), "{name}");
    }
    assert!(!cli.cwd.join("Stream Only.mp4").exists());
    let resumed = seen.resumed_from.lock().map_err(|_| bad())?.clone();
    assert!(resumed.iter().any(|s| *s > 0), "restarted from zero");
    let active = seen.active.lock().map_err(|_| bad())?;
    let kat = active
        .get("/d/kfsynthabc01/kat-synthetic.7z")
        .ok_or_else(bad)?;
    assert_eq!(kat.1, 1, "KatFile is limited to one connection");
    Ok(())
}

fn history(cli: &Cli) -> TestResult {
    let all = cli.ok(&["history"], "")?;
    assert_eq!(all.matches("Completed").count(), 3, "{all}");
    let ur = cli.ok(&["history", "--provider", "uploadrar"], "")?;
    assert!(
        ur.contains("synthetic-archive.rar") && !ur.contains("kat-synthetic.7z"),
        "{ur}"
    );
    let lulu = cli.ok(&["history", "--provider", "lulustream"], "")?;
    assert!(lulu.contains("Synthetic Clip.mp4"), "{lulu}");
    Ok(())
}

fn walk(root: &Path) -> usize {
    fs::read_dir(root).map_or(0, |d| d.flatten().count())
}

#[test]
fn paste_expand_check_promote_interrupt_resume_and_history() -> TestResult {
    let server = serve("xfs")?;
    let dir = tempfile::tempdir()?;
    let cli = Cli {
        state: dir.path().join("state"),
        cwd: dir.path().join("downloads"),
        port: server.port,
    };
    fs::create_dir_all(&cli.cwd)?;
    paste_aliases_and_unsupported(&cli, &server.seen)?;
    expand_folders(&cli)?;
    checks_and_restrictions(&cli)?;
    assert_eq!(walk(&cli.cwd), 0, "checks must not write content");
    promote_interrupt_resume(&cli, &server.seen)?;
    history(&cli)
}
