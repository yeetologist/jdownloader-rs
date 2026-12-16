use jd_download::{
    checkpoint::JobId,
    events::{Aggregate, Cursor, Error, EventBus, Failure, Kind},
    progress::Progress,
};
use std::time::Duration;

#[test]
fn resumed_jobs_use_absolute_positions_and_only_count_new_bytes_once()
-> Result<(), Box<dyn std::error::Error>> {
    let bus = EventBus::new(16)?;
    let mut events = bus.subscribe(Cursor::Live)?;
    let a = bus.start(JobId(9), 700, Some(1000))?;
    let b = bus.start(JobId(2), 30, None)?;
    let mut progress = Progress::new(700, Some(1000), Duration::ZERO)?;
    progress.record(100, Duration::from_secs(1))?;
    a.report(progress.snapshot())?;
    a.report(progress.snapshot())?;
    b.progress(80)?;
    a.pause()?;
    let snapshot = bus.snapshot()?;
    assert_eq!(snapshot.next_sequence, 5);
    assert_eq!(snapshot.jobs[0].job, JobId(2));
    assert!(snapshot.jobs[1].paused);
    assert_eq!(
        snapshot.aggregate(),
        Aggregate {
            position: 880,
            written: 150,
            known_total: 1000,
            unknown_totals: 1
        }
    );
    a.resume()?;
    a.progress(1000)?;
    a.finish()?;
    assert_eq!(bus.snapshot()?.aggregate().written, 50);
    b.cancel()?;
    assert_eq!(bus.snapshot()?.jobs, []);
    for (seq, kind) in [
        Kind::Started,
        Kind::Started,
        Kind::Progress,
        Kind::Progress,
        Kind::Paused,
        Kind::Resumed,
        Kind::Progress,
        Kind::Finished,
        Kind::Cancelled,
    ]
    .into_iter()
    .enumerate()
    {
        let event = events.poll()?.unwrap();
        assert_eq!(event.sequence, seq as u64);
        assert_eq!(event.kind, kind);
        if kind == Kind::Finished {
            assert_eq!(event.job, JobId(9));
            assert_eq!(event.position, 1000);
            assert_eq!(event.offset, 700);
            assert_eq!(event.total, Some(1000));
        }
    }
    assert_eq!(events.poll()?, None);
    Ok(())
}

#[test]
fn invalid_transitions_are_atomic_and_old_attempts_cannot_affect_restarts() -> Result<(), Error> {
    let bus = EventBus::new(4)?;
    let id = JobId(u64::MAX);
    assert!(matches!(
        bus.start(id, 2, Some(1)),
        Err(Error::ExceedsTotal)
    ));
    let first = bus.start(id, 5, Some(9))?;
    first.progress(7)?;
    let before = bus.snapshot()?;
    assert!(matches!(bus.start(id, 0, None), Err(Error::AlreadyActive)));
    assert_eq!(first.progress(6), Err(Error::Regression));
    assert_eq!(first.progress(10), Err(Error::ExceedsTotal));
    assert_eq!(first.finish(), Err(Error::Incomplete));
    assert_eq!(first.resume(), Err(Error::NotPaused));
    let wrong = Progress::new(6, Some(9), Duration::ZERO).unwrap();
    assert_eq!(
        first.report(wrong.snapshot()),
        Err(Error::MismatchedProgress)
    );
    assert_eq!(bus.snapshot()?, before);
    first.pause()?;
    assert_eq!(first.pause(), Err(Error::Paused));
    assert_eq!(first.progress(8), Err(Error::Paused));
    assert_eq!(first.finish(), Err(Error::Paused));
    first.fail(Failure::Integrity)?;
    assert_eq!(first.cancel(), Err(Error::StaleAttempt));
    let second = bus.start(id, 6, Some(9))?;
    assert_eq!(first.progress(9), Err(Error::StaleAttempt));
    assert_eq!(first.fail(Failure::Output), Err(Error::StaleAttempt));
    assert_eq!(bus.snapshot()?.aggregate().written, 0);
    second.progress(9)?;
    second.finish()?;
    let mut replay = bus.subscribe(Cursor::Oldest)?;
    let failed = replay.poll()?.unwrap();
    assert_eq!(failed.kind, Kind::Failed(Failure::Integrity));
    let restarted = replay.poll()?.unwrap();
    assert_ne!(failed.attempt, restarted.attempt);
    assert_eq!(restarted.offset, 6);
    assert_eq!(bus.snapshot()?.aggregate(), Aggregate::default());
    Ok(())
}

