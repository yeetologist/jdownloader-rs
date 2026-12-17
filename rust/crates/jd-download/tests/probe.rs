use http::{
    Response,
    header::{
        ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_RANGE, ETAG, IF_RANGE, RANGE,
    },
};
use jd_download::{
    probe::{self, Body, Input, Probe},
    validators::Validator,
};
use jd_form::cancel::CancelToken;
use sha2::{Digest as _, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};

type Test = Result<(), Box<dyn std::error::Error>>;

fn body(bytes: &'static [u8]) -> Body {
    Box::new(bytes)
}

#[test]
fn negotiates_known_length_and_validator() -> Test {
    let result = probe::probe(|headers| {
        assert_eq!(headers[RANGE], "bytes=0-0");
        assert_eq!(headers[ACCEPT_ENCODING], "identity");
        Response::builder()
            .status(206)
            .header(CONTENT_RANGE, "bytes 0-0/7")
            .header(ETAG, "\"tag\"")
            .body(body(b"a"))
            .map_err(io::Error::other)
    })?;
    let Probe::Ranges {
        total, validator, ..
    } = result
    else {
        return Err("expected ranges".into());
    };
    assert_eq!(total, 7);
    assert_eq!(validator.if_range()?, "\"tag\"");
    Ok(())
}

#[test]
fn reuses_ignored_range_without_reading_body() -> Test {
    let mut requests = 0;
    let result = probe::probe(|_| {
        requests += 1;
        Ok(Response::new(body(b"original")))
    })?;
    let Probe::Full(mut full) = result else {
        return Err("expected full response".into());
    };
    assert_eq!(requests, 1);
    assert_eq!(io::read_to_string(full.body_mut())?, "original");
    Ok(())
}

#[test]
fn falls_back_once_without_usable_range_metadata() -> Test {
    for (status, range, tag) in [
        (206, "bytes 0-0/7", None),
        (206, "bytes 0-0/7", Some("W/\"tag\"")),
        (206, "bytes 0-0/*", Some("\"tag\"")),
        (416, "bytes */0", None),
    ] {
        let mut requests = 0;
        let result = probe::probe(|headers| {
            requests += 1;
            assert_eq!(headers[ACCEPT_ENCODING], "identity");
            if requests == 1 {
                let mut builder = Response::builder()
                    .status(status)
                    .header(CONTENT_RANGE, range);
                if let Some(value) = tag {
                    builder = builder.header(ETAG, value);
                }
                builder
                    .body(body(if status == 416 { b"error" } else { b"a" }))
                    .map_err(io::Error::other)
            } else {
                assert!(!headers.contains_key(RANGE));
                Ok(Response::new(body(b"")))
            }
        })?;
        assert!(matches!(result, Probe::Full(_)));
        assert_eq!(requests, 2);
    }
    Ok(())
}

#[test]
fn rejects_bad_status_framing_encoding_and_body_without_retry() {
    for (status, range, length, encoding, bytes) in [
        (206, "bytes 0-0/3", "1", "gzip", &b"x"[..]),
        (206, "bytes 1-1/3", "1", "identity", b"x"),
        (206, "bytes 0-1/3", "2", "identity", b"xx"),
        (206, "bytes 0-0/3", "2", "identity", b"x"),
        (206, "bytes 0-0/3", "1", "identity", b""),
        (206, "bytes 0-0/3", "1", "identity", b"xx"),
        (416, "bytes */1", "0", "identity", b""),
        (200, "bytes 0-0/3", "1", "identity", b"x"),
        (500, "invalid", "0", "identity", b""),
    ] {
        let mut attempts = 0;
        assert!(
            probe::probe(|_| {
                attempts += 1;
                Response::builder()
                    .status(status)
                    .header(CONTENT_RANGE, range)
                    .header(CONTENT_LENGTH, length)
                    .header(CONTENT_ENCODING, encoding)
                    .body(body(bytes))
                    .map_err(io::Error::other)
            })
            .is_err()
        );
        assert_eq!(attempts, 1);
    }
}

#[test]
fn bounds_probe_even_for_unending_response() {
    let result = probe::probe(|_| {
        Response::builder()
            .status(206)
            .header(CONTENT_RANGE, "bytes 0-0/3")
            .body(Box::new(io::repeat(0).take(1_000_000_000)) as Body)
            .map_err(io::Error::other)
    });
    assert!(matches!(result, Err(probe::Error::Range(_))));
}

