use crate::model::{Command, Data, Job, Link};
use reqwest::Url;
use std::{env, ffi::OsString, path::PathBuf, process::Stdio};
use tokio::{io::AsyncWriteExt, process::Command as Process};

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("Usage: jd-desktop [--state DIR]")]
    Usage,
    #[error(
        "Cannot launch jd-cli. Install it beside jd-desktop or set JD_CLI to its absolute path."
    )]
    Launch,
    #[error("Lost communication with jd-cli. Refresh to check the queue.")]
    Pipe,
    #[error("Unexpected jd-cli output. Check that the two binaries match.")]
    Format,
    #[error("Cannot read the queue. Check the state directory and close other queue writers.")]
    Read,
    #[error("Could not read progress. The last snapshot may be stale.")]
    Snapshot,
    #[error("Some downloads failed or could not start. Check job states and output permissions.")]
    Start,
    #[error("Use a public Bunkr album or file address without credentials, query or fragment.")]
    Page,
    #[error("Enter links or paste up to 1 MiB of text.")]
    Input,
    #[error("Collection failed. Check the input or page availability.")]
    Grab,
    #[error(
        "Could not queue every link. Check filenames, existing destinations and page availability."
    )]
    Promote,
    #[error("Could not clear the inbox. Check the CLI version and queue lock.")]
    Clear,
    #[error("Job control failed. Refresh and check the job state.")]
    Control,
}

#[derive(Clone)]
pub struct Cli {
    path: PathBuf,
    state: PathBuf,
    cwd: PathBuf,
}

impl Cli {
    pub fn new() -> Result<Self, Error> {
        let state = state_dir(env::args_os().skip(1))?;
        let path = if let Some(path) = env::var_os("JD_CLI") {
            let path = PathBuf::from(path);
            if !path.is_absolute() {
                return Err(Error::Launch);
            }
            path
        } else {
            env::current_exe()
                .map_err(|_| Error::Launch)?
                .with_file_name(format!("jd-cli{}", env::consts::EXE_SUFFIX))
        };
        Ok(Self {
            path,
            state,
            cwd: env::current_dir().map_err(|_| Error::Launch)?,
        })
    }

