use jd_download::{
    checkpoint::JobId,
    lifecycle::{Attempt, Error, Event, Failure, Job, State, Update},
};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

fn start(job: &mut Job) -> std::result::Result<Attempt, Box<dyn std::error::Error>> {
    assert_eq!(job.apply(Event::Start)?, State::Running);
    Ok(job.attempt().ok_or("missing attempt")?)
}

#[test]
fn success_requires_durability_verification_and_publication_in_order() -> Result {
    for total in [0, 1, u64::MAX] {
        let mut job = Job::new(JobId(0), total);
        assert_eq!(job.id(), JobId(0));
        assert_eq!(job.total(), total);
        assert_eq!(job.state(), State::Queued);
        assert_eq!(job.attempt(), None);
        let a = start(&mut job)?;
        assert_eq!(a.id(), job.id());
        assert_eq!(a.generation(), 1);
        job.apply(a.event(Update::Progress(total)))?;
        if total > 0 {
            assert_eq!(job.apply(a.event(Update::Verify)), Err(Error::Incomplete));
            job.apply(a.event(Update::Durable(total)))?;
        }
        assert_eq!(job.apply(a.event(Update::Verify))?, State::Verifying);
        assert_eq!(job.apply(a.event(Update::Verified))?, State::Publishing);
        assert_eq!(job.apply(a.event(Update::Published))?, State::Succeeded);
        assert_eq!(job.attempt(), None);
        assert_eq!((job.durable(), job.position()), (total, total));
    }
    Ok(())
}

#[test]
fn absolute_prefix_reports_are_monotone_bounded_and_idempotent() -> Result {
    let mut job = Job::new(JobId(8), 10);
    let a = start(&mut job)?;
    for _ in 0..2 {
        job.apply(a.event(Update::Progress(7)))?;
        job.apply(a.event(Update::Durable(4)))?;
    }
    for (update, error) in [
        (Update::Progress(6), Error::ProgressRegression),
        (Update::Progress(11), Error::ExceedsTotal),
        (Update::Durable(3), Error::DurableRegression),
        (Update::Durable(8), Error::NotWritten),
        (Update::Verify, Error::Incomplete),
    ] {
        assert_eq!(job.apply(a.event(update)), Err(error));
        assert_eq!((job.durable(), job.position()), (4, 7));
        assert_eq!(job.state(), State::Running);
    }
    Ok(())
}

const UPDATES: [Update; 12] = [
    Update::Progress(5),
    Update::Durable(5),
    Update::Verify,
    Update::Verified,
    Update::Published,
    Update::Retry,
    Update::RetryReady,
    Update::RetryExhausted,
    Update::TransferFailed,
    Update::CheckpointFailed,
    Update::VerificationFailed,
    Update::PublicationFailed,
];

fn reject_all(job: &mut Job, attempt: Attempt, error: Error) {
    let before = (job.state(), job.attempt(), job.durable(), job.position());
    for update in UPDATES {
        assert_eq!(job.apply(attempt.event(update)), Err(error));
        assert_eq!(
            (job.state(), job.attempt(), job.durable(), job.position()),
            before
        );
    }
}

#[test]
fn pause_and_retry_revoke_workers_and_never_reuse_their_tentative_tail() -> Result {
    let mut job = Job::new(JobId(42), 10);
    let first = start(&mut job)?;
    let other = start(&mut Job::new(JobId(43), 10))?;
    reject_all(&mut job, other, Error::WrongJob);
    job.apply(first.event(Update::Progress(8)))?;
    job.apply(first.event(Update::Durable(5)))?;
    job.apply(Event::Pause)?;
    assert_eq!(job.attempt(), None);
    reject_all(&mut job, first, Error::StaleAttempt);
    job.apply(Event::Resume)?;
    let second = job.attempt().ok_or("not resumed")?;
    assert_eq!(second.generation(), 2);
    reject_all(&mut job, first, Error::StaleAttempt);
    assert_eq!((job.durable(), job.position()), (5, 5));
    job.apply(second.event(Update::Progress(10)))?;
    job.apply(second.event(Update::Retry))?;
    assert_eq!(job.state(), State::RetryWait);
    assert_eq!((job.durable(), job.position()), (5, 5));
    reject_all(&mut job, first, Error::StaleAttempt);
    job.apply(second.event(Update::RetryReady))?;
    let third = job.attempt().ok_or("not retried")?;
    assert_eq!(third.generation(), 3);
    reject_all(&mut job, second, Error::StaleAttempt);
    job.apply(third.event(Update::Retry))?;
    reject_all(&mut job, second, Error::StaleAttempt);
    assert_eq!(
        job.apply(third.event(Update::RetryExhausted))?,
        State::Failed(Failure::RetryExhausted)
    );
    Ok(())
}