fn input<'a>(
    dir: &'a Path,
    token: &'a CancelToken,
    total: u64,
    tag: &str,
) -> Result<Input<'a>, Box<dyn std::error::Error>> {
    let head = Response::builder().header(ETAG, tag).body(())?;
    Ok(Input {
        dir,
        total,
        token,
        validator: Validator::capture(head.status(), head.headers())?,
    })
}

fn partial(range: &str, tag: &str, data: Body) -> io::Result<probe::Response> {
    Response::builder()
        .status(206)
        .header(ETAG, tag)
        .header(CONTENT_RANGE, range)
        .body(data)
        .map_err(io::Error::other)
}

#[tokio::test]
async fn resumes_verified_prefix_without_expected_digest_and_reopens_complete_file() -> Test {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let token = CancelToken::default();
    let job = || input(dir, &token, 1_048_579, "\"a\"");
    let first = probe::resume(job()?, |headers| {
        assert_eq!(headers[IF_RANGE], "\"a\"");
        assert_eq!(headers[ACCEPT_ENCODING], "identity");
        if headers[RANGE] == "bytes=0-1048575" {
            partial(
                "bytes 0-1048575/1048579",
                "\"a\"",
                Box::new(io::repeat(42).take(1_048_576)),
            )
        } else {
            Err(io::Error::other("private"))
        }
    })
    .await;
    assert!(matches!(first, Err(probe::Error::Fetch)));
    let path = dir.join("sequential.part");
    assert_eq!(path.metadata()?.len(), 1_048_576);
    fs::File::options()
        .append(true)
        .open(&path)?
        .write_all(b"tail")?;
    for (total, tag) in [(1_048_579, "\"b\""), (1_048_580, "\"a\"")] {
        let changed = probe::resume(input(dir, &token, total, tag)?, |_| {
            Err(io::ErrorKind::Other.into())
        })
        .await;
        assert!(matches!(changed, Err(probe::Error::Changed)));
    }
    let digest = probe::resume(job()?, |headers| {
        assert_eq!(headers[RANGE], "bytes=1048576-1048578");
        partial("bytes 1048576-1048578/1048579", "\"a\"", body(b"end"))
    })
    .await?;
    let mut expected = vec![42; 1_048_576];
    expected.extend_from_slice(b"end");
    assert_eq!(
        digest.as_bytes().as_slice(),
        Sha256::digest(&expected).as_slice()
    );
    let mut data = Vec::new();
    probe::open(dir)?.read_to_end(&mut data)?;
    assert_eq!(data, expected);
    assert_eq!(
        probe::resume(job()?, |_| Err(io::ErrorKind::Other.into())).await?,
        digest
    );
    fs::File::options()
        .write(true)
        .open(path)?
        .write_all(b"bad")?;
    assert!(matches!(
        probe::resume(job()?, |_| Err(io::ErrorKind::Other.into())).await,
        Err(probe::Error::Integrity)
    ));
    fs::write(dir.join("keep"), b"other")?;
    probe::cleanup(dir)?;
    probe::cleanup(dir)?;
    assert_eq!(fs::read_dir(dir)?.count(), 1);
    assert!(probe::open(dir).is_err());
    Ok(())
}

#[tokio::test]
async fn rejects_unmatched_and_incomplete_segments_and_checks_disk_again() -> Test {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let token = CancelToken::default();
    let job = || input(dir, &token, 3, "\"a\"");
    for (range, tag, data) in [
        ("bytes 0-2/3", "\"b\"", &b"abc"[..]),
        ("bytes 0-2/4", "\"a\"", b"abc"),
        ("bytes 0-2/3", "\"a\"", b"ab"),
        ("bytes 0-2/3", "\"a\"", b"abcd"),
    ] {
        assert!(
            probe::resume(job()?, |_| partial(range, tag, body(data)))
                .await
                .is_err()
        );
        assert_eq!(probe::open(dir)?.metadata()?.len(), 0);
    }
    let changed = probe::resume(job()?, |_| Ok(Response::new(body(b"abc")))).await;
    assert!(matches!(changed, Err(probe::Error::Changed)));
    let corrupted = probe::resume(job()?, |_| {
        fs::write(dir.join("sequential.part"), b"unexpected")?;
        partial("bytes 0-2/3", "\"a\"", body(b"abc"))
    })
    .await;
    assert!(matches!(corrupted, Err(probe::Error::Integrity)));
    Ok(())
}

