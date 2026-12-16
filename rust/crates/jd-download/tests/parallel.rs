use jd_download::{
    checkpoint::JobId,
    parallel::{Error, Task, run},
    scheduler::HostKey,
};
use jd_form::cancel::CancelToken;
use std::{
    sync::{
        Arc, Barrier, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

fn tasks(count: u64, host: u64) -> Vec<Task<u64>> {
    (0..count)
        .map(|id| Task {
            job: JobId(id),
            host: HostKey(host),
            value: id,
        })
        .collect()
}

#[test]
fn runs_callbacks_concurrently_and_preserves_input_order() -> Result<(), Error> {
    let barrier = Arc::new(Barrier::new(4));
    let peak = Arc::new(AtomicUsize::new(0));
    let active = Arc::new(AtomicUsize::new(0));
    let output = run(tasks(4, 1), 4, 4, {
        let barrier = Arc::clone(&barrier);
        let peak = Arc::clone(&peak);
        let active = Arc::clone(&active);
        move |value, _token: CancelToken| {
            let now = active.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            barrier.wait();
            active.fetch_sub(1, Ordering::SeqCst);
            value * 2
        }
    })?;
    assert!(peak.load(Ordering::SeqCst) > 1);
    assert_eq!(
        output,
        (0..4).map(|id| (JobId(id), id * 2)).collect::<Vec<_>>()
    );
    Ok(())
}

#[test]
fn enforces_global_and_per_host_limits() -> Result<(), Error> {
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let host_active = Arc::new(Mutex::new([0_usize; 2]));
    let host_peak = Arc::new(Mutex::new([0_usize; 2]));
    run(
        (0..12)
            .map(|id| Task {
                job: JobId(id),
                host: HostKey(id % 2),
                value: id,
            })
            .collect(),
        3,
        1,
        {
            let active = Arc::clone(&active);
            let peak = Arc::clone(&peak);
            let host_active = Arc::clone(&host_active);
            let host_peak = Arc::clone(&host_peak);
            move |value, _token| {
                let current = active.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(current, Ordering::SeqCst);
                let host = usize::try_from(value % 2).unwrap_or_default();
                {
                    let mut counts = host_active
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    counts[host] += 1;
                    let mut peaks = host_peak
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    peaks[host] = peaks[host].max(counts[host]);
                }
                thread::sleep(Duration::from_millis(2));
                host_active
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)[host] -= 1;
                active.fetch_sub(1, Ordering::SeqCst);
                value
            }
        },
    )?;
    assert!(peak.load(Ordering::SeqCst) <= 3);
    assert_eq!(
        *host_peak
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        [1, 1]
    );
    Ok(())
}

#[test]
fn rejects_invalid_batches_and_reports_panics() {
    assert!(matches!(
        run(tasks(0, 1), 0, 1, |value, _| value),
        Err(Error::Schedule(_))
    ));
    assert!(matches!(
        run(tasks(1, 1), 1, 0, |value, _| value),
        Err(Error::Schedule(_))
    ));
    let mut duplicate = tasks(1, 1);
    duplicate.push(Task {
        job: JobId(0),
        host: HostKey(2),
        value: 9,
    });
    assert!(matches!(
        run(duplicate, 2, 1, |value, _| value),
        Err(Error::Schedule(_))
    ));
    assert!(matches!(
        run(tasks(2, 1), 2, 2, |_, _| std::panic::resume_unwind(
            Box::new("synthetic")
        )),
        Err(Error::WorkerPanicked)
    ));
}

#[test]
fn package_priority_precedes_host_rotation_and_preserves_ties() -> Result<(), Error> {
    let mut input = tasks(4, 1);
    input[1].host = HostKey(2);
    let order = Mutex::new(Vec::new());
    jd_download::parallel::run_prioritized(
        input,
        1,
        1,
        |id| match id.0 {
            0 => i32::MIN,
            1 => 0,
            _ => i32::MAX,
        },
        |value, _| {
            order
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(value);
        },
    )?;
    assert_eq!(
        order
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        [2, 3, 1, 0]
    );
    Ok(())
}