#[test]
fn unsuccessful_stops_retain_only_the_durable_prefix() -> Result {
    for (update, expected) in [
        (None, State::Cancelled),
        (
            Some(Update::TransferFailed),
            State::Failed(Failure::Transfer),
        ),
        (
            Some(Update::CheckpointFailed),
            State::Failed(Failure::Checkpoint),
        ),
    ] {
        let mut job = Job::new(JobId(1), 5);
        let a = start(&mut job)?;
        job.apply(a.event(Update::Progress(5)))?;
        job.apply(a.event(Update::Durable(2)))?;
        assert_eq!(
            job.apply(update.map_or(Event::Cancel, |u| a.event(u)))?,
            expected
        );
        assert_eq!((job.durable(), job.position()), (2, 2));
        assert!(job.state().is_terminal());
        reject_all(&mut job, a, Error::Terminal(expected));
    }
    Ok(())
}

const CONTROLS: [Event; 4] = [Event::Start, Event::Pause, Event::Resume, Event::Cancel];

fn expected(state: State, event: Event) -> Option<State> {
    use State::{
        Cancelled, Failed, Paused, Publishing, Queued, RetryWait, Running, Succeeded, Verifying,
    };
    if state.is_terminal() {
        return None;
    }
    match event {
        Event::Start if state == Queued => Some(Running),
        Event::Resume if state == Paused => Some(Running),
        Event::Pause if state == Running => Some(Paused),
        Event::Cancel if state != Publishing => Some(Cancelled),
        Event::Callback(_, update) => match update {
            Update::Progress(_) | Update::Durable(_) if state == Running => Some(Running),
            Update::Verify if state == Running => Some(Verifying),
            Update::Verified if state == Verifying => Some(Publishing),
            Update::Published if state == Publishing => Some(Succeeded),
            Update::Retry if state == Running => Some(RetryWait),
            Update::RetryReady if state == RetryWait => Some(Running),
            Update::RetryExhausted if state == RetryWait => Some(Failed(Failure::RetryExhausted)),
            Update::TransferFailed if state == Running => Some(Failed(Failure::Transfer)),
            Update::CheckpointFailed if state == Running => Some(Failed(Failure::Checkpoint)),
            Update::VerificationFailed if state == Verifying => Some(Failed(Failure::Verification)),
            Update::PublicationFailed if state == Publishing => Some(Failed(Failure::Publication)),
            _ => None,
        },
        _ => None,
    }
}

#[test]
fn every_event_from_every_reachable_phase_including_all_terminal_outcomes() -> Result {
    use Update::{
        CheckpointFailed, PublicationFailed, Published, Retry, RetryExhausted, TransferFailed,
        VerificationFailed, Verified, Verify,
    };
    let id = JobId(9);
    let a = start(&mut Job::new(id, 5))?;
    let cb = |u| a.event(u);
    let paths: &[&[Event]] = &[
        &[],
        &[Event::Start],
        &[Event::Start, Event::Pause],
        &[Event::Start, cb(Retry)],
        &[Event::Start, cb(Verify)],
        &[Event::Start, cb(Verify), cb(Verified)],
        &[Event::Start, cb(Verify), cb(Verified), cb(Published)],
        &[Event::Cancel],
        &[Event::Start, cb(TransferFailed)],
        &[Event::Start, cb(CheckpointFailed)],
        &[Event::Start, cb(Retry), cb(RetryExhausted)],
        &[Event::Start, cb(Verify), cb(VerificationFailed)],
        &[
            Event::Start,
            cb(Verify),
            cb(Verified),
            cb(PublicationFailed),
        ],
    ];
    for path in paths {
        for event in CONTROLS.into_iter().chain(UPDATES.map(cb)) {
            let mut job = Job::new(id, 5);
            for &step in *path {
                job.apply(step)?;
                if step == Event::Start {
                    job.apply(cb(Update::Progress(5)))?;
                    job.apply(cb(Update::Durable(5)))?;
                }
            }
            let before = job.state();
            let token = job.attempt();
            let result = job.apply(event);
            if let Some(next) = expected(before, event) {
                assert_eq!(result, Ok(next), "{path:?}: {event:?}");
                assert_eq!(job.state(), next);
            } else {
                assert!(result.is_err(), "{path:?}: {event:?}");
                if before.is_terminal() {
                    assert_eq!(result, Err(Error::Terminal(before)));
                }
                assert_eq!((job.state(), job.attempt()), (before, token));
            }
            let prefix = if path.first() == Some(&Event::Start) {
                5
            } else {
                0
            };
            assert_eq!((job.durable(), job.position()), (prefix, prefix));
        }
    }
    Ok(())
}
