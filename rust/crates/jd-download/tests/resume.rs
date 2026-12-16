use http::{
    HeaderMap, HeaderValue, Method, Response, StatusCode,
    header::{ACCEPT_ENCODING, CONTENT_LENGTH, CONTENT_RANGE, ETAG, IF_RANGE, RANGE},
};
use jd_download::{
    checkpoint::{JobId, Repository},
    contentrange, integrity,
    resume::{Error, Plan, Tail},
    validators::{Validator, ValidatorError},
    writecancel,
};
use jd_form::cancel::CancelToken;
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Seek, Write},
};
use tempfile::{tempdir, tempfile};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
const JOB: JobId = JobId(42);
const TAG: &str = "\"offline-v1\"";

fn plan(segment_size: u64) -> Result<Plan> {
    let mut headers = HeaderMap::new();
    headers.insert(ETAG, HeaderValue::from_static(TAG));
    Ok(Plan {
        job: JOB,
        validator: Validator::capture(StatusCode::OK, &headers)?,
        digest: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".parse()?,
        segment_size,
    })
}

fn partial<R>(range: &str, body: R) -> io::Result<Response<R>> {
    Response::builder()
        .status(206)
        .header(ETAG, TAG)
        .header(CONTENT_RANGE, range)
        .body(body)
        .map_err(io::Error::other)
}

fn unexpected(_: &http::Request<()>) -> io::Result<Response<io::Empty>> {
    Err(io::Error::other("unexpected fetch"))
}

#[tokio::test]
async fn interrupted_then_reopened_at_last_complete_segment() -> Result {
    let dir = tempdir()?;
    let db = dir.path().join("jobs.db");
    let path = dir.path().join("part");
    let token = CancelToken::default();
    let plan = plan(1)?;
    {
        let repo = Repository::create(&db).await?;
        repo.insert(JOB, 3).await?;
        let file = File::create_new(&path)?;
        let mut calls = 0;
        let failure = plan
            .run(&repo, file, Tail::Reject, &token, |req| {
                assert_eq!(req.method(), Method::GET);
                assert_eq!(req.headers()[ACCEPT_ENCODING], "identity");
                assert_eq!(req.headers()[IF_RANGE], TAG);
                calls += 1;
                if calls == 1 {
                    assert_eq!(req.headers()[RANGE], "bytes=0-0");
                    partial("bytes 0-0/3", b"a".as_slice())
                } else {
                    assert_eq!(req.headers()[RANGE], "bytes=1-1");
                    Err(io::ErrorKind::ConnectionReset.into())
                }
            })
            .await
            .unwrap_err();
        assert!(matches!(failure.error, Error::Fetch(_)));
        assert_eq!(calls, 2);
        assert_eq!(repo.read(JOB).await?.ok_or("checkpoint lost")?.prefix, 1);
        let mut file = failure.file;
        file.write_all(b"unrecorded")?;
        file.sync_all()?;
    }
    let repo = Repository::open(&db).await?;
    let file = OpenOptions::new().read(true).write(true).open(&path)?;
    let failure = plan
        .run(&repo, file, Tail::Reject, &token, unexpected)
        .await
        .unwrap_err();
    assert!(matches!(failure.error, Error::Ahead { excess: 10 }));
    assert_eq!(failure.file.metadata()?.len(), 11);
    let mut done = plan
        .run(
            &repo,
            failure.file,
            Tail::Discard,
            &token,
            |req| match req.headers()[RANGE].to_str().map_err(io::Error::other)? {
                "bytes=1-1" => partial("bytes 1-1/3", b"b".as_slice()),
                "bytes=2-2" => partial("bytes 2-2/3", b"c".as_slice()),
                _ => Err(io::Error::other("unexpected range")),
            },
        )
        .await?;
    let mut bytes = Vec::new();
    done.file.read_to_end(&mut bytes)?;
    assert_eq!(bytes, b"abc");
    assert_eq!(done.checkpoint.prefix, 3);
    assert_eq!(repo.read(JOB).await?, Some(done.checkpoint));
    let again = plan
        .run(&repo, done.file, Tail::Reject, &token, unexpected)
        .await?;
    assert_eq!(again.checkpoint, done.checkpoint);
    Ok(())
}

