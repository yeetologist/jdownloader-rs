use jd_download::waits::{self, BUDGET_WAIT, Cause, Deferral, Provider, Scope, Waits};
use std::{fs, time::Duration};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const NOW: u64 = 1_800_000_000_000;

#[test]
fn java_status_tables_choose_scope_and_wait() {
    let file = |m| {
        Some(Deferral {
            cause: Cause::FileUnavailable,
            wait: Duration::from_secs(m),
        })
    };
    let host = |m| {
        Some(Deferral {
            cause: Cause::HostUnavailable,
            wait: Duration::from_secs(m),
        })
    };
    assert_eq!(waits::status(Provider::Direct, 503), file(900));
    assert_eq!(waits::status(Provider::Direct, 504), file(900));
    assert_eq!(waits::status(Provider::Direct, 408), file(900));
    assert_eq!(waits::status(Provider::Direct, 429), host(300));
    assert_eq!(waits::status(Provider::Direct, 404), None);
    assert_eq!(waits::status(Provider::Direct, 500), None);
    assert_eq!(waits::status(Provider::Bunkr, 403), file(600));
    assert_eq!(waits::status(Provider::Bunkr, 416), host(30));
    assert_eq!(waits::status(Provider::Bunkr, 429), file(60));
    assert_eq!(waits::status(Provider::Bunkr, 502), host(60));
    assert_eq!(waits::status(Provider::Bunkr, 503), file(120));
    assert_eq!(waits::status(Provider::Filester, 429), host(60));
    assert_eq!(waits::maintenance().wait, Duration::from_hours(2));
    assert_eq!(
        waits::network(),
        Deferral {
            cause: Cause::Connection,
            wait: Duration::from_secs(15)
        }
    );
    assert_eq!(waits::unknown_io().wait, Duration::from_mins(10));
    let base = waits::status(Provider::Direct, 429).unwrap_or_else(waits::retry);
    assert_eq!(
        waits::with_retry_after(base, Some(Duration::from_secs(10))).wait,
        Duration::from_mins(5)
    );
    assert_eq!(
        waits::with_retry_after(base, Some(Duration::from_mins(15))).wait,
        Duration::from_mins(15)
    );
    assert_eq!(
        waits::with_retry_after(base, Some(Duration::from_hours(72))).wait,
        Duration::from_hours(72)
    );
}

#[test]
fn host_waits_block_every_job_on_the_host_and_job_waits_only_one() {
    let mut list = Waits::default();
    list.defer(
        1,
        "Example.TEST",
        waits::status(Provider::Direct, 429).unwrap_or_else(waits::retry),
        "http-429",
        NOW,
    );
    list.defer(2, "other.test", waits::network(), "io-TimedOut", NOW);
    assert!(list.blocking(7, "example.test", NOW + 1).is_some());
    assert!(list.blocking(7, "other.test", NOW + 1).is_none());
    assert!(list.blocking(2, "other.test", NOW + 1).is_some());
    assert!(list.blocking(2, "other.test", NOW + 15_000).is_none());
    assert_eq!(list.next_due(NOW), Some(Duration::from_secs(15)));
    assert!(list.clear_host("EXAMPLE.test"));
    assert!(list.blocking(7, "example.test", NOW + 1).is_none());
    assert!(list.clear_job(2));
    assert_eq!(list.next_due(NOW), None);
}

#[test]
fn retry_results_are_bounded_then_wait_thirty_minutes() {
    let mut list = Waits::default();
    for attempt in 1..=5 {
        let wait = list.defer(3, "h.test", waits::retry(), "retry", NOW);
        assert_eq!((wait.cause, wait.retries), (Cause::Retry, attempt));
        list.prune(NOW);
        assert!(list.blocking(3, "h.test", NOW).is_none());
    }
    let wait = list.defer(3, "h.test", waits::retry(), "retry", NOW);
    assert_eq!(wait.cause, Cause::FileUnavailable);
    assert_eq!(wait.remaining(NOW), BUDGET_WAIT);
    list.prune(NOW + 1_800_000);
    assert_eq!(list.entries(), []);
    assert_eq!(
        list.defer(3, "h.test", waits::retry(), "retry", NOW)
            .retries,
        1
    );
    list.defer(3, "h.test", waits::network(), "io", NOW);
    list.prune(NOW + 20_000);
    assert_eq!(
        list.defer(3, "h.test", waits::retry(), "retry", NOW)
            .retries,
        1
    );
}