#[tokio::test]
async fn cancellation_never_advances_checkpoint() -> Test {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let token = CancelToken::default();
    let job = || input(dir, &token, 3, "\"a\"");
    let result = probe::resume(job()?, |_| {
        token.cancel();
        partial("bytes 0-2/3", "\"a\"", body(b"abc"))
    })
    .await;
    assert!(matches!(result, Err(probe::Error::Cancelled)));
    assert_eq!(probe::open(dir)?.metadata()?.len(), 0);
    assert!(matches!(
        probe::resume(job()?, |_| Err(io::ErrorKind::Other.into())).await,
        Err(probe::Error::Cancelled)
    ));
    Ok(())
}

#[tokio::test]
async fn streaming_range_checkpoints_without_requesting_each_block() -> Test {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let token = CancelToken::default();
    let job = || input(dir, &token, 2_097_155, "\"a\"");
    let mut positions = Vec::new();
    let first = probe::resume_stream(
        job()?,
        None,
        |headers| {
            assert_eq!(headers[RANGE], "bytes=0-2097154");
            assert_eq!(headers[IF_RANGE], "\"a\"");
            partial(
                "bytes 0-2097154/2097155",
                "\"a\"",
                Box::new(io::repeat(42).take(1_048_580)),
            )
        },
        |position| positions.push(position),
    )
    .await;
    assert!(first.is_err());
    assert_eq!(positions, [0, 1_048_576]);
    assert_eq!(probe::open(dir)?.metadata()?.len(), 1_048_576);
    positions.clear();
    let digest = probe::resume_stream(
        job()?,
        None,
        |headers| {
            assert_eq!(headers[RANGE], "bytes=1048576-2097154");
            assert_eq!(headers[IF_RANGE], "\"a\"");
            partial(
                "bytes 1048576-2097154/2097155",
                "\"a\"",
                Box::new(io::repeat(42).take(1_048_579)),
            )
        },
        |position| positions.push(position),
    )
    .await?;
    assert_eq!(positions, [1_048_576, 2_097_152, 2_097_155]);
    assert_eq!(
        digest.as_bytes().as_slice(),
        Sha256::digest(vec![42; 2_097_155]).as_slice()
    );
    Ok(())
}

#[tokio::test]
async fn stream_checks_provider_checksum_and_discards_bad_prefix() -> Test {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let token = CancelToken::default();
    for data in [b"xyz", b"abc"] {
        let result = probe::resume_stream(
            input(dir, &token, 3, "\"a\"")?,
            Some("900150983cd24fb0d6963f7d28e17f72"),
            |_| partial("bytes 0-2/3", "\"a\"", body(data)),
            |_| {},
        )
        .await;
        if data == b"xyz" {
            assert!(matches!(result, Err(probe::Error::Integrity)));
            assert!(probe::open(dir).is_err());
        } else {
            assert_eq!(
                result?.as_bytes().as_slice(),
                Sha256::digest(b"abc").as_slice()
            );
        }
    }
    Ok(())
}

#[test]
fn parallel_checks_provider_checksum_and_rejects_changed_ranges() -> Test {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let token = CancelToken::default();
    let job = input(dir, &token, 3, "\"a\"")?;
    let md5 = "900150983cd24fb0d6963f7d28e17f72";
    for (tag, data) in [
        ("\"b\"", &b"abc"[..]),
        ("\"a\"", b"abcd"),
        ("\"a\"", b"ab"),
        ("\"a\"", b"xyz"),
    ] {
        assert!(
            probe::resume_parallel(
                &job,
                2,
                md5,
                |_| partial("bytes 0-2/3", tag, body(data)),
                |_| {}
            )
            .is_err()
        );
    }
    let result = probe::resume_parallel(
        &job,
        2,
        md5,
        |_| partial("bytes 0-2/3", "\"a\"", body(b"abc")),
        |_| {},
    )?;
    assert_eq!(
        result.as_bytes().as_slice(),
        Sha256::digest(b"abc").as_slice()
    );
    Ok(())
}

