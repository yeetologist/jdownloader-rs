use jd_download::{
    queue::{JobId, Queue, State},
    retry::{self, Policy, Stop},
    runner::{Binding, Error, Outcome, Publication, run_batch, run_one},
};
use jd_form::cancel::CancelToken;
use std::{collections::HashMap, fs, io, time::Duration};
use tempfile::tempdir;
use tokio::time::{Instant, sleep};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
const ID: JobId = JobId(1);

fn bound(resource: u64) -> Binding<u64> {
    Binding {
        total: 3,
        resource,
        publication: None,
    }
}

async fn state(queue: &Queue, job: JobId) -> Result<State> {
    Ok(queue.read(job).await?.ok_or("missing job")?.state)
}

#[tokio::test]
async fn single_use_body_and_success_win_over_late_cancellation() -> Result {
    let dir = tempdir()?;
    let db = dir.path().join("queue");
    let token = CancelToken::default();
    let mut body = Some(Box::new(b"abc"));
    let result = run_one(&db, 3, &token, 1, || {
        token.cancel();
        body.take().ok_or_else(|| io::Error::other("reused body"))
    })
    .await?;
    assert_eq!(**result, *b"abc");
    assert!(body.is_none());
    let queue = Queue::open(&db).await?;
    assert_eq!(state(&queue, ID).await?, State::Complete);
    assert!(
        run_one(&db, 3, &CancelToken::default(), 1, || Ok(()))
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn invalid_budget_and_pre_cancel_do_not_execute() -> Result {
    let dir = tempdir()?;
    let db = dir.path().join("queue");
    let token = CancelToken::default();
    assert!(matches!(
        run_one(&db, 3, &token, 0, || Ok(())).await,
        Err(Error::NoAttempts)
    ));
    assert!(!db.try_exists()?);
    token.cancel();
    assert!(matches!(
        run_one(&db, 3, &token, 1, || Ok(())).await,
        Err(Error::Cancelled)
    ));
    assert_eq!(state(&Queue::open(&db).await?, ID).await?, State::Pending);
    Ok(())
}

#[tokio::test]
async fn terminal_and_exhausted_errors_preserve_the_io_cause() -> Result {
    let dir = tempdir()?;
    for (name, kind, attempts) in [
        ("terminal", io::ErrorKind::PermissionDenied, 4),
        ("exhausted", io::ErrorKind::TimedOut, 1),
    ] {
        let db = dir.path().join(name);
        let mut calls = 0;
        let result = run_one(&db, 3, &CancelToken::default(), attempts, || {
            calls += 1;
            Err::<(), _>(io::Error::new(kind, "synthetic failure"))
        })
        .await;
        let Err(Error::Execute(ID, retry::Error::Stopped(reason), source)) = result else {
            return Err("expected execution failure".into());
        };
        assert_eq!(source.kind(), kind);
        assert_eq!(source.to_string(), "synthetic failure");
        assert_eq!(matches!(reason, Stop::Attempts), attempts == 1);
        assert_eq!(calls, 1);
        assert_eq!(state(&Queue::open(db).await?, ID).await?, State::Pending);
    }
    Ok(())
}

#[tokio::test]
async fn bounded_priority_dispatch_retries_the_same_resource() -> Result {
    let dir = tempdir()?;
    let queue = Queue::create(dir.path().join("queue")).await?;
    let mut bindings = HashMap::new();
    for (id, priority) in [(1, 0), (2, 5), (3, 5)] {
        queue.enqueue(JobId(id), priority, 3).await?;
        bindings.insert(JobId(id), bound(100 + id));
    }
    let policy = Policy {
        initial_delay: Duration::from_millis(10),
        jitter: false,
        ..Policy::default()
    };
    let mut calls = vec![];
    let mut done = vec![];
    let count = run_batch(
        &queue,
        &mut bindings,
        &CancelToken::default(),
        policy,
        2,
        async |resource| {
            calls.push((*resource, Instant::now()));
            if calls.len() == 1 {
                return Err(io::ErrorKind::ConnectionReset.into());
            }
            Ok(*resource)
        },
        |job, outcome| {
            if let Outcome::Executed(value) = outcome {
                done.push((job, value));
            }
        },
    )
    .await?;
    assert_eq!(count, 2);
    assert_eq!(done, [(JobId(2), 102), (JobId(3), 103)]);
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].0, 102);
    assert!(calls[1].1 - calls[0].1 >= policy.initial_delay);
    assert_eq!(state(&queue, ID).await?, State::Pending);
    assert_eq!(state(&queue, JobId(2)).await?, State::Complete);
    Ok(())
}

#[tokio::test]
async fn cancellation_during_backoff_releases_claim_without_another_attempt() -> Result {
    let dir = tempdir()?;
    let queue = Queue::create(dir.path().join("queue")).await?;
    queue.enqueue(ID, 0, 3).await?;
    let token = CancelToken::default();
    let mut bindings = HashMap::from([(ID, bound(0))]);
    let policy = Policy {
        initial_delay: Duration::from_secs(10),
        jitter: false,
        ..Policy::default()
    };
    let started = std::cell::Cell::new(false);
    let task = run_batch(
        &queue,
        &mut bindings,
        &token,
        policy,
        1,
        async |calls| {
            started.set(true);
            *calls += 1;
            Err::<(), _>(io::ErrorKind::TimedOut.into())
        },
        |_, _| {},
    );
    let cancel = async {
        while !started.get() {
            sleep(Duration::from_millis(1)).await;
        }
        token.cancel();
    };
    let (result, ()) = tokio::join!(task, cancel);
    assert!(matches!(result, Err(Error::Cancelled)));
    assert_eq!(bindings[&ID].resource, 1);
    assert_eq!(state(&queue, ID).await?, State::Pending);
    Ok(())
}

