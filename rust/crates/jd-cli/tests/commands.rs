#[path = "../src/commands.rs"]
mod commands;

use commands::{Command, Error, Meter, parse};
use std::ffi::OsString;

fn parsed(items: &[&str]) -> Result<commands::Args, Error> {
    parse(items.iter().map(OsString::from))
}

#[test]
fn parses_state_and_add_defaults() -> Result<(), Error> {
    let args = parsed(&["--state", "/tmp/state", "add", "https://example.test/a.bin"])?;
    assert_eq!(args.root, std::path::Path::new("/tmp/state"));
    match args.command {
        Command::Add {
            url,
            output,
            digest,
        } => {
            assert_eq!(url, "https://example.test/a.bin");
            assert_eq!(output, std::path::Path::new("a.bin"));
            assert!(digest.is_none());
        }
        _ => return Err(Error::Usage),
    }
    Ok(())
}

#[test]
fn parses_all_controls_and_limits() -> Result<(), Error> {
    assert!(matches!(
        parsed(&["start", "--jobs", "8", "--per-host", "2"])?.command,
        Command::Start {
            jobs: 8,
            per_host: 2
        }
    ));
    assert!(matches!(
        parsed(&["pause", "42"])?.command,
        Command::Pause(42)
    ));
    assert!(matches!(
        parsed(&["resume", "42"])?.command,
        Command::Resume(42)
    ));
    assert!(matches!(
        parsed(&["cancel", "42"])?.command,
        Command::Cancel(42)
    ));
    assert!(matches!(
        parsed(&["start"])?.command,
        Command::Start {
            jobs: 3,
            per_host: 1
        }
    ));
    assert!(parsed(&["start", "--jobs", "0"]).is_err());
    assert!(parsed(&["start", "--jobs", "257"]).is_err());
    Ok(())
}

#[test]
fn rejects_unsafe_urls_and_paths() {
    for input in [
        &["add", "ftp://example.test/a"][..],
        &["add", "https://user@example.test/a"][..],
        &["add", "https://example.test/a?token=secret"][..],
        &["add", "https://example.test/../a"][..],
        &["add", "https://example.test/.hidden"][..],
    ] {
        assert!(parsed(input).is_err(), "accepted {input:?}");
    }
    assert!(parsed(&["add", "https://example.test/a", "--output", "bad/name:"]).is_err());
    assert!(parsed(&["list", "extra"]).is_err());
}

#[test]
fn accepts_digest_and_meter_updates_without_panicking() -> Result<(), Error> {
    let args = parsed(&[
        "add",
        "https://example.test/a",
        "--sha256",
        "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "--output",
        "out.bin",
    ])?;
    assert!(matches!(
        args.command,
        Command::Add {
            digest: Some(_),
            ..
        }
    ));
    let mut meter = Meter::new(7, 100, 0);
    meter.update(25);
    meter.update(75);
    Ok(())
}
