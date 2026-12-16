use jd_download::{
    checkpoint::JobId,
    scheduler::{Cancellation, Error, HostKey, Scheduler},
};

#[test]
fn zero_limits_are_rejected() {
    assert!(matches!(Scheduler::new(0, 1), Err(Error::ZeroGlobalLimit)));
    assert!(matches!(Scheduler::new(1, 0), Err(Error::ZeroHostLimit)));
}

#[test]
fn filled_hosts_do_not_block_other_hosts_or_exceed_the_global_limit() -> Result<(), Error> {
    let mut scheduler = Scheduler::new(3, 2)?;
    let a = HostKey(0);
    let b = HostKey(u64::MAX);
    for id in 0..4 {
        scheduler.enqueue(JobId(id), a, 200)?;
    }
    scheduler.enqueue(JobId(4), b, 0)?;
    scheduler.enqueue(JobId(5), b, 0)?;
    let first = scheduler.dispatch().unwrap();
    let second = scheduler.dispatch().unwrap();
    let third = scheduler.dispatch().unwrap();
    assert_eq!(
        [first.job(), second.job(), third.job()],
        [JobId(0), JobId(1), JobId(4)]
    );
    assert_eq!((first.host(), third.host()), (a, b));
    assert_eq!(scheduler.running_on(a), 2);
    assert_eq!(scheduler.running(), 3);
    assert!(scheduler.dispatch().is_none());
    scheduler.complete(&third)?;
    let fourth = scheduler.dispatch().unwrap();
    assert_eq!(fourth.job(), JobId(5));
    scheduler.complete(&fourth)?;
    assert!(scheduler.dispatch().is_none());
    assert_eq!(scheduler.queued(), 2);
    assert_eq!(scheduler.running_on(b), 0);
    scheduler.complete(&second)?;
    assert_eq!(scheduler.dispatch().unwrap().job(), JobId(2));
    Ok(())
}

#[test]
fn duplicate_guards_cover_queued_running_and_cancelling_jobs() -> Result<(), Error> {
    let mut scheduler = Scheduler::new(2, 1)?;
    let id = JobId(u64::MAX);
    let a = HostKey(1);
    let b = HostKey(2);
    assert_eq!(scheduler.cancel(id), Err(Error::UnknownJob));
    scheduler.enqueue(id, a, 1)?;
    assert_eq!(scheduler.enqueue(id, b, 2), Err(Error::DuplicateJob));
    assert_eq!(scheduler.cancel(id)?, Cancellation::Removed);
    assert_eq!(scheduler.queued(), 0);
    assert!(scheduler.dispatch().is_none());
    scheduler.enqueue(id, b, 2)?;
    let lease = scheduler.dispatch().unwrap();
    assert_eq!(lease.host(), b);
    assert_eq!(scheduler.enqueue(id, a, 0), Err(Error::DuplicateJob));
    let token = lease.token();
    assert!(!token.is_cancelled());
    for _ in 0..2 {
        assert_eq!(scheduler.cancel(id)?, Cancellation::Requested);
        assert!(token.is_cancelled());
        assert_eq!(scheduler.enqueue(id, a, 0), Err(Error::DuplicateJob));
    }
    scheduler.enqueue(JobId(0), b, 1)?;
    assert!(scheduler.dispatch().is_none());
    assert_eq!(scheduler.running(), 1);
    scheduler.complete(&lease)?;
    assert_eq!(scheduler.dispatch().unwrap().job(), JobId(0));
    Ok(())
}

#[test]
fn only_the_matching_lease_can_release_a_slot_across_reuse_and_instances() -> Result<(), Error> {
    let mut scheduler = Scheduler::new(1, 1)?;
    let mut other = Scheduler::new(1, 1)?;
    let id = JobId(7);
    let host = HostKey(9);
    scheduler.enqueue(id, host, 0)?;
    other.enqueue(id, host, 0)?;
    let old = scheduler.dispatch().unwrap();
    let foreign = other.dispatch().unwrap();
    assert_eq!(scheduler.complete(&foreign), Err(Error::StaleLease));
    scheduler.complete(&old)?;
    assert_eq!(scheduler.complete(&old), Err(Error::StaleLease));
    scheduler.enqueue(id, host, 0)?;
    let current = scheduler.dispatch().unwrap();
    old.token().cancel();
    assert!(!current.token().is_cancelled());
    assert_eq!(scheduler.complete(&old), Err(Error::StaleLease));
    assert_eq!(scheduler.running_on(host), 1);
    assert_eq!(other.complete(&current), Err(Error::StaleLease));
    other.complete(&foreign)?;
    scheduler.complete(&current)?;
    assert_eq!((scheduler.running(), scheduler.queued()), (0, 0));
    Ok(())
}

#[test]
fn equal_priorities_rotate_hosts_and_preserve_local_fifo() -> Result<(), Error> {
    let mut scheduler = Scheduler::new(1, 4)?;
    for (id, host) in [(1, 9), (2, 9), (3, 9), (4, 2), (5, 3), (6, 2)] {
        scheduler.enqueue(JobId(id), HostKey(host), 0)?;
    }
    for id in [1, 4, 5, 2, 6, 3] {
        let lease = scheduler.dispatch().unwrap();
        assert_eq!(lease.job(), JobId(id));
        scheduler.complete(&lease)?;
    }
    assert!(scheduler.dispatch().is_none());
    Ok(())
}

#[test]
fn aging_saturates_and_new_arrivals_do_not_inherit_wait_time() -> Result<(), Error> {
    let mut scheduler = Scheduler::new(1, 1)?;
    let host = HostKey(2);
    scheduler.enqueue(JobId(1), host, 0)?;
    scheduler.advance(3);
    scheduler.enqueue(JobId(2), host, 4)?;
    let high = scheduler.dispatch().unwrap();
    assert_eq!(high.job(), JobId(2));
    scheduler.complete(&high)?;
    scheduler.enqueue(JobId(3), host, 4)?;
    let aged = scheduler.dispatch().unwrap();
    assert_eq!(aged.job(), JobId(1));
    scheduler.complete(&aged)?;
    scheduler.advance(u64::MAX);
    scheduler.advance(u64::MAX);
    scheduler.enqueue(JobId(4), host, u8::MAX)?;
    assert_eq!(scheduler.dispatch().unwrap().job(), JobId(3));
    Ok(())
}

#[test]
fn sustained_max_priority_traffic_cannot_starve_a_waiter() -> Result<(), Error> {
    let mut scheduler = Scheduler::new(1, 1)?;
    scheduler.enqueue(JobId(0), HostKey(0), 0)?;
    for id in 1..=256 {
        scheduler.enqueue(JobId(id), HostKey(id % 2), u8::MAX)?;
        let lease = scheduler.dispatch().unwrap();
        scheduler.complete(&lease)?;
        if lease.job() == JobId(0) {
            return Ok(());
        }
    }
    panic!("waiter starved");
}
