use jd_download::publish::{Collision, NameError, PublishErrorKind, publish, validate_name};
use std::error::Error;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::sync::Barrier;
use tempfile::{NamedTempFile, tempdir};

#[test]
fn rejects_paths_streams_and_nonportable_leaves() {
    for name in [
        "",
        " ",
        ".",
        "..",
        "../escape",
        "..\\escape",
        "a/b",
        "a\\b",
        "a/",
        "/root",
        r"C:drive",
        r"C:\absolute",
        r"\\share\file",
        r"\\?\C:\device",
        "a:stream:$DATA",
        " start",
        "end.",
        "end ",
        "hidden\u{202e}txt.exe",
        "a\u{2066}b",
    ] {
        assert!(validate_name(name).is_err(), "{name:?}");
    }
    for c in ('\0'..='\u{1f}')
        .chain('\u{7f}'..='\u{9f}')
        .chain("<>:\"/\\|?*".chars())
    {
        for name in [format!("{c}x"), format!("x{c}y"), format!("x{c}")] {
            assert!(validate_name(&name).is_err(), "{name:?}");
        }
    }
}

#[test]
fn rejects_devices_even_with_extensions_and_padding() {
    let devices = ["con", "pRn", "aUx", "Nul", "CONin$", "ConOUT$", "clock$"];
    let ports = ["CoM", "lPt"]
        .into_iter()
        .flat_map(|prefix| "0123456789¹²³".chars().map(move |n| format!("{prefix}{n}")));
    for device in devices.map(String::from).into_iter().chain(ports) {
        for tail in ["", ".log", "   .log.old", "..dat"] {
            let name = format!("{device}{tail}");
            assert_eq!(validate_name(&name), Err(NameError::Reserved), "{name:?}");
        }
    }
}

#[test]
fn portable_names_and_component_length_in_utf8_bytes() {
    for name in [
        ".env",
        "..cache",
        "a..b",
        "文 件 🦀.log",
        "AUXiliary",
        "com10",
        "backup.nul",
        "100%20",
    ] {
        assert_eq!(validate_name(name), Ok(()), "{name:?}");
    }
    for unit in ["x", "ä", "文", "🦀"] {
        for bytes in 250..=260 {
            let name = unit.repeat(bytes / unit.len()) + &"x".repeat(bytes % unit.len());
            assert_eq!(
                validate_name(&name),
                if bytes <= 255 {
                    Ok(())
                } else {
                    Err(NameError::TooLong)
                }
            );
        }
    }
}

type TestResult = Result<(), Box<dyn Error>>;

fn sealed(dir: &Path, data: &[u8]) -> io::Result<NamedTempFile> {
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    Ok(file)
}

#[test]
fn retry_after_rejection_and_collision_publishes_exact_bytes() -> TestResult {
    let root = tempdir()?;
    let dir = root.path().join("downloads");
    fs::create_dir(&dir)?;
    let bytes = b"\0complete\xff\n";
    let file = sealed(&dir, bytes)?;
    let staging = file.path().to_owned();
    let err = publish(file, "../outside", Collision::Fail)
        .err()
        .ok_or("unexpected publication")?;
    assert!(matches!(err.kind, PublishErrorKind::InvalidName(_)));
    assert!(!root.path().join("outside").try_exists()?);
    let first = dir.join("data.bin");
    fs::write(&first, b"original")?;
    let err = publish(err.file, "data.bin", Collision::Fail)
        .err()
        .ok_or("unexpected publication")?;
    assert!(matches!(err.kind, PublishErrorKind::Occupied { path, attempts: 1 } if path == first));
    assert_eq!(err.file.path(), staging);
    assert_eq!(fs::read(&staging)?, bytes);
    let path = publish(err.file, "data.bin", Collision::Numbered { max_suffix: 1 })?;
    assert_eq!(path, dir.join("data (1).bin"));
    assert_eq!(fs::read(path)?, bytes);
    assert_eq!(fs::read(first)?, b"original");
    assert!(!staging.try_exists()?);
    Ok(())
}

#[test]
fn numbered_prefers_original_then_first_gap_before_final_extension() -> TestResult {
    let dir = tempdir()?;
    for (name, expected) in [
        ("readme", "readme (2)"),
        (".env", ".env (2)"),
        (".env.local", ".env (2).local"),
        ("文.tar.gz", "文.tar (2).gz"),
        ("a..jpg", "a. (2).jpg"),
    ] {
        let policy = Collision::Numbered { max_suffix: 4 };
        let first = publish(sealed(dir.path(), b"a")?, name, policy)?;
        assert_eq!(first, dir.path().join(name));
        fs::write(dir.path().join(expected.replace("(2)", "(1)")), b"b")?;
        fs::write(dir.path().join(expected.replace("(2)", "(3)")), b"c")?;
        let chosen = publish(sealed(dir.path(), b"")?, name, policy)?;
        assert_eq!(chosen, dir.path().join(expected));
        assert_eq!(fs::read(chosen)?, b"");
    }
    Ok(())
}

