mod support {
    pub mod loopback;
}

use std::{
    fmt::Write as _,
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

const FIL1_SHA256: &str = "379cdd7df5c9b8e70ebb3b2535045494b6e3d128480a8fb4b4eff8a6df0ba682";
const PW01_SHA256: &str = "7cc2d9540bb9cdb2bcda3383965fd693c045d83e90fff2130fbb40c5fb9d5d3c";
const SECRET: &str = "s3cret";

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
    let server = serve("cyberfile")?;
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