#[tokio::test]
async fn failed_attempts_preserve_recorded_bytes_and_allow_retry() -> Result {
    let dir = tempdir()?;
    let repo = Repository::create(dir.path().join("db")).await?;
    let initial = repo.insert(JOB, 3).await?;
    let mut file = tempfile()?;
    file.write_all(b"a")?;
    file.sync_all()?;
    let saved = repo.advance(JOB, initial.generation, 1).await?;
    let token = CancelToken::default();
    let plan = plan(8)?;
    for case in 0..6 {
        let failure = plan
            .run(&repo, file, Tail::Reject, &token, |req| {
                assert_eq!(req.headers()[RANGE], "bytes=1-2");
                let body = match case {
                    2 => b"b".as_slice(),
                    3 => b"bcd".as_slice(),
                    4 => b"bx".as_slice(),
                    _ => b"bc".as_slice(),
                };
                let mut response = partial("bytes 1-2/3", body)?;
                match case {
                    0 => {
                        response
                            .headers_mut()
                            .insert(ETAG, HeaderValue::from_static("\"changed\""));
                    }
                    1 => {
                        response
                            .headers_mut()
                            .insert(CONTENT_LENGTH, HeaderValue::from_static("3"));
                    }
                    5 => *response.status_mut() = StatusCode::OK,
                    _ => (),
                }
                Ok(response)
            })
            .await
            .unwrap_err();
        assert!(matches!(
            (case, failure.error),
            (0, Error::Validator(ValidatorError::Changed))
                | (1, Error::Range(contentrange::Error::LengthMismatch { .. }))
                | (
                    2,
                    Error::Range(contentrange::Error::DeliveryMismatch { .. })
                )
                | (
                    3,
                    Error::Copy(writecancel::CopyError {
                        kind: writecancel::Failure::Limit,
                        ..
                    })
                )
                | (4, Error::Verify(integrity::Error::Mismatch { .. }))
                | (5, Error::Restart(StatusCode::OK))
        ));
        file = failure.file;
        file.rewind()?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"a");
        assert_eq!(repo.read(JOB).await?, Some(saved));
    }
    let done = plan
        .run(&repo, file, Tail::Reject, &token, |_| {
            partial("bytes 1-2/3", b"bc".as_slice())
        })
        .await?;
    assert_eq!(done.checkpoint.prefix, 3);
    Ok(())
}

#[tokio::test]
async fn missing_and_short_never_extend_or_fetch() -> Result {
    let dir = tempdir()?;
    let repo = Repository::create(dir.path().join("db")).await?;
    let token = CancelToken::default();
    let plan = plan(2)?;
    let failure = plan
        .run(&repo, tempfile()?, Tail::Discard, &token, unexpected)
        .await
        .unwrap_err();
    assert!(matches!(
        failure.error,
        Error::Checkpoint(jd_download::checkpoint::Error::Missing)
    ));
    let saved = repo.insert(JOB, 3).await?;
    let saved = repo.advance(JOB, saved.generation, 1).await?;
    let failure = plan
        .run(&repo, failure.file, Tail::Discard, &token, unexpected)
        .await
        .unwrap_err();
    assert!(matches!(failure.error, Error::Behind { missing: 1 }));
    assert_eq!(failure.file.metadata()?.len(), 0);
    assert_eq!(repo.read(JOB).await?, Some(saved));
    Ok(())
}

struct CancelAfterByte<'a>(&'a CancelToken, bool);

impl Read for CancelAfterByte<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.1 {
            self.0.cancel();
            return Ok(0);
        }
        self.1 = true;
        b"a".as_slice().read(buf)
    }
}

#[tokio::test]
async fn cancelled_copy_aborts_and_precancel_prevents_tail_discard() -> Result {
    let dir = tempdir()?;
    let repo = Repository::create(dir.path().join("db")).await?;
    let saved = repo.insert(JOB, 3).await?;
    let token = CancelToken::default();
    let plan = plan(3)?;
    let failure = plan
        .run(&repo, tempfile()?, Tail::Reject, &token, |_| {
            partial("bytes 0-2/3", CancelAfterByte(&token, false))
        })
        .await
        .unwrap_err();
    assert!(matches!(failure.error, Error::Cancelled));
    let mut file = failure.file;
    assert_eq!(file.metadata()?.len(), 0);
    file.write_all(b"tail")?;
    let failure = plan
        .run(&repo, file, Tail::Discard, &token, unexpected)
        .await
        .unwrap_err();
    assert!(matches!(failure.error, Error::Cancelled));
    assert_eq!(failure.file.metadata()?.len(), 4);
    assert_eq!(repo.read(JOB).await?, Some(saved));
    Ok(())
}

