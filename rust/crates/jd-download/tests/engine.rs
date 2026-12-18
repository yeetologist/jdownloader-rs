use http::{
    HeaderMap, HeaderValue, Response, StatusCode,
    header::{CONTENT_RANGE, ETAG},
};
use jd_download::{
    checkpoint::{JobId, Repository},
    destination::Root,
    engine::{Error, Transfer},
    publish::Collision,
    ranges::ByteRange,
    resume::{Plan, Tail},
    simulation::{Expected, Fragmented, Script, Step},
    validators::Validator,
};
use jd_form::cancel::CancelToken;
use std::{fs, io::ErrorKind};
use tempfile::{tempdir, tempfile};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
const ID: JobId = JobId(12);
const TAG: &str = "\"v1\"";
fn transfer() -> Result<Transfer> {
    let mut headers = HeaderMap::new();
    headers.insert(ETAG, HeaderValue::from_static(TAG));
    Ok(Transfer {
        plan: Plan {
            job: ID,
            segment_size: 2,
            validator: Validator::capture(StatusCode::OK, &headers)?,
            digest: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".parse()?,
        },
        total: 3,
        checks: jd_download::expect::Checks::default(),
    })
}
fn expected(start: u64) -> Result<Expected> {
    Ok(Expected::Range(
        ByteRange::closed(start, (start + 1).min(2))?,
        Some(HeaderValue::from_static(TAG)),
    ))
}
fn reply(start: u64, tag: &str, body: &[u8]) -> Result<Step> {
    Ok(Step::reply(
        expected(start)?,
        Response::builder()
            .status(206)
            .header(ETAG, tag)
            .header(
                CONTENT_RANGE,
                format!("bytes {start}-{}/3", (start + 1).min(2)),
            )
            .body(Fragmented::new(body, 1, vec![])?)?,
    ))
}

#[tokio::test]
async fn collision_after_verification_keeps_checkpoint_for_network_free_retry() -> Result {
    let dir = tempdir()?;
    let root = Root::approve_trusted(dir.path())?;
    let path = root.path().join("out");
    let db = dir.path().join("cp.db");
    let repo = Repository::create(&db).await?;
    repo.insert(ID, 3).await?;
    let mut part = tempfile()?;
    let token = CancelToken::default();
    let job = transfer()?;
    let mut script = Script::new([reply(0, TAG, b"ab")?, reply(2, TAG, b"c")?])?;
    let held = root.reserve("out", Collision::Fail)?;
    fs::write(&path, b"existing")?;
    let result = job
        .run(&repo, &mut part, Tail::Reject, held, &token, |r| {
            script.fetch(r)
        })
        .await;
    assert!(matches!(result, Err(Error::Destination(_))));
    script.finish()?;
    assert_eq!(fs::read(&path)?, b"existing");
    drop(repo);
    let repo = Repository::open(db).await?;
    assert_eq!(repo.read(ID).await?.ok_or("missing checkpoint")?.prefix, 3);
    let held = root.reserve("out", Collision::Numbered { max_suffix: 1 })?;
    let receipt = job
        .run(&repo, &mut part, Tail::Reject, held, &token, |r| {
            script.fetch(r)
        })
        .await?;
    receipt.cleanup?;
    assert_eq!(receipt.path, root.path().join("out (1)"));
    assert_eq!(fs::read(receipt.path)?, b"abc");
    assert_eq!(repo.read(ID).await?, None);
    Ok(())
}
#[tokio::test]
async fn retry_from_last_complete_segment_and_reject_replaced_resource() -> Result {
    let dir = tempdir()?;
    let root = Root::approve_trusted(dir.path())?;
    let repo = Repository::create(dir.path().join("cp.db")).await?;
    repo.insert(ID, 3).await?;
    let mut part = tempfile()?;
    let token = CancelToken::default();
    let job = transfer()?;
    let mut script = Script::new([
        reply(0, TAG, b"ab")?,
        Step::fail(expected(2)?, ErrorKind::TimedOut),
        reply(2, "\"v2\"", b"x")?,
        reply(2, TAG, b"c")?,
    ])?;
    for _ in 0..2 {
        let result = job
            .run(
                &repo,
                &mut part,
                Tail::Reject,
                root.reserve("out", Collision::Fail)?,
                &token,
                |r| script.fetch(r),
            )
            .await;
        assert!(matches!(result, Err(Error::Resume(_))));
        assert_eq!(part.metadata()?.len(), 2);
        assert_eq!(repo.read(ID).await?.ok_or("checkpoint lost")?.prefix, 2);
        assert!(!root.path().join("out").exists());
    }
    let receipt = job
        .run(
            &repo,
            &mut part,
            Tail::Reject,
            root.reserve("out", Collision::Fail)?,
            &token,
            |r| script.fetch(r),
        )
        .await?;
    script.finish()?;
    receipt.cleanup?;
    assert_eq!(fs::read(receipt.path)?, b"abc");
    Ok(())
}
use jd_download::{
    events::{Cursor, EventBus, Kind},
    lifecycle::{Event, Job, State, Update},
    queue::Queue,
    retry::{Failure, Policy, Retry, Transport},
    scheduler::{HostKey, Scheduler},
};
use std::time::Duration;