#[test]
fn countdowns_survive_restart_and_clock_regression_is_bounded() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let entry = Waits::update(root, |list| {
        list.defer(
            9,
            "h.test",
            waits::status(Provider::Direct, 503).unwrap_or_else(waits::retry),
            "http-503",
            waits::now_ms(),
        )
    })?;
    assert_eq!(entry.scope, Scope::Job(9));
    let reloaded = Waits::load(root)?;
    let left = reloaded
        .blocking(9, "h.test", waits::now_ms())
        .map(|w| w.remaining(waits::now_ms()))
        .unwrap_or_default();
    assert!(left > Duration::from_secs(890) && left <= Duration::from_mins(15));
    let mut shifted = reloaded;
    shifted.prune(entry.since_ms - 3_600_000);
    let wait = &shifted.entries()[0];
    assert_eq!(
        wait.remaining(entry.since_ms - 3_600_000),
        Duration::from_mins(15)
    );
    Ok(())
}

#[test]
fn corrupt_or_future_state_is_reported_not_ignored() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(root.join(waits::FILE), "{")?;
    assert!(matches!(Waits::load(root), Err(waits::Error::Corrupt)));
    assert!(Waits::update(root, Waits::clear_all).is_err());
    assert_eq!(fs::read(root.join(waits::FILE))?, b"{");
    fs::write(root.join(waits::FILE), r#"{"version":2,"entries":[]}"#)?;
    assert!(matches!(Waits::load(root), Err(waits::Error::Version(2))));
    let backwards = r#"{"version":1,"entries":[{"scope":{"job":1},"cause":"connection","since_ms":5,"until_ms":4,"detail":"x"}]}"#;
    fs::write(root.join(waits::FILE), backwards)?;
    assert!(matches!(Waits::load(root), Err(waits::Error::Corrupt)));
    fs::remove_file(root.join(waits::FILE))?;
    assert_eq!(Waits::load(root)?, Waits::default());
    Ok(())
}

#[test]
fn ten_thousand_waits_persist_and_answer_lookups() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let started = std::time::Instant::now();
    let now = waits::now_ms();
    Waits::update(root, |list| {
        for job in 1..=10_000 {
            list.defer(job, "bulk.test", waits::network(), "io-TimedOut", now);
        }
    })?;
    let written = started.elapsed();
    let index = waits::Index::new(&Waits::load(root)?);
    let lookups = std::time::Instant::now();
    let blocked = (1..=10_000)
        .filter(|job| index.blocking(*job, "bulk.test", now).is_some())
        .count();
    eprintln!(
        "10k waits: write {written:?}, 10k lookups {:?}",
        lookups.elapsed()
    );
    assert_eq!(blocked, 10_000);
    Ok(())
}

#[test]
fn server_deadlines_are_never_shortened() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let now = waits::now_ms();
    let three_days = Duration::from_hours(72);
    let throttled = waits::with_retry_after(waits::retry(), Some(three_days));
    Waits::update(root, |list| {
        for _ in 0..5 {
            list.defer(4, "h.test", waits::retry(), "retry", now);
        }
        list.defer(4, "h.test", throttled, "retry", now);
        list.defer(5, "h.test", throttled, "retry", now);
    })?;
    let list = Waits::load(root)?;
    let budget = list
        .blocking(4, "h.test", now)
        .map(|w| (w.cause, w.remaining(now)));
    assert_eq!(budget, Some((Cause::FileUnavailable, three_days)));
    let single = list
        .blocking(5, "h.test", now)
        .map(|w| (w.cause, w.remaining(now)));
    assert_eq!(single, Some((Cause::Retry, three_days)));
    assert_eq!(list.next_due(now), Some(three_days));
    Ok(())
}

#[test]
fn clear_eligible_job_preserves_host_waits_and_binding_server_deadlines() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let now = waits::now_ms();
    Waits::update(root, |list| {
        list.defer(1, "h.test", waits::temporary(), "http-503", now);
        list.defer_with_server_deadline(
            2,
            "h.test",
            waits::with_retry_after(
                waits::status(Provider::Direct, 503).unwrap(),
                Some(Duration::from_secs(30)),
            ),
            Some(Duration::from_secs(30)),
            "http-503",
            now,
        );
        list.defer(3, "h.test", waits::host_blocked(), "http-429", now);
    })?;

    let mut list = Waits::load(root)?;
    assert_eq!(
        list.clear_eligible_job(1, now + 1000),
        waits::ClearJobResult::Cleared
    );
    assert_eq!(
        list.clear_eligible_job(2, now + 1000),
        waits::ClearJobResult::PreservedServerDeadline(now + 30_000)
    );
    assert_eq!(
        list.blocking(2, "other.test", now + 1000)
            .map(|w| w.remaining(now + 1000)),
        Some(Duration::from_secs(29))
    );
    assert_eq!(
        list.clear_eligible_job(2, now + 31_000),
        waits::ClearJobResult::Cleared
    );
    assert!(list.blocking(99, "h.test", now + 1000).is_some());
    Ok(())
}
