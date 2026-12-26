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
            connections: 1,
            extract: false,
            ..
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
            per_host: 3,
            connections: 1,
            extract: false,
            ..
        }
    ));
    assert!(matches!(
        parsed(&["start", "--per-host", "1"])?.command,
        Command::Start {
            jobs: 3,
            per_host: 1,
            ..
        }
    ));
    assert!(matches!(
        parsed(&["start", "--extract", "--jobs", "2"])?.command,
        Command::Start {
            extract: true,
            jobs: 2,
            ..
        }
    ));
    assert!(parsed(&["start", "--extract", "--extract"]).is_err());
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
        matches!(parsed(&["grab","-","--base","https://example.test/"])?.command,Command::Grab{input,base:Some(base),expand:false,selected:false,json:false} if input==std::path::Path::new("-") && base.host_str()==Some("example.test"))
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
fn only_explicit_supported_pages_enable_remote_collection() -> Result<(), Error> {
    assert!(
        matches!(parsed(&["grab","https://bunkr.cr/a/Example"])?.command,Command::RemotePage(url) if url.path()=="/a/Example")
    );
    assert!(matches!(
        parsed(&["grab", "https://bunkr.cr/f/Example"])?.command,
        Command::RemotePage(_)
    ));
    assert!(matches!(
        parsed(&["add", "https://bunkr.cr/f/Example"])?.command,
        Command::Add { output: None, .. }
    ));
    assert!(matches!(
        parsed(&["grab", "https://gofile.io/d/Example"])?.command,
        Command::RemotePage(_)
    ));
    assert!(parsed(&["grab", "https://gofile.io/d/Example/file/id/name"]).is_err());
    assert!(parsed(&["grab", "https://other.test/a/Example"]).is_err());
    assert!(parsed(&["grab", "https://bunkr.cr/a/Example?token=x"]).is_err());
    assert!(matches!(
        parsed(&["grab", "-", "--expand", "--base", "https://example.test/"])?.command,
        Command::Grab {
            expand: true,
            base: Some(_),
            ..
        }
    ));
    assert!(parsed(&["grab", "-", "--expand", "--expand"]).is_err());
    assert!(
        parsed(&[
            "grab",
            "-",
            "--base",
            "https://a.test/",
            "--base",
            "https://b.test/"
        ])
        .is_err()
    );
    Ok(())
}

#[test]
fn parses_batch_operations_and_rejects_mixed_options() -> Result<(), Error> {
    assert!(
        matches!(parsed(&["add-links","2-4","--package","docs"])?.command,Command::Promote{selection,package:Some(p)} if selection=="2-4" && p=="docs")
    );
    assert!(
        matches!(parsed(&["edit-package","docs","--name","files","--priority","-2"])?.command,Command::Edit{name,rename:Some(rename),priority:Some(-2),folder:None} if name=="docs" && rename=="files")
    );
    assert!(matches!(
        parsed(&["serve", "0", "--start"])?.command,
        Command::Serve {
            port: 0,
            start: true
        }
    ));
    for args in [
        &["edit-package", "docs"][..],
        &["add-package", "docs", "--name", "oops"],
        &["serve", "65536"],
        &["serve", "8080", "--public"],
        &["add-links", "all", "--output", "one"],
        &["check", "0"],
        &["extract", "file.zip"],
        &["download-temporary", "https://example.test/secret"],
    ] {
        assert!(parsed(args).is_err());
    }
    Ok(())
}

