use http::{
    HeaderMap, HeaderValue, Method, Request, StatusCode,
    header::{ACCEPT_ENCODING, CONTENT_RANGE, ETAG, IF_RANGE, RANGE},
};
use jd_download::{
    checkpoint::{JobId, Repository},
    contentrange, integrity,
    progress::Progress,
    ranges::Segments,
    rollback::{AppendTransaction, Decision, Recovery},
    validators::{self, Validator},
};
use std::{
    fs::{File, OpenOptions},
    io::{Seek, Write},
    time::Duration,
};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

#[tokio::test]
async fn reopen_discard_unrecorded_tail_then_verify_resumed_output() -> Result {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("jobs.db");
    let path = dir.path().join("part");
    let job = JobId(7);
    let mut headers = HeaderMap::new();
    headers.insert(ETAG, HeaderValue::from_static("\"abc-v1\""));
    let saved = Validator::capture(StatusCode::OK, &headers)?.encode();
    {
        let repo = Repository::create(&db).await?;
        let initial = repo.insert(job, 3).await?;
        let mut tx = AppendTransaction::begin(File::create_new(&path)?, 0)?;
        tx.write_all(b"a")?;
        tx.checkpoint(0, 1)?;
        repo.advance(job, initial.generation, tx.baseline()).await?;
        tx.write_all(b"x")?;
        tx.checkpoint(1, 2)?;
    }
    let repo = Repository::open(&db).await?;
    let cp = repo.read(job).await?.ok_or("missing checkpoint")?;
    let file = OpenOptions::new().read(true).write(true).open(&path)?;
    let recovery = Recovery::inspect(file, cp.prefix)?;
    assert_eq!(recovery.decision(), Decision::Ahead { excess: 1 });
    let mut tx = recovery.discard_tail(cp.prefix)?;
    let validator = Validator::decode(&saved)?;
    let mut req = Request::new(());
    let range = Segments::new(cp.prefix, Some(cp.total), 2)?
        .next()
        .ok_or("missing range")?;
    range.apply(&Method::GET, req.headers_mut())?;
    validator.attach(&mut req)?;
    assert_eq!(req.headers()[RANGE], "bytes=1-2");
    assert_eq!(req.headers()[IF_RANGE], headers[ETAG]);
    assert_eq!(req.headers()[ACCEPT_ENCODING], "identity");
    let status = StatusCode::PARTIAL_CONTENT;
    headers.insert(CONTENT_RANGE, HeaderValue::from_static("bytes 1-2/3"));
    assert_eq!(
        validator.check(status, &headers)?,
        validators::Decision::Matched
    );
    let plan = contentrange::Request {
        start: cp.prefix,
        end_inclusive: Some(2),
        expected_total: Some(cp.total),
    };
    let contentrange::Decision::Append(segment) = plan.decide(status, &headers)? else {
        return Err("not appendable".into());
    };
    let mut progress = Progress::new(cp.prefix, Some(cp.total), Duration::ZERO)?;
    progress
        .writer(&mut tx, || Duration::from_secs(1))
        .write_all(b"bc")?;
    progress.finish(Duration::from_secs(2))?;
    let next = segment.check_delivered(progress.snapshot().written)?;
    let mut file = tx.commit(next)?;
    file.rewind()?;
    integrity::verify(
        &mut file,
        cp.total,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".parse()?,
    )?;
    repo.delete(job, cp.generation).await?;
    assert_eq!(repo.read(job).await?, None);
    Ok(())
}
