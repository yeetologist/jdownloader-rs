use jd_download::{
    checkpoint::JobId,
    scheduler::{Cancellation, Error, HostKey, Lease, Scheduler},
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

#[test]
fn worker_observes_cancellation_before_the_slot_is_released() -> Result<(), Error> {
    use jd_download::writecancel::{CancelWriter, State};
    use std::io::Write;
    use std::sync::mpsc;

    let mut scheduler = Scheduler::new(1, 1)?;
    scheduler.enqueue(JobId(1), HostKey(1), 1)?;
    scheduler.enqueue(JobId(2), HostKey(2), 1)?;
    let lease = scheduler.dispatch().unwrap();
    let (resume, wait) = mpsc::channel();
    let (started, ready) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let mut writer = CancelWriter::new(Vec::new(), lease.token());
        writer.write_all(b"prefix").unwrap();
        started.send(()).unwrap();
        wait.recv().unwrap();
        assert!(writer.write_all(b"tail").is_err());
        assert_eq!(writer.state(), State::Cancelled);
        assert_eq!(writer.written(), 6);
        lease
    });
    ready.recv().unwrap();
    assert_eq!(scheduler.cancel(JobId(1))?, Cancellation::Requested);
    assert!(scheduler.dispatch().is_none());
    resume.send(()).unwrap();
    let stopped = worker.join().unwrap();
    assert!(scheduler.dispatch().is_none());
    scheduler.complete(&stopped)?;
    let next = scheduler.dispatch().unwrap();
    assert_eq!(next.job(), JobId(2));
    assert!(!next.token().is_cancelled());
    scheduler.complete(&next)
}

#[test]
fn generated_saturation_and_churn_preserve_capacity_and_job_ownership() -> Result<(), Error> {
    use jd_download::scheduler::Lease;
    use std::collections::HashMap;

    let mut seed = 16_122_026_u64;
    let mut draw = |bound| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 32) % bound
    };
    for global in 1..=6 {
        for per_host in 1..=3 {
            let mut scheduler = Scheduler::new(global, per_host)?;
            let mut waiting = HashMap::new();
            let mut active: Vec<Lease> = Vec::new();
            let mut retired = None;
            for _ in 0..1_000 {
                let job = JobId(draw(16));
                let host = HostKey(draw(4));
                let running = active.iter().find(|lease| lease.job() == job);
                match draw(10) {
                    0..=3 => {
                        let priority = u8::try_from(draw(256)).unwrap();
                        let result = scheduler.enqueue(job, host, priority);
                        if running.is_some() || waiting.contains_key(&job) {
                            assert_eq!(result, Err(Error::DuplicateJob));
                        } else {
                            result?;
                            waiting.insert(job, host);
                        }
                    }
                    4 | 5 => {
                        let result = scheduler.cancel(job);
                        if let Some(lease) = running {
                            assert_eq!(result?, Cancellation::Requested);
                            assert!(lease.token().is_cancelled());
                        } else if waiting.remove(&job).is_some() {
                            assert_eq!(result?, Cancellation::Removed);
                        } else {
                            assert_eq!(result, Err(Error::UnknownJob));
                        }
                    }
                    6 | 7 if !active.is_empty() => {
                        let index = usize::try_from(draw(6)).unwrap() % active.len();
                        let lease = active.swap_remove(index);
                        scheduler.complete(&lease)?;
                        retired = Some(lease);
                    }
                    8 => scheduler.advance(draw(300)),
                    _ => {
                        if let Some(stale) = &retired {
                            assert_eq!(scheduler.complete(stale), Err(Error::StaleLease));
                        }
                    }
                }
                while let Some(lease) = scheduler.dispatch() {
                    assert!(!lease.token().is_cancelled());
                    assert_eq!(waiting.remove(&lease.job()), Some(lease.host()));
                    active.push(lease);
                }
                assert_eq!(scheduler.queued(), waiting.len());
                assert_eq!(scheduler.running(), active.len());
                assert!(active.len() <= global);
                for host in (0..4).map(HostKey) {
                    let used = active.iter().filter(|lease| lease.host() == host).count();
                    assert_eq!(scheduler.running_on(host), used);
                    assert!(used <= per_host);
                    if active.len() < global && used < per_host {
                        assert!(!waiting.values().any(|&key| key == host));
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn forced_jobs_use_the_extra_lane_first_and_release_it() -> Result<(), Error> {
    let mut scheduler = Scheduler::new(1, 8)?;
    for id in 1..=6 {
        scheduler.enqueue(JobId(id), HostKey(0), 0)?;
    }
    let forced = |job: JobId| job.0 >= 3;
    let normal = scheduler
        .dispatch_forced(0, &forced)
        .ok_or(Error::UnknownJob)?;
    assert_eq!(normal.job(), JobId(1));
    let mut lane = Vec::new();
    while let Some(lease) = scheduler.dispatch_forced(2, &forced) {
        lane.push(lease);
    }
    assert_eq!(
        lane.iter().map(Lease::job).collect::<Vec<_>>(),
        [JobId(3), JobId(4)]
    );
    assert_eq!((scheduler.running(), scheduler.running_forced()), (3, 2));
    scheduler.complete(&normal)?;
    assert!(scheduler.dispatch_forced(2, &forced).is_none());
    scheduler.complete(&lane[0])?;
    let next = scheduler
        .dispatch_forced(2, &forced)
        .ok_or(Error::UnknownJob)?;
    assert_eq!(next.job(), JobId(5));
    assert_eq!(scheduler.running_forced(), 2);
    for lease in [&lane[1], &next] {
        scheduler.complete(lease)?;
    }
    let rest = scheduler
        .dispatch_forced(2, &forced)
        .ok_or(Error::UnknownJob)?;
    assert_eq!(rest.job(), JobId(6));
    assert!(scheduler.dispatch_forced(2, &forced).is_none());
    assert_eq!(scheduler.running_forced(), 1);
    Ok(())
}

#[test]
fn forced_jobs_still_respect_host_limits_and_zero_extra() -> Result<(), Error> {
    let mut scheduler = Scheduler::new(1, 1)?;
    scheduler.enqueue(JobId(1), HostKey(0), 0)?;
    scheduler.enqueue(JobId(2), HostKey(0), 0)?;
    scheduler.enqueue(JobId(3), HostKey(1), 0)?;
    let all = |_: JobId| true;
    let first = scheduler
        .dispatch_forced(5, &all)
        .ok_or(Error::UnknownJob)?;
    let second = scheduler
        .dispatch_forced(5, &all)
        .ok_or(Error::UnknownJob)?;
    assert_ne!(first.host(), second.host());
    assert!(scheduler.dispatch_forced(5, &all).is_none());
    assert!(scheduler.dispatch_forced(0, &all).is_none());
    Ok(())
}
