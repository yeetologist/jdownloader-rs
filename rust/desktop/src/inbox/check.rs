use crate::cli::{Cli, Error};
use iced::futures::{StreamExt, stream};
use std::collections::BTreeMap;

pub(crate) const PARALLEL: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Pending,
    Available(String),
    Unavailable(String),
}

#[derive(Default)]
pub(crate) struct Checks {
    pub(crate) results: BTreeMap<String, Status>,
    pub(crate) generation: u64,
    handle: Option<iced::task::Handle>,
}

impl Checks {
    pub(crate) fn running(&self) -> bool {
        self.handle.is_some()
    }

    pub(crate) fn begin(&mut self, names: impl Iterator<Item = String>) -> u64 {
        self.cancel();
        for name in names {
            self.results.insert(name, Status::Pending);
        }
        self.generation += 1;
        self.generation
    }

    pub(crate) fn attach(&mut self, handle: iced::task::Handle) {
        self.handle = Some(handle.abort_on_drop());
    }

    pub(crate) fn cancel(&mut self) -> bool {
        self.results.retain(|_, status| *status != Status::Pending);
        self.handle.take().is_some_and(|handle| {
            handle.abort();
            true
        })
    }

    pub(crate) fn record(&mut self, generation: u64, name: String, result: Result<String, Error>) {
        if generation != self.generation || self.handle.is_none() {
            return;
        }
        let status = match result.and_then(|report| metadata(&report)) {
            Ok((true, info)) => Status::Available(info),
            Ok((false, info)) => Status::Unavailable(info),
            Err(error) => Status::Unavailable(format!("Check failed: {error}")),
        };
        self.results.insert(name, status);
    }

    pub(crate) fn finish(&mut self, generation: u64) -> bool {
        if generation != self.generation {
            return false;
        }
        self.cancel();
        true
    }

    pub(crate) fn summary(&self) -> Option<String> {
        let mut counts = [0; 3];
        for status in self.results.values() {
            counts[match status {
                Status::Pending => 0,
                Status::Available(_) => 1,
                Status::Unavailable(_) => 2,
            }] += 1;
        }
        (counts.iter().sum::<usize>() > 0).then(|| {
            format!(
                "Checks   /   {} available   /   {} unavailable or failed   /   {} pending",
                counts[1], counts[2], counts[0]
            )
        })
    }
}

pub(crate) fn run(
    cli: Cli,
    jobs: Vec<(u64, String)>,
) -> impl iced::futures::Stream<Item = (String, Result<String, Error>)> {
    stream::iter(jobs)
        .map(move |(id, name)| {
            let cli = cli.clone();
            async move {
                let result = cli.check(id).await.and_then(|report| {
                    report
                        .strip_prefix(&format!("{id} "))
                        .map(str::to_owned)
                        .ok_or(Error::Format)
                });
                (name, result)
            }
        })
        .buffer_unordered(PARALLEL)
}

pub(crate) fn metadata(report: &str) -> Result<(bool, String), Error> {
    let report = report.strip_prefix("status=").ok_or(Error::Format)?;
    let (status, rest) = report.split_once(" available=").ok_or(Error::Format)?;
    let status = status.parse::<u16>().map_err(|_| Error::Format)?;
    let (available, rest) = rest.split_once(" type=").ok_or(Error::Format)?;
    let (ok, state) = match available {
        "true" => (true, "Available"),
        "false" => (false, "Unavailable"),
        _ => return Err(Error::Format),
    };
    let (_, rest) = rest.split_once(" length=").ok_or(Error::Format)?;
    let (length, _) = rest.split_once(" filename=").ok_or(Error::Format)?;
    let size = if length == "unknown" {
        "Size unknown".to_owned()
    } else {
        format!(
            "{} bytes",
            length.parse::<u64>().map_err(|_| Error::Format)?
        )
    };
    let note = file_pass_note(report).map_or_else(String::new, |rule| {
        format!("   /   Filtered after check by {rule}")
    });
    Ok((
        ok,
        format!("{state}   /   HTTP {status}   /   {size}{note}"),
    ))
}