#[test]
fn totals_are_wider_than_job_positions() -> Result<(), Error> {
    let bus = EventBus::new(1)?;
    let zero = bus.start(JobId(0), 0, Some(0))?;
    zero.finish()?;
    let a = bus.start(JobId(1), 0, Some(u64::MAX))?;
    let b = bus.start(JobId(2), 1, Some(u64::MAX))?;
    a.progress(u64::MAX)?;
    b.progress(u64::MAX)?;
    let sum = bus.snapshot()?.aggregate();
    assert_eq!(sum.known_total, u128::from(u64::MAX) * 2);
    assert_eq!(sum.position, sum.known_total);
    assert_eq!(sum.written, sum.position - 1);
    Ok(())
}

#[test]
fn replay_reports_exact_loss_and_resumes_at_oldest_retained_event() -> Result<(), Error> {
    assert!(matches!(EventBus::new(0), Err(Error::InvalidCapacity)));
    assert!(matches!(
        EventBus::new(usize::MAX),
        Err(Error::InvalidCapacity)
    ));
    let bus = EventBus::new(2)?;
    let mut slow = bus.subscribe(Cursor::Oldest)?;
    let job = bus.start(JobId(1), 0, None)?;
    let mut live = bus.subscribe(Cursor::Live)?;
    assert_eq!(live.poll()?, None);
    job.progress(1)?;
    let next = bus.snapshot()?.next_sequence;
    job.progress(2)?;
    assert_eq!(slow.poll(), Err(Error::Lagged { missed: 1 }));
    assert_eq!(slow.next_sequence(), 1);
    assert_eq!(slow.poll()?, live.poll()?);
    job.progress(3)?;
    let mut restored = bus.subscribe(Cursor::At(next))?;
    assert_eq!(restored.poll()?.unwrap().position, 2);
    assert_eq!(restored.poll()?.unwrap().position, 3);
    assert_eq!(restored.poll()?, None);
    assert!(matches!(
        bus.subscribe(Cursor::At(5)),
        Err(Error::FutureCursor)
    ));
    let mut late = bus.subscribe(Cursor::At(0))?;
    assert_eq!(late.poll(), Err(Error::Lagged { missed: 2 }));
    job.finish()?;
    assert_eq!(late.poll(), Err(Error::Lagged { missed: 1 }));
    assert_eq!(late.poll()?.unwrap().position, 3);
    assert_eq!(late.poll()?.unwrap().kind, Kind::Finished);
    Ok(())
}

#[test]
fn abandoned_attempt_cancels_without_touching_a_replacement() -> Result<(), Error> {
    let bus = EventBus::new(8)?;
    let mut sub = bus.subscribe(Cursor::Live)?;
    let first = bus.start(JobId(8), 4, None)?;
    first.finish()?;
    let replacement = bus.start(JobId(8), 7, None)?;
    drop(first);
    replacement.progress(10)?;
    drop(replacement);
    assert_eq!(bus.snapshot()?.jobs, []);
    for kind in [
        Kind::Started,
        Kind::Finished,
        Kind::Started,
        Kind::Progress,
        Kind::Cancelled,
    ] {
        assert_eq!(sub.wait(Duration::ZERO)?.unwrap().kind, kind);
    }
    assert_eq!(sub.wait(Duration::ZERO)?, None);
    Ok(())
}

#[test]
fn unsubscribe_interrupts_wait_and_is_local_to_one_cursor() -> Result<(), Error> {
    let bus = EventBus::new(2)?;
    let mut sub = bus.subscribe(Cursor::Live)?;
    let cancel = sub.cancellation();
    let mut peer = bus.subscribe(Cursor::Live)?;
    std::thread::scope(|scope| {
        let reader = scope.spawn(|| sub.wait(Duration::from_secs(5)));
        cancel.cancel()?;
        assert_eq!(reader.join().unwrap(), Err(Error::Unsubscribed));
        Ok::<_, Error>(())
    })?;
    let job = bus.start(JobId(1), 0, None)?;
    cancel.cancel()?;
    assert_eq!(sub.poll(), Err(Error::Unsubscribed));
    assert_eq!(peer.poll()?.unwrap().kind, Kind::Started);
    job.finish()?;
    Ok(())
}