#[test]
fn inclusive_budget_and_cleanup_on_abandonment() -> TestResult {
    let dir = tempdir()?;
    let name = "report.txt";
    for i in 0..=101_u16 {
        let leaf = if i == 0 {
            name.to_owned()
        } else {
            format!("report ({i}).txt")
        };
        let target = dir.path().join(leaf);
        fs::write(&target, i.to_le_bytes())?;
        if [0, 1, 2, 9, 10, 99, 100, 101].contains(&i) {
            let file = sealed(dir.path(), b"discard")?;
            let staging = file.path().to_owned();
            let err = publish(file, name, Collision::Numbered { max_suffix: i })
                .err()
                .ok_or("unexpected publication")?;
            assert!(
                matches!(&err.kind, PublishErrorKind::Occupied { path, attempts } if *path == target && *attempts == u32::from(i)+1)
            );
            drop(err);
            assert!(!staging.try_exists()?);
        }
        assert_eq!(fs::read(target)?, i.to_le_bytes());
    }
    Ok(())
}

#[test]
fn suffix_too_long_does_not_truncate_or_publish() -> TestResult {
    let dir = tempdir()?;
    let name = "文".repeat(84);
    assert_eq!(name.len(), 252);
    let target = dir.path().join(&name);
    fs::write(&target, b"old")?;
    let err = publish(
        sealed(dir.path(), b"new")?,
        &name,
        Collision::Numbered {
            max_suffix: u16::MAX,
        },
    )
    .err()
    .ok_or("unexpected publication")?;
    assert!(matches!(
        err.kind,
        PublishErrorKind::InvalidName(NameError::TooLong)
    ));
    assert_eq!(fs::read(target)?, b"old");
    assert_eq!(fs::read(err.file.path())?, b"new");
    Ok(())
}

#[cfg(unix)]
#[test]
fn unavailable_parent_is_not_a_collision_and_can_be_restored() -> TestResult {
    let root = tempdir()?;
    let dir = root.path().join("dir");
    let moved = root.path().join("away");
    fs::create_dir(&dir)?;
    let file = sealed(&dir, b"retry")?;
    fs::rename(&dir, &moved)?;
    let err = publish(file, "leaf", Collision::Numbered { max_suffix: 8 })
        .err()
        .ok_or("unexpected publication")?;
    assert!(
        matches!(&err.kind, PublishErrorKind::Io { path, source } if *path == dir.join("leaf") && source.kind() == io::ErrorKind::NotFound)
    );
    assert!(err.source().is_some());
    fs::rename(moved, &dir)?;
    let path = publish(err.file, "leaf", Collision::Fail)?;
    assert_eq!(fs::read(path)?, b"retry");
    Ok(())
}

#[cfg(unix)]
#[test]
fn existing_links_dangling_links_and_directories_are_occupied() -> TestResult {
    use std::os::unix::fs::symlink;
    let dir = tempdir()?;
    let path = dir.path();
    fs::write(path.join("original"), b"safe")?;
    symlink("original", path.join("leaf"))?;
    symlink("absent", path.join("leaf (1)"))?;
    fs::create_dir(path.join("leaf (2)"))?;
    let result = publish(
        sealed(path, b"new")?,
        "leaf",
        Collision::Numbered { max_suffix: 3 },
    )?;
    assert_eq!(result, path.join("leaf (3)"));
    assert_eq!(fs::read_link(path.join("leaf"))?, Path::new("original"));
    assert_eq!(fs::read_link(path.join("leaf (1)"))?, Path::new("absent"));
    assert!(path.join("leaf (2)").is_dir());
    assert_eq!(fs::read(path.join("original"))?, b"safe");
    assert!(!path.join("absent").try_exists()?);
    Ok(())
}

#[test]
fn simultaneous_contenders_never_replace_a_winner() -> TestResult {
    let dir = tempdir()?;
    let gate = Barrier::new(12);
    for (policy, slots) in [
        (Collision::Fail, 1),
        (Collision::Numbered { max_suffix: 5 }, 6),
    ] {
        let files = (0..12_u8)
            .map(|id| sealed(dir.path(), &[id; 8192]))
            .collect::<io::Result<Vec<_>>>()?;
        let name = format!("shared-{slots}.bin");
        std::thread::scope(|scope| -> TestResult {
            let workers = files
                .into_iter()
                .map(|file| {
                    scope.spawn(|| {
                        gate.wait();
                        publish(file, &name, policy)
                    })
                })
                .collect::<Vec<_>>();
            let mut wins = 0;
            for (id, worker) in (0..12_u8).zip(workers) {
                match worker.join().map_err(|_| "worker failed")? {
                    Ok(path) => {
                        wins += 1;
                        assert_eq!(fs::read(path)?, [id; 8192]);
                    }
                    Err(err) => {
                        assert!(matches!(err.kind, PublishErrorKind::Occupied { .. }));
                        assert_eq!(fs::read(err.file.path())?, [id; 8192]);
                    }
                }
            }
            assert_eq!(wins, slots);
            Ok(())
        })?;
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn trusted_parent_is_never_reconstructed_from_lossy_text() -> TestResult {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let root = tempdir()?;
    let leaf = OsStr::from_bytes(b"dir\xff");
    assert_eq!(
        root.path()
            .join(leaf)
            .join("part")
            .with_file_name("archive.zip"),
        root.path().join(leaf).join("archive.zip")
    );
    let dir = if cfg!(target_vendor = "apple") {
        root.path().join("dir-e\u{301}-日本語")
    } else {
        root.path().join(leaf)
    };
    fs::create_dir(&dir)?;
    let file = sealed(&dir, b"contents")?;
    let chosen = publish(file, "archive.zip", Collision::Fail)?;
    assert_eq!(chosen, dir.join("archive.zip"));
    assert_eq!(fs::read(chosen)?, b"contents");
    Ok(())
}