#[tokio::test]
async fn competing_generation_leaves_synced_bytes_for_explicit_reconciliation() -> Result {
    let dir = tempdir()?;
    let repo = Repository::create(dir.path().join("db")).await?;
    let saved = repo.insert(JOB, 3).await?;
    let plan = plan(2)?;
    let token = CancelToken::default();
    let peer = repo.clone();
    let failure = plan
        .run(&repo, tempfile()?, Tail::Reject, &token, |_| {
            let peer = peer.clone();
            std::thread::spawn(move || {
                tokio::runtime::Builder::new_current_thread()
                    .build()?
                    .block_on(peer.advance(JOB, saved.generation, 0))
                    .map_err(io::Error::other)
            })
            .join()
            .map_err(|_| io::Error::other("peer failed"))??;
            partial("bytes 0-1/3", b"ab".as_slice())
        })
        .await
        .unwrap_err();
    assert!(matches!(
        failure.error,
        Error::Advance {
            synced: 2,
            source: jd_download::checkpoint::Error::Stale
        }
    ));
    let current = repo.read(JOB).await?.ok_or("missing job")?;
    assert_eq!(current.prefix, 0);
    assert_ne!(current.generation, saved.generation);
    let failure = plan
        .run(&repo, failure.file, Tail::Reject, &token, unexpected)
        .await
        .unwrap_err();
    assert!(matches!(failure.error, Error::Ahead { excess: 2 }));
    let done = plan
        .run(&repo, failure.file, Tail::Discard, &token, |req| {
            if req.headers()[RANGE] == "bytes=0-1" {
                partial("bytes 0-1/3", b"ab".as_slice())
            } else {
                partial("bytes 2-2/3", b"c".as_slice())
            }
        })
        .await?;
    assert_eq!(repo.read(JOB).await?, Some(done.checkpoint));
    Ok(())
}

#[tokio::test]
async fn generated_boundaries_cover_empty_complete_fragmented_and_corrupt_prefixes() -> Result {
    use sha2::{Digest, Sha256};
    let dir = tempdir()?;
    let repo = Repository::create(dir.path().join("db")).await?;
    let token = CancelToken::default();
    let mut plan = plan(8192)?;
    let data: Vec<u8> = (0..=255).cycle().take(24578).collect();
    for (i, (total, prefix)) in [
        (0, 0),
        (1, 0),
        (1, 1),
        (8191, 1),
        (8192, 0),
        (8193, 1),
        (16386, 1),
        (24578, 0),
        (24578, 24578),
    ]
    .into_iter()
    .enumerate()
    {
        plan.job = JobId(u64::try_from(i)?);
        let bytes = &data[..total];
        plan.digest = <[u8; 32]>::from(Sha256::digest(bytes)).into();
        let mut file = tempfile()?;
        file.write_all(&bytes[..prefix])?;
        file.sync_all()?;
        let initial = repo.insert(plan.job, u64::try_from(total)?).await?;
        repo.advance(plan.job, initial.generation, u64::try_from(prefix)?)
            .await?;
        let mut cursor = prefix;
        let mut done = plan
            .run(&repo, file, Tail::Reject, &token, |req| {
                let start = cursor;
                cursor = total.min(start + 8192);
                let last = cursor - 1;
                assert_eq!(req.headers()[RANGE], format!("bytes={start}-{last}"));
                partial(
                    &format!("bytes {start}-{last}/{total}"),
                    &bytes[start..cursor],
                )
            })
            .await?;
        assert_eq!(cursor, total);
        assert_eq!(done.checkpoint.prefix, u64::try_from(total)?);
        if total > 0 {
            done.file.write_all(&[255])?;
            let failure = plan
                .run(&repo, done.file, Tail::Reject, &token, unexpected)
                .await
                .unwrap_err();
            assert!(matches!(
                failure.error,
                Error::Verify(integrity::Error::Mismatch { .. })
            ));
            assert_eq!(repo.read(plan.job).await?, Some(done.checkpoint));
        }
    }
    Ok(())
}

#[tokio::test]
async fn impossible_digest_length_rejected_before_discard_or_fetch() -> Result {
    let dir = tempdir()?;
    let repo = Repository::create(dir.path().join("db")).await?;
    let total = u64::MAX / 8 + 1;
    let saved = repo.insert(JOB, total).await?;
    let mut file = tempfile()?;
    file.write_all(b"tail")?;
    let failure = plan(1)?
        .run(
            &repo,
            file,
            Tail::Discard,
            &CancelToken::default(),
            unexpected,
        )
        .await
        .unwrap_err();
    assert!(matches!(failure.error,Error::Verify(integrity::Error::TooLong(n)) if n == total));
    assert_eq!(failure.file.metadata()?.len(), 4);
    assert_eq!(repo.read(JOB).await?, Some(saved));
    Ok(())
}
