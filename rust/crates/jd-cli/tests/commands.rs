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
            source: commands::Source::Url(url),
            output: Some(output),
            package: None,
            digest,
        } => {
            assert_eq!(url.as_str(), "https://example.test/a.bin");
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
            per_host: 2,
            connections: 1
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
            per_host: 1,
            connections: 1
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

#[test]
fn parses_collection_and_runtime_flags() -> Result<(), Error> {
    assert!(
        matches!(parsed(&["add-link","3","--package","files"])?.command,Command::Add{source:commands::Source::Link(3),package:Some(name),..} if name=="files")
    );
    assert!(
        matches!(parsed(&["grab","-","--base","https://example.test/"])?.command,Command::Grab{input,base:Some(base)} if input==std::path::Path::new("-") && base.host_str()==Some("example.test"))
    );
    assert!(
        matches!(parsed(&["add-package","docs","--priority","-4"])?.command,Command::Package{name,folder,priority:-4} if name=="docs" && folder==std::path::Path::new("."))
    );
    assert!(matches!(
        parsed(&["limit", "5MB", "--job", "7"])?.command,
        Command::Limit {
            rate: 5_000_000,
            job: Some(7)
        }
    ));
    assert!(parsed(&["start", "--jobs", "17", "--connections", "16"]).is_err());
    assert!(parsed(&["start", "--connections", "17"]).is_err());
    assert!(parsed(&["add-link", "0"]).is_err());
    Ok(())
}

#[test]
fn only_explicit_bunkr_pages_enable_remote_collection() -> Result<(), Error> {
    assert!(
        matches!(parsed(&["grab","https://bunkr.cr/a/Example"])?.command,Command::BunkrPage(url) if url.path()=="/a/Example")
    );
    assert!(matches!(
        parsed(&["grab", "https://bunkr.cr/f/Example"])?.command,
        Command::BunkrPage(_)
    ));
    assert!(matches!(
        parsed(&["add", "https://bunkr.cr/f/Example"])?.command,
        Command::Add { output: None, .. }
    ));
    assert!(parsed(&["grab", "https://other.test/a/Example"]).is_err());
    assert!(parsed(&["grab", "https://bunkr.cr/a/Example?token=x"]).is_err());
    Ok(())
}