#[test]
fn passes_resource_and_selection_arguments_intact() -> Result<(), Error> {
    use std::path::Path;
    assert!(
        matches!(parsed(&["links","text:zip"])?.command,Command::Links(Some(spec)) if spec=="text:zip")
    );
    assert!(matches!(
        parsed(&["check", "7"])?.command,
        Command::Check(7)
    ));
    assert!(
        matches!(parsed(&["remove-links","3-8"])?.command,Command::RemoveLinks(spec) if spec=="3-8")
    );
    assert!(
        matches!(parsed(&["remove-package","My files"])?.command,Command::RemovePackage(name) if name=="My files")
    );
    assert!(
        matches!(parsed(&["restore-filtered","1,3"])?.command,Command::RestoreFiltered(spec) if spec=="1,3")
    );
    assert!(matches!(parsed(&["filtered"])?.command, Command::Filtered));
    assert!(matches!(
        parsed(&["clear-filtered"])?.command,
        Command::ClearFiltered
    ));
    assert!(matches!(
        parsed(&["unbind", "5"])?.command,
        Command::Unbind(5)
    ));
    assert!(
        matches!(parsed(&["extract","data.zip","folder"])?.command,Command::Extract{source,dest,options} if source==Path::new("data.zip") && dest==Path::new("folder") && options==jd_download::archive::Options::default())
    );
    assert!(
        matches!(parsed(&["extract","a.7z.001","out","--password","x","--password","y","--existing","rename","--delete-archive"])?.command,Command::Extract{options,..} if options.passwords==["x","y"] && options.existing==jd_download::archive::Existing::Rename && options.cleanup==jd_download::archive::Cleanup::DeleteArchive)
    );
    for bad in [
        &["extract", "a.zip", "out", "--existing", "overwrite"][..],
        &["extract", "a.zip", "out", "--password", ""],
        &[
            "extract",
            "a.zip",
            "out",
            "--existing",
            "skip",
            "--existing",
            "skip",
        ],
        &[
            "extract",
            "a.zip",
            "out",
            "--delete-archive",
            "--delete-archive",
        ],
    ] {
        assert!(parsed(bad).is_err());
    }
    assert!(
        matches!(parsed(&["download-temporary","--output","new.bin"])?.command,Command::Temporary(path) if path==Path::new("new.bin"))
    );
    Ok(())
}

#[test]
fn history_and_forget_have_strict_arguments() -> Result<(), Error> {
    assert!(matches!(parsed(&["history"])?.command, Command::History));
    assert!(matches!(
        parsed(&["forget", "7"])?.command,
        Command::Forget(7)
    ));
    assert!(parsed(&["history", "7"]).is_err());
    assert!(parsed(&["forget"]).is_err());
    assert!(parsed(&["forget", "0"]).is_err());
    assert!(parsed(&["forget", "1", "2"]).is_err());
    Ok(())
}

#[test]
fn parses_network_timeouts_and_retry_policy() -> Result<(), Error> {
    use std::time::Duration;
    let args = parsed(&[
        "start",
        "--connect-timeout",
        "4",
        "--stall-timeout",
        "7",
        "--retries",
        "9",
        "--retry-window",
        "60",
    ])?;
    let Command::Start {
        timeouts, retry, ..
    } = args.command
    else {
        return Err(Error::Usage);
    };
    assert_eq!(timeouts.connect, Duration::from_secs(4));
    assert_eq!(timeouts.stall, Duration::from_secs(7));
    assert_eq!(retry.max_attempts, 9);
    assert_eq!(retry.max_elapsed, Duration::from_secs(60));
    let Command::Start {
        timeouts, retry, ..
    } = parsed(&["start"])?.command
    else {
        return Err(Error::Usage);
    };
    assert_eq!(timeouts.stall, Duration::from_secs(30));
    assert_eq!(retry.max_attempts, 3);
    for bad in [
        &["start", "--stall-timeout", "0"][..],
        &["start", "--stall-timeout", "3601"],
        &["start", "--retries", "101"],
        &["start", "--retry-window", "86401"],
        &["start", "--retries", "2", "--retries", "2"],
        &["start", "--retries"],
        &["start", "--bogus", "1"],
    ] {
        assert!(parsed(bad).is_err(), "{bad:?}");
    }
    Ok(())
}

#[test]
fn logs_accepts_an_optional_job_filter() -> Result<(), Error> {
    assert!(matches!(parsed(&["logs"])?.command, Command::Logs(None)));
    assert!(matches!(
        parsed(&["logs", "7"])?.command,
        Command::Logs(Some(7))
    ));
    assert!(parsed(&["logs", "0"]).is_err());
    assert!(parsed(&["logs", "x"]).is_err());
    assert!(parsed(&["logs", "1", "2"]).is_err());
    Ok(())
}

#[test]
fn mirror_forwards_subcommand_arguments() -> Result<(), Error> {
    let Command::Mirror(args) = parsed(&["mirror", "list", "--json"])?.command else {
        return Err(Error::Usage);
    };
    assert_eq!(args.len(), 2);
    Ok(())
}