fn file_pass_note(report: &str) -> Option<String> {
    let line = report
        .lines()
        .find_map(|line| line.split_once(" filtered pass=file rule="))?
        .1;
    let rule = line.split(" reason=").next().unwrap_or(line);
    Some(rule.chars().take(64).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_pass_filtering_is_shown_with_the_rule_name() {
        let report = "status=200 available=true type=unknown length=12 filename=a.bin\n\
                      4 filtered pass=file rule=Tiny files reason=size Matched: Verified(12)\n";
        assert_eq!(
            metadata(report).unwrap().1,
            "Available   /   HTTP 200   /   12 bytes   /   Filtered after check by Tiny files"
        );
    }

    #[test]
    fn only_typed_fields_are_displayed() {
        let report = "status=206 available=true type=secret length=129 filename=secret\n";
        assert_eq!(
            metadata(report).unwrap(),
            (true, "Available   /   HTTP 206   /   129 bytes".into())
        );
        assert_eq!(
            metadata(&report.replace("129", "secret")),
            Err(Error::Format)
        );
        let missing = "status=404 available=false type=unknown length=unknown filename=unknown";
        assert_eq!(
            metadata(missing).unwrap(),
            (
                false,
                "Unavailable   /   HTTP 404   /   Size unknown".into()
            )
        );
    }

    #[test]
    fn stale_or_cancelled_results_are_ignored() {
        let mut checks = Checks::default();
        let first = checks.begin(["a".to_owned(), "b".to_owned()].into_iter());
        let (_, handle) = iced::Task::<()>::none().abortable();
        checks.attach(handle);
        checks.record(
            first,
            "a".into(),
            Ok("status=200 available=true type=x length=1 filename=x".into()),
        );
        checks.record(first, "b".into(), Err(Error::Busy));
        assert!(matches!(checks.results["b"], Status::Unavailable(_)));
        checks.results.insert("c".into(), Status::Pending);
        assert!(checks.cancel());
        assert!(!checks.running());
        assert!(!checks.results.contains_key("c"));
        checks.record(first, "c".into(), Err(Error::Busy));
        assert!(!checks.results.contains_key("c"));
        let second = checks.begin(std::iter::once("c".to_owned()));
        assert!(!checks.finish(first));
        assert_eq!(
            checks.summary().unwrap(),
            "Checks   /   1 available   /   1 unavailable or failed   /   1 pending"
        );
        assert!(checks.finish(second));
        assert!(!checks.results.contains_key("c"));
    }

    fn serve() -> (u16, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let peak = std::sync::Arc::new(AtomicUsize::new(0));
        let active = std::sync::Arc::new(AtomicUsize::new(0));
        let seen = std::sync::Arc::clone(&peak);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let (peak, active) = (std::sync::Arc::clone(&peak), std::sync::Arc::clone(&active));
                std::thread::spawn(move || {
                    let mut buf = [0; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let now = active.fetch_add(1, SeqCst) + 1;
                    peak.fetch_max(now, SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    let head = if String::from_utf8_lossy(&buf[..n]).contains("gone") {
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_owned()
                    } else {
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-0/9\r\nContent-Length: 1\r\n\r\nx".to_owned()
                    };
                    let _ = stream.write_all(head.as_bytes());
                    active.fetch_sub(1, SeqCst);
                });
            }
        });
        (port, seen)
    }

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn bulk_checks_are_bounded_and_cancellable_over_loopback() {
        let dir = tempfile::tempdir().unwrap();
        let cli = Cli::built(dir.path()).unwrap();
        let (port, peak) = serve();
        let input: String = (1..=10)
            .map(|i| {
                let name = if i == 3 { "gone" } else { "f" };
                format!("http://127.0.0.1:{port}/{name}{i}.bin")
            })
            .collect::<Vec<_>>()
            .join("\n");
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            cli.run(crate::model::Command::Grab, input).await.unwrap();
            let jobs: Vec<(u64, String)> = (1..=10).map(|i| (i, i.to_string())).collect();
            let results: BTreeMap<String, Result<String, Error>> =
                run(cli.clone(), jobs.clone()).collect().await;
            assert_eq!(results.len(), 10);
            assert!(metadata(results["1"].as_ref().unwrap()).unwrap().0);
            assert!(!metadata(results["3"].as_ref().unwrap()).unwrap().0);
            let peak = peak.load(std::sync::atomic::Ordering::SeqCst);
            assert!((2..=PARALLEL).contains(&peak), "peak {peak}");
            let started = std::time::Instant::now();
            let partial: Vec<_> = run(cli, jobs).take(2).collect().await;
            assert_eq!(partial.len(), 2);
            assert!(started.elapsed() < std::time::Duration::from_secs(5));
        });
    }
}