    fn process(&self, args: &[&str], pipe: bool) -> Process {
        let mut child = Process::new(&self.path);
        child
            .current_dir(&self.cwd)
            .arg("--state")
            .arg(&self.state)
            .args(args)
            .stdin(if pipe { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        child.creation_flags(0x0800_0000);
        child
    }

    async fn call(
        &self,
        args: &[&str],
        input: Option<&str>,
        failure: Error,
    ) -> Result<String, Error> {
        let mut child = self
            .process(args, input.is_some())
            .spawn()
            .map_err(|_| Error::Launch)?;
        if let Some(input) = input {
            let mut stdin = child.stdin.take().ok_or(Error::Pipe)?;
            stdin
                .write_all(input.as_bytes())
                .await
                .map_err(|_| Error::Pipe)?;
        }
        let output = child.wait_with_output().await.map_err(|_| Error::Pipe)?;
        if !output.status.success() {
            return Err(failure);
        }
        String::from_utf8(output.stdout).map_err(|_| Error::Format)
    }

    pub async fn refresh(&self) -> Result<Data, Error> {
        let mut data = Data::default();
        for line in self.call(&["list"], None, Error::Read).await?.lines() {
            let job = Job::parse(line, false)?;
            data.jobs.insert(job.id, job);
        }
        for line in self.call(&["links"], None, Error::Read).await?.lines() {
            let link = Link::parse(line)?;
            if data.links.last().is_some_and(|last| last.id >= link.id) {
                return Err(Error::Format);
            }
            data.links.push(link);
        }
        for line in self.call(&["packages"], None, Error::Read).await?.lines() {
            let (priority, label) = line.split_once(' ').ok_or(Error::Format)?;
            data.packages.push((
                priority.parse().map_err(|_| Error::Format)?,
                crate::model::label(label),
            ));
        }
        Ok(data)
    }

    pub async fn status(&self) -> Result<Vec<Job>, Error> {
        self.call(&["status"], None, Error::Snapshot)
            .await?
            .lines()
            .map(|line| Job::parse(line, true))
            .collect()
    }

    pub async fn run(&self, command: Command, input: String) -> Result<(), Error> {
        match command {
            Command::Grab => self.call(&["grab", "-"], Some(&input), Error::Grab).await?,
            Command::Bunkr => {
                self.call(&["grab", page(&input)?.as_str()], None, Error::Grab)
                    .await?
            }
            Command::Promote(id) => {
                self.call(&["add-link", &id.to_string()], None, Error::Promote)
                    .await?
            }
            Command::PromoteAll => {
                self.call(&["add-links", "all"], None, Error::Promote)
                    .await?
            }
            Command::Clear => {
                self.call(&["remove-links", "all"], None, Error::Clear)
                    .await?
            }
            Command::Start => self.call(&["start"], None, Error::Start).await?,
            Command::Control(id, action) => {
                self.call(&[action.verb(), &id.to_string()], None, Error::Control)
                    .await?
            }
        };
        Ok(())
    }
}

fn state_dir(mut args: impl Iterator<Item = OsString>) -> Result<PathBuf, Error> {
    match (args.next(), args.next(), args.next()) {
        (None, None, None) => Ok(".jd-state".into()),
        (Some(flag), Some(dir), None) if flag == "--state" && !dir.is_empty() => Ok(dir.into()),
        _ => Err(Error::Usage),
    }
}

fn page(input: &str) -> Result<Url, Error> {
    let raw = input.trim();
    let url = Url::parse(raw).map_err(|_| Error::Page)?;
    if raw.chars().any(char::is_whitespace)
        || url.scheme() != "https"
        || url.host_str() != Some("bunkr.cr")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !(url.path().starts_with("/a/") || url.path().starts_with("/f/"))
    {
        return Err(Error::Page);
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Action;

    #[test]
    fn only_state_is_accepted() {
        let parse = |args: &[&str]| state_dir(args.iter().map(OsString::from));
        assert_eq!(parse(&[]).unwrap(), PathBuf::from(".jd-state"));
        assert_eq!(
            parse(&["--state", "queue dir"]).unwrap(),
            PathBuf::from("queue dir")
        );
        for invalid in [
            &["--state"][..],
            &["--state", ""],
            &["--state", "q", "start"],
            &["start"],
        ] {
            assert_eq!(parse(invalid), Err(Error::Usage));
        }
    }

    #[test]
    fn remote_grab_rejects_local_files_and_sensitive_urls() {
        assert!(page("https://bunkr.cr/a/test").is_ok());
        assert!(page("https://bunkr.cr/f/test").is_ok());
        for raw in [
            "file.html",
            "https://example.test/a/test",
            "https://bunkr.cr/f/test?k=secret",
            "https://secret@bunkr.cr/f/test",
            "https://bunkr.cr/a/test#secret",
        ] {
            assert_eq!(page(raw), Err(Error::Page));
        }
    }

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn offline_cli() {
        let dir = tempfile::tempdir().unwrap();
        let cli = Cli {
            path: PathBuf::from(env::var_os("JD_DESKTOP_TEST_CLI").unwrap())
                .canonicalize()
                .unwrap(),
            cwd: dir.path().into(),
            state: dir.path().join("private state"),
        };
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                cli.run(
                    Command::Grab,
                    "https://example.test/a.bin\nhttps://example.test/b.bin".into(),
                )
                .await
                .unwrap();
                cli.call(
                    &["add-package", "Local files", "--priority", "4"],
                    None,
                    Error::Read,
                )
                .await
                .unwrap();
                let data = cli.refresh().await.unwrap();
                assert_eq!(data.links.len(), 2);
                assert_eq!(data.packages[0].0, 4);
                cli.run(Command::Promote(data.links[0].id), String::new())
                    .await
                    .unwrap();
                let jobs = cli.refresh().await.unwrap().jobs;
                assert_eq!(jobs[&1].state, "Queued");
                for (action, state) in [
                    (Action::Pause, "Paused"),
                    (Action::Resume, "Queued"),
                    (Action::Cancel, "Cancelled"),
                ] {
                    cli.run(Command::Control(1, action), String::new())
                        .await
                        .unwrap();
                    assert_eq!(cli.status().await.unwrap()[0].state, state);
                }
            });
    }
}