#[tokio::test]
async fn queued_job_retries_on_virtual_clock_and_finishes_once() -> Result {
    let dir = tempdir()?;
    let root = Root::approve_trusted(dir.path())?;
    let queue = Queue::create(dir.path().join("queue.db")).await?;
    queue.enqueue(ID, 5, 3).await?;
    let claim = queue.claim().await?.ok_or("no job")?;
    let mut scheduler = Scheduler::new(1, 1)?;
    scheduler.enqueue(claim.entry().job, HostKey(4), 5)?;
    let lease = scheduler.dispatch().ok_or("no slot")?;
    let token = lease.token();
    let mut job = Job::new(lease.job(), 3);
    let bus = EventBus::new(16)?;
    let mut stream = bus.subscribe(Cursor::Live)?;
    let attempt = bus.start(job.id(), 0, Some(job.total()))?;
    let repo = Repository::create(dir.path().join("cp.db")).await?;
    repo.insert(job.id(), job.total()).await?;
    let mut script = Script::new([
        reply(0, TAG, b"ab")?,
        Step::fail(expected(2)?, ErrorKind::TimedOut),
        reply(2, TAG, b"c")?,
    ])?;
    let mut part = tempfile()?;
    let transfer = transfer()?;
    let mut now = Duration::ZERO;
    let mut retry = Retry::with_policy(Policy::default(), 1, token.clone(), now, None);
    retry.begin(now)?;
    job.apply(Event::Start)?;
    let first = job.attempt().ok_or("missing attempt")?;
    let failed = transfer
        .run(
            &repo,
            &mut part,
            Tail::Reject,
            root.reserve("out", Collision::Fail)?,
            &token,
            |r| script.fetch(r),
        )
        .await;
    let Err(Error::Resume(jd_download::resume::Error::Fetch(error))) = failed else {
        return Err("expected transport error".into());
    };
    let prefix = repo.read(ID).await?.ok_or("missing prefix")?.prefix;
    assert_eq!(prefix, 2);
    attempt.progress(prefix)?;
    for update in [
        Update::Progress(prefix),
        Update::Durable(prefix),
        Update::Retry,
    ] {
        job.apply(first.event(update))?;
    }
    now += retry.fail(now, Failure::Transport(Transport::Io(error.kind())))?;
    retry.begin(now)?;
    job.apply(first.event(Update::RetryReady))?;
    let second = job.attempt().ok_or("missing retry")?;
    let receipt = transfer
        .run(
            &repo,
            &mut part,
            Tail::Reject,
            root.reserve("out", Collision::Fail)?,
            &token,
            |r| script.fetch(r),
        )
        .await?;
    receipt.cleanup?;
    script.finish()?;
    assert_eq!(fs::read(receipt.path)?, b"abc");
    retry.succeed(now)?;
    for update in [
        Update::Progress(3),
        Update::Durable(3),
        Update::Verify,
        Update::Verified,
        Update::Published,
    ] {
        job.apply(second.event(update))?;
    }
    assert_eq!(job.state(), State::Succeeded);
    queue.complete(claim).await?;
    scheduler.complete(&lease)?;
    assert_eq!(scheduler.running(), 0);
    assert!(queue.claim().await?.is_none());
    attempt.progress(3)?;
    attempt.finish()?;
    for expected in [
        Kind::Started,
        Kind::Progress,
        Kind::Progress,
        Kind::Finished,
    ] {
        assert_eq!(stream.poll()?.ok_or("missing event")?.kind, expected);
    }
    assert_eq!(stream.poll()?, None);
    Ok(())
}

#[tokio::test]
async fn failed_cleanup_is_not_a_failed_download() -> Result {
    let dir = tempdir()?;
    let root = Root::approve_trusted(dir.path())?;
    let db = dir.path().join("cp.db");
    let repo = Repository::create(&db).await?;
    repo.insert(ID, 3).await?;
    let conn = turso::Builder::new_local(db.to_str().ok_or("invalid test path")?)
        .build()
        .await?
        .connect()?;
    conn.execute("CREATE TRIGGER stop_delete BEFORE DELETE ON checkpoints BEGIN SELECT RAISE(ABORT, 'injected'); END",()).await?;
    let mut part = tempfile()?;
    let mut script = Script::new([reply(0, TAG, b"ab")?, reply(2, TAG, b"c")?])?;
    let receipt = transfer()?
        .run(
            &repo,
            &mut part,
            Tail::Reject,
            root.reserve("out", Collision::Fail)?,
            &CancelToken::default(),
            |r| script.fetch(r),
        )
        .await?;
    script.finish()?;
    assert_eq!(fs::read(receipt.path)?, b"abc");
    assert!(matches!(
        receipt.cleanup,
        Err(jd_download::checkpoint::Error::Database(_))
    ));
    let cp = repo.read(ID).await?.ok_or("missing checkpoint")?;
    assert_eq!(cp.prefix, 3);
    conn.execute("DROP TRIGGER stop_delete", ()).await?;
    repo.delete(ID, cp.generation).await?;
    Ok(())
}