#[test]
fn parallel_restarts_at_verified_prefix() -> Test {
    let temp = tempfile::tempdir()?;
    let token = CancelToken::default();
    let job = input(temp.path(), &token, 2_097_155, "\"a\"")?;
    let md5 = "3adf4771aaed3a367464c9dd020464e8";
    let result = probe::resume_parallel(
        &job,
        2,
        md5,
        |_| {
            partial(
                "bytes 0-2097154/2097155",
                "\"a\"",
                Box::new(io::repeat(b'X').take(1_048_576)),
            )
        },
        |_| {},
    );
    assert!(result.is_err());
    let mut positions = Vec::new();
    probe::resume_parallel(
        &job,
        2,
        md5,
        |headers| {
            assert_eq!(headers[RANGE], "bytes=1048576-2097154");
            assert_eq!(headers[IF_RANGE], "\"a\"");
            partial(
                "bytes 1048576-2097154/2097155",
                "\"a\"",
                Box::new(io::repeat(b'X').take(1_048_576).chain(&b"abc"[..])),
            )
        },
        |n| positions.push(n),
    )?;
    assert_eq!(positions, [1_048_576, 2_097_152, 2_097_155]);
    Ok(())
}

#[test]
fn parallel_assembles_out_of_order_ranges_and_reports_each_byte_once() -> Test {
    let temp = tempfile::tempdir()?;
    let token = CancelToken::default();
    let job = input(temp.path(), &token, 4_194_307, "\"a\"")?;
    let (tx, rx) = std::sync::mpsc::channel();
    let wait = std::sync::Mutex::new(rx);
    let mut positions = Vec::new();
    let digest = probe::resume_parallel(
        &job,
        2,
        "3e84471f3ce88ff807b3548435c665ea",
        |headers| {
            assert_eq!(headers[IF_RANGE], "\"a\"");
            match headers[RANGE].to_str().map_err(io::Error::other)? {
                "bytes=0-4194303" => {
                    wait.lock()
                        .map_err(|_| io::ErrorKind::Other)?
                        .recv_timeout(std::time::Duration::from_secs(5))
                        .map_err(io::Error::other)?;
                    partial(
                        "bytes 0-4194303/4194307",
                        "\"a\"",
                        Box::new(io::repeat(b'X').take(4_194_304)),
                    )
                }
                "bytes=4194304-4194306" => {
                    partial("bytes 4194304-4194306/4194307", "\"a\"", body(b"abc"))
                }
                _ => Err(io::ErrorKind::InvalidInput.into()),
            }
        },
        |position| {
            positions.push(position);
            if position == 3 {
                let _ = tx.send(());
            }
        },
    )?;
    assert_eq!(
        positions,
        [0, 3, 1_048_579, 2_097_155, 3_145_731, 4_194_307]
    );
    let mut expected = vec![b'X'; 4_194_304];
    expected.extend_from_slice(b"abc");
    assert_eq!(
        digest.as_bytes().as_slice(),
        Sha256::digest(expected).as_slice()
    );
    Ok(())
}

#[test]
fn parallel_retries_only_missing_bytes_after_network_error() -> Test {
    struct Reset;
    impl Read for Reset {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::ConnectionReset.into())
        }
    }
    let temp = tempfile::tempdir()?;
    let token = CancelToken::default();
    let job = input(temp.path(), &token, 3, "\"a\"")?;
    let mut positions = Vec::new();
    probe::resume_parallel(
        &job,
        2,
        "900150983cd24fb0d6963f7d28e17f72",
        |headers| match headers[RANGE].to_str().map_err(io::Error::other)? {
            "bytes=0-2" => partial("bytes 0-2/3", "\"a\"", Box::new((&b"a"[..]).chain(Reset))),
            "bytes=1-2" => partial("bytes 1-2/3", "\"a\"", body(b"bc")),
            _ => Err(io::ErrorKind::InvalidInput.into()),
        },
        |position| positions.push(position),
    )?;
    assert_eq!(positions, [0, 1, 3]);
    Ok(())
}