#[test]
fn parses_schedule_and_watch_subcommands() -> Result<(), Error> {
    let s = parsed(&["schedule", "list"])?;
    assert!(matches!(s.command, Command::Schedule(ref v) if v.len() == 1));
    let w = parsed(&["watch", "list"])?;
    assert!(matches!(w.command, Command::Watch(ref v) if v.len() == 1));
    Ok(())
}

#[test]
fn parses_rules_subcommand() -> Result<(), Error> {
    let args = parsed(&["--state", "/tmp/state", "rules", "list"])?;
    assert_eq!(args.root, std::path::Path::new("/tmp/state"));
    match args.command {
        Command::Rules(rest) => {
            assert_eq!(rest, vec![OsString::from("list")]);
        }
        _ => return Err(Error::Usage),
    }
    Ok(())
}

#[test]
fn start_defers_only_when_requested_once() -> Result<(), Error> {
    assert!(matches!(
        parsed(&["start"])?.command,
        Command::Start { defer: false, .. }
    ));
    assert!(matches!(
        parsed(&["start", "--defer", "--jobs", "2"])?.command,
        Command::Start {
            defer: true,
            jobs: 2,
            ..
        }
    ));
    assert!(parsed(&["start", "--defer", "--defer"]).is_err());
    Ok(())
}

#[test]
fn parses_extraction_subcommands() -> Result<(), Error> {
    let parsed = parsed(&["extraction", "run", "--passwords-stdin"])?;
    assert!(matches!(parsed.command, Command::Extraction(ref v) if v.len() == 2));
    Ok(())
}

#[test]
fn parses_collection_subcommand() -> Result<(), Error> {
    let args = parsed(&["collection", "explain", "3"])?;
    match args.command {
        Command::Collection(rest) => {
            assert_eq!(rest, vec![OsString::from("explain"), OsString::from("3")]);
        }
        _ => return Err(Error::Usage),
    }
    Ok(())
}

#[test]
fn parses_insights_subcommands() -> Result<(), Error> {
    let h = parsed(&["history", "--json"])?;
    assert!(matches!(h.command, Command::HistoryQuery(ref v) if v.len() == 1));
    let pr = parsed(&["profile", "list"])?;
    assert!(matches!(pr.command, Command::Profile(ref v) if v.len() == 1));
    let d = parsed(&["disk", "--json"])?;
    assert!(matches!(d.command, Command::Disk(ref v) if v.len() == 1));
    let tr = parsed(&["troubleshoot", "--json"])?;
    assert!(matches!(tr.command, Command::Troubleshoot(ref v) if v.len() == 1));
    Ok(())
}

#[test]
fn parses_retry_command() {
    let args = ["retry", "7"].into_iter().map(std::ffi::OsString::from);
    assert!(matches!(
        commands::parse(args).unwrap().command,
        commands::Command::Retry(7)
    ));
}

#[test]
fn parses_linkgrabber_json_and_media_items() -> Result<(), Error> {
    assert!(matches!(
        parsed(&["links", "--json"])?.command,
        Command::LinksJson
    ));
    assert!(matches!(
        parsed(&["links", "2-3"])?.command,
        Command::Links(Some(ref s)) if s == "2-3"
    ));
    assert!(matches!(
        parsed(&["grab", "-", "--expand", "--json"])?.command,
        Command::Grab {
            expand: true,
            json: true,
            ..
        }
    ));
    assert!(parsed(&["grab", "-", "--json", "--json"]).is_err());
    match parsed(&["media-items", "queue", "1-2"])?.command {
        Command::MediaItems(rest) => assert_eq!(rest.len(), 2),
        _ => return Err(Error::Usage),
    }
    Ok(())
}

#[test]
fn parses_attention_command() {
    let parsed = commands::parse(["attention", "--json"].into_iter().map(Into::into))
        .expect("parse attention");
    match parsed.command {
        commands::Command::Attention(args) => {
            assert_eq!(args, vec![std::ffi::OsString::from("--json")]);
        }
        _ => panic!("expected Attention command"),
    }
}