#[test]
fn concurrent_publishers_deliver_the_same_total_order_to_independent_readers() -> Result<(), Error>
{
    let bus = EventBus::new(8 * 66)?;
    let barrier = std::sync::Barrier::new(10);
    let read = || -> Result<_, Error> {
        let mut sub = bus.subscribe(Cursor::Live)?;
        barrier.wait();
        let mut events = Vec::new();
        let mut counts = [0; 8];
        for seq in 0..8 * 66 {
            let event = sub.wait(Duration::from_secs(5))?.unwrap();
            assert_eq!(event.sequence, seq);
            let count = &mut counts[usize::try_from(event.job.0).unwrap()];
            let kind = match *count {
                0 => Kind::Started,
                65 => Kind::Finished,
                _ => Kind::Progress,
            };
            assert_eq!(event.kind, kind);
            assert_eq!(event.position, event.job.0 + (*count).min(64));
            *count += 1;
            events.push(event);
        }
        assert_eq!(counts, [66; 8]);
        Ok(events)
    };
    std::thread::scope(|scope| {
        let a = scope.spawn(read);
        let b = scope.spawn(read);
        for index in 0..8 {
            let (bus, barrier) = (&bus, &barrier);
            scope.spawn(move || {
                barrier.wait();
                let attempt = bus.start(JobId(index), index, Some(index + 64)).unwrap();
                for n in 1..=64 {
                    attempt.progress(index + n).unwrap();
                }
                attempt.finish().unwrap();
            });
        }
        assert_eq!(a.join().unwrap()?, b.join().unwrap()?);
        Ok::<_, Error>(())
    })?;
    assert_eq!(bus.snapshot()?.jobs, []);
    Ok(())
}

#[test]
fn racing_terminal_transitions_publish_exactly_once() -> Result<(), Error> {
    let bus = EventBus::new(1)?;
    let job = bus.start(JobId(1), 0, Some(0))?;
    let mut sub = bus.subscribe(Cursor::Live)?;
    let barrier = std::sync::Barrier::new(2);
    let (finish, cancel) = std::thread::scope(|scope| {
        let other = scope.spawn(|| {
            barrier.wait();
            job.finish()
        });
        barrier.wait();
        let cancel = job.cancel();
        (other.join().unwrap(), cancel)
    });
    let kind = sub.poll()?.unwrap().kind;
    assert!(matches!(
        (finish, cancel, kind),
        (Ok(()), Err(Error::StaleAttempt), Kind::Finished)
            | (Err(Error::StaleAttempt), Ok(()), Kind::Cancelled)
    ));
    assert_eq!(bus.snapshot()?.next_sequence, 2);
    Ok(())
}

#[test]
fn generated_wraparound_matches_unbounded_sequence_model() -> Result<(), Error> {
    for capacity in 1..=17 {
        let bus = EventBus::new(capacity)?;
        let job = bus.start(JobId(0), 0, None)?;
        let mut sub = bus.subscribe(Cursor::At(0))?;
        let mut cursor = 0;
        for position in 1..=500_u64 {
            job.progress(position)?;
            let oldest = (position + 1).saturating_sub(capacity as u64);
            for _ in 0..(position * 37 % 13).saturating_sub(8) {
                if cursor < oldest {
                    assert_eq!(
                        sub.poll(),
                        Err(Error::Lagged {
                            missed: oldest - cursor
                        })
                    );
                    cursor = oldest;
                } else if cursor <= position {
                    let event = sub.poll()?.unwrap();
                    assert_eq!((event.position, event.sequence), (cursor, cursor));
                    cursor += 1;
                } else {
                    assert_eq!(sub.poll()?, None);
                }
                assert_eq!(sub.next_sequence(), cursor);
            }
        }
    }
    Ok(())
}