#[tokio::test]
async fn missing_or_mismatched_binding_stops_the_batch() -> Result {
    let dir = tempdir()?;
    let queue = Queue::create(dir.path().join("queue")).await?;
    queue.enqueue(ID, 0, 4).await?;
    let mut bindings = HashMap::new();
    for present in [false, true] {
        if present {
            bindings.insert(ID, bound(1));
        }
        let result = run_batch(
            &queue,
            &mut bindings,
            &CancelToken::default(),
            Policy::default(),
            10,
            async |_| Ok(()),
            |_, _| {},
        )
        .await;
        if present {
            assert!(matches!(result, Err(Error::WrongTotal(ID))));
        } else {
            assert!(matches!(result, Err(Error::Unbound(ID))));
        }
        assert_eq!(state(&queue, ID).await?, State::Pending);
    }
    Ok(())
}

#[tokio::test]
async fn quiescent_restart_reconciles_only_verified_publication() -> Result {
    let dir = tempdir()?;
    let db = dir.path().join("queue");
    let path = dir.path().join("output");
    let queue = Queue::create(&db).await?;
    queue.enqueue(ID, 0, 3).await?;
    let old = queue.claim().await?.ok_or("no claim")?;
    fs::write(&path, b"xyz")?;
    drop(queue);
    let queue = Queue::open(db).await?;
    assert_eq!(queue.recover_interrupted().await?, 1);
    let mut binding = bound(0);
    binding.publication = Some(Publication {
        trusted_path: path.clone(),
        digest: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".parse()?,
    });
    let mut bindings = HashMap::from([(ID, binding)]);
    let mut reconciled = vec![];
    for valid in [false, true] {
        if valid {
            fs::write(&path, b"abc")?;
        }
        let result = run_batch(
            &queue,
            &mut bindings,
            &CancelToken::default(),
            Policy::default(),
            5,
            async |calls| {
                *calls += 1;
                Ok(())
            },
            |job, outcome| {
                if matches!(outcome, Outcome::Reconciled) {
                    reconciled.push(job);
                }
            },
        )
        .await;
        if valid {
            assert_eq!(result?, 1);
        } else {
            assert!(matches!(result, Err(Error::Verify(ID, _))));
            assert_eq!(state(&queue, ID).await?, State::Pending);
        }
    }
    assert_eq!(reconciled, [ID]);
    assert_eq!(bindings[&ID].resource, 0);
    assert_eq!(state(&queue, ID).await?, State::Complete);
    assert!(queue.complete(old).await.is_err());
    Ok(())
}

#[tokio::test]
async fn lost_claim_distinguishes_success_from_failed_execution() -> Result {
    let dir = tempdir()?;
    let queue = Queue::create(dir.path().join("queue")).await?;
    queue.enqueue(ID, 0, 3).await?;
    let mut bindings = HashMap::from([(ID, bound(0))]);
    let mut completed = false;
    for success in [false, true] {
        let result = run_batch(
            &queue,
            &mut bindings,
            &CancelToken::default(),
            Policy::default(),
            3,
            async |calls| {
                *calls += 1;
                queue
                    .recover_interrupted()
                    .await
                    .map_err(io::Error::other)?;
                if success {
                    Ok(())
                } else {
                    Err(io::ErrorKind::InvalidData.into())
                }
            },
            |_, _| completed = true,
        )
        .await;
        if success {
            assert!(matches!(
                result,
                Err(Error::Complete(ID, jd_download::queue::Error::Stale))
            ));
        } else {
            assert!(
                matches!(result, Err(Error::Requeue(ID, jd_download::queue::Error::Stale, cause)) if matches!(*cause, Error::Execute(ID, _, _)))
            );
        }
        assert!(!completed);
    }
    assert_eq!(bindings[&ID].resource, 2);
    Ok(())
}

#[tokio::test]
async fn exhausted_transient_failures_do_not_loop_on_the_pending_job() -> Result {
    let dir = tempdir()?;
    let queue = Queue::create(dir.path().join("queue")).await?;
    queue.enqueue(ID, 0, 3).await?;
    let mut bindings = HashMap::from([(ID, bound(0))]);
    let result = run_batch(
        &queue,
        &mut bindings,
        &CancelToken::default(),
        Policy {
            max_attempts: 3,
            initial_delay: Duration::ZERO,
            ..Policy::default()
        },
        10,
        async |calls| {
            *calls += 1;
            Err::<(), _>(io::ErrorKind::TimedOut.into())
        },
        |_, _| {},
    )
    .await;
    assert!(matches!(
        result,
        Err(Error::Execute(ID, retry::Error::Stopped(Stop::Attempts), _))
    ));
    assert_eq!(bindings[&ID].resource, 3);
    assert_eq!(state(&queue, ID).await?, State::Pending);
    Ok(())
}
