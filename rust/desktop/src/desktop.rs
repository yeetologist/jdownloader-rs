use crate::{App, Message, cli::Cli, model::Job};
use iced::{
    Element, Subscription, Task,
    widget::{checkbox, column, row, text},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const FILE: &str = "desktop-integration.json";
const VERSION: u32 = 1;
const BATCH: usize = 3;

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("Could not save desktop integration preferences in the state directory.")]
    Store,
    #[error("Desktop integration preferences are unreadable. Defaults are in use.")]
    Load,
    #[error("This job has no usable output folder yet.")]
    Path,
    #[error("No file manager accepted the request to open the folder.")]
    Open,
    #[error("The desktop notification service is unavailable.")]
    Notify,
    #[error("No system tray host is available in this session.")]
    Tray,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prefs {
    version: u32,
    pub notify: bool,
    pub tray: bool,
    #[serde(default)]
    pub close_to_tray: bool,
}

impl Prefs {
    fn read(state: &Path) -> Result<Self, Error> {
        match fs::read(state.join(FILE)) {
            Ok(bytes) => serde_json::from_slice::<Self>(&bytes)
                .ok()
                .filter(|prefs| prefs.version == VERSION)
                .ok_or(Error::Load),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self {
                version: VERSION,
                ..Self::default()
            }),
            Err(_) => Err(Error::Load),
        }
    }

    fn save(self, state: &Path) -> Result<(), Error> {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .recursive(true)
            .create(state)
            .map_err(|_| Error::Store)?;
        let bytes = serde_json::to_vec(&Self {
            version: VERSION,
            ..self
        })
        .map_err(|_| Error::Store)?;
        let mut file = tempfile::NamedTempFile::new_in(state).map_err(|_| Error::Store)?;
        file.write_all(&bytes).map_err(|_| Error::Store)?;
        file.as_file().sync_all().map_err(|_| Error::Store)?;
        file.persist(state.join(FILE)).map_err(|_| Error::Store)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrayAction {
    Show,
    Hide,
    Start,
    Quit,
}

#[derive(Clone, Copy, Debug)]
pub enum Msg {
    Notify(bool),
    Tray(bool),
    CloseToTray(bool),
    Reveal(u64),
    Opened(Result<(), Error>),
    Delivered(Result<(), Error>),
    TrayEvent(TrayAction),
    TrayFailed,
}

pub struct Desktop {
    pub prefs: Prefs,
    state: PathBuf,
    pub status: Option<Error>,
}

impl Desktop {
    pub fn load(state: &Path) -> Self {
        let (prefs, status) = match Prefs::read(state) {
            Ok(prefs) => (prefs, None),
            Err(error) => (
                Prefs {
                    version: VERSION,
                    ..Prefs::default()
                },
                Some(error),
            ),
        };
        Self {
            prefs,
            state: state.into(),
            status,
        }
    }

    fn set(&mut self, prefs: Prefs) {
        match prefs.save(&self.state) {
            Ok(()) => {
                self.prefs = prefs;
                self.status = None;
            }
            Err(error) => self.status = Some(error),
        }
    }

    pub fn tray_supported() -> bool {
        cfg!(target_os = "linux")
    }

    pub fn announce(
        &self,
        before: &BTreeMap<u64, String>,
        after: &BTreeMap<u64, Job>,
    ) -> Task<Message> {
        if !self.prefs.notify {
            return Task::none();
        }
        match summary(&changes(before, after)) {
            Some((title, body)) => Task::perform(deliver(title, body), |result| {
                Message::Desktop(Msg::Delivered(result))
            }),
            None => Task::none(),
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        if self.prefs.tray && Self::tray_supported() {
            tray::subscription()
        } else {
            Subscription::none()
        }
    }
}

pub fn states(jobs: &BTreeMap<u64, Job>) -> BTreeMap<u64, String> {
    jobs.iter()
        .map(|(id, job)| (*id, job.state.clone()))
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Change {
    pub name: String,
    pub failed: bool,
}

pub fn changes(before: &BTreeMap<u64, String>, after: &BTreeMap<u64, Job>) -> Vec<Change> {
    after
        .iter()
        .filter(|(id, job)| {
            matches!(job.state.as_str(), "Completed" | "Failed")
                && before
                    .get(id)
                    .is_some_and(|old| matches!(old.as_str(), "Queued" | "Running" | "Paused"))
        })
        .map(|(_, job)| Change {
            name: file_name(&job.name),
            failed: job.state == "Failed",
        })
        .collect()
}

fn file_name(value: &str) -> String {
    let name: String = Path::new(value)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | '&'))
        .take(120)
        .collect();
    if name.is_empty() {
        "Download".into()
    } else {
        name
    }
}

pub fn summary(changes: &[Change]) -> Option<(String, String)> {
    let failed = changes.iter().filter(|change| change.failed).count();
    let done = changes.len() - failed;
    match changes {
        [] => None,
        [one] if one.failed => Some(("Download failed".into(), one.name.clone())),
        [one] => Some(("Download complete".into(), one.name.clone())),
        _ if changes.len() <= BATCH => Some((
            title(done, failed),
            changes
                .iter()
                .map(|change| change.name.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        )),
        _ => Some((title(done, failed), "Open JDownloader for details.".into())),
    }
}

fn title(done: usize, failed: usize) -> String {
    match (done, failed) {
        (_, 0) => format!("{done} downloads complete"),
        (0, _) => format!("{failed} downloads failed"),
        _ => format!("{done} complete, {failed} failed"),
    }
}

async fn deliver(title: String, body: String) -> Result<(), Error> {
    let mut note = notify_rust::Notification::new();
    note.appname("JDownloader").summary(&title).body(&body);
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        note.show_async().await.map(drop).map_err(|_| Error::Notify)
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        tokio::task::spawn_blocking(move || note.show().map(drop).map_err(|_| Error::Notify))
            .await
            .map_err(|_| Error::Notify)?
    }
}

pub fn output(list: &str, id: u64) -> Result<PathBuf, Error> {
    list.lines()
        .find_map(|line| {
            let mut parts = line.splitn(3, ' ');
            let found = parts.next()?.parse::<u64>().ok()? == id;
            parts.next()?;
            found.then(|| PathBuf::from(parts.next().unwrap_or_default()))
        })
        .filter(|path| path.is_absolute() && path.parent().is_some())
        .ok_or(Error::Path)
}

#[derive(Debug, Eq, PartialEq)]
pub enum Target {
    Reveal(PathBuf),
    Folder(PathBuf),
}

pub fn target(path: &Path) -> Result<Target, Error> {
    if path.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
        return Ok(Target::Reveal(path.into()));
    }
    path.parent()
        .filter(|parent| parent.is_dir())
        .map(|parent| Target::Folder(parent.into()))
        .ok_or(Error::Path)
}

pub async fn locate(cli: &Cli, id: u64) -> Result<Target, Error> {
    let list = cli
        .call(&["list"], None, crate::cli::Error::Read)
        .await
        .map_err(|_| Error::Path)?;
    target(&output(&list, id)?)
}

async fn reveal(cli: Cli, id: u64) -> Result<(), Error> {
    let target = locate(&cli, id).await?;
    tokio::task::spawn_blocking(move || match target {
        Target::Reveal(path) => opener::reveal(path),
        Target::Folder(path) => opener::open(path),
    })
    .await
    .map_err(|_| Error::Open)?
    .map_err(|_| Error::Open)
}

#[cfg(target_os = "linux")]
mod tray {
    use super::{Msg, TrayAction};
    use crate::Message;
    use iced::{
        Subscription,
        futures::{Stream, channel::mpsc::Sender},
    };
    use ksni::{MenuItem, TrayMethods, menu::StandardItem};

    struct Icon(Sender<Message>);

    impl Icon {
        fn send(&mut self, action: TrayAction) {
            let _ = self.0.try_send(Message::Desktop(Msg::TrayEvent(action)));
        }
    }

    impl ksni::Tray for Icon {
        fn id(&self) -> String {
            "jdownloader-rs".into()
        }

        fn title(&self) -> String {
            "JDownloader".into()
        }

        fn icon_name(&self) -> String {
            "folder-download".into()
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            self.send(TrayAction::Show);
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            [
                ("Show JDownloader", TrayAction::Show),
                ("Hide to tray", TrayAction::Hide),
                ("Start queue", TrayAction::Start),
                ("Quit", TrayAction::Quit),
            ]
            .into_iter()
            .map(|(label, action)| {
                StandardItem {
                    label: label.into(),
                    activate: Box::new(move |icon: &mut Self| icon.send(action)),
                    ..StandardItem::default()
                }
                .into()
            })
            .collect()
        }
    }

    struct Guard(ksni::Handle<Icon>);

    impl Drop for Guard {
        fn drop(&mut self) {
            drop(self.0.shutdown());
        }
    }

    fn stream() -> impl Stream<Item = Message> {
        iced::stream::channel(8, async |mut sender: Sender<Message>| {
            match Icon(sender.clone()).spawn().await {
                Ok(handle) => {
                    let _guard = Guard(handle);
                    std::future::pending::<()>().await;
                }
                Err(_) => {
                    let _ = sender.try_send(Message::Desktop(Msg::TrayFailed));
                }
            }
        })
    }

    pub fn subscription() -> Subscription<Message> {
        Subscription::run(stream)
    }
}

#[cfg(not(target_os = "linux"))]
mod tray {
    use crate::Message;
    use iced::Subscription;

    pub fn subscription() -> Subscription<Message> {
        Subscription::none()
    }
}

impl App {
    pub fn desktop_update(&mut self, msg: Msg) -> Task<Message> {
        let desktop = &mut self.desktop;
        match msg {
            Msg::Notify(notify) => desktop.set(Prefs {
                notify,
                ..desktop.prefs
            }),
            Msg::Tray(tray) => desktop.set(Prefs {
                tray: tray && Desktop::tray_supported(),
                ..desktop.prefs
            }),
            Msg::CloseToTray(close_to_tray) => desktop.set(Prefs {
                close_to_tray,
                ..desktop.prefs
            }),
            Msg::Reveal(id) => {
                desktop.status = None;
                let cli = self.cli.clone();
                return Task::perform(reveal(cli, id), |result| {
                    Message::Desktop(Msg::Opened(result))
                });
            }
            Msg::Opened(result) | Msg::Delivered(result) => desktop.status = result.err(),
            Msg::TrayFailed => {
                desktop.status = Some(Error::Tray);
                desktop.prefs.tray = false;
                if self.shell.hidden {
                    return self.show();
                }
            }
            Msg::TrayEvent(TrayAction::Show) => return self.show(),
            Msg::TrayEvent(TrayAction::Hide) => return self.hide(),
            Msg::TrayEvent(TrayAction::Start) => {
                return Task::done(Message::Run(crate::model::Command::Start));
            }
            Msg::TrayEvent(TrayAction::Quit) => return self.quit(),
        }
        Task::none()
    }

    pub fn integration(&self) -> Element<'_, Message> {
        let prefs = self.desktop.prefs;
        let tray = checkbox(prefs.tray).label(if Desktop::tray_supported() {
            "Show a system tray icon (StatusNotifierItem)"
        } else {
            "System tray icon (Linux only)"
        });
        let mut panel = column![
            text("Desktop integration").size(18),
            row![
                checkbox(prefs.notify)
                    .label("Notify when downloads complete or fail")
                    .on_toggle(|value| Message::Desktop(Msg::Notify(value))),
                if Desktop::tray_supported() {
                    tray.on_toggle(|value| Message::Desktop(Msg::Tray(value)))
                } else {
                    tray
                },
            ]
            .spacing(24),
        ]
        .spacing(8);
        if Desktop::tray_supported() {
            let close =
                checkbox(prefs.close_to_tray).label("Closing the window hides it to the tray");
            panel = panel.push(if prefs.tray {
                close.on_toggle(|value| Message::Desktop(Msg::CloseToTray(value)))
            } else {
                close
            });
        }
        panel = panel.push(
            text(
                "Ctrl+1–6 tabs · Ctrl+R/F5 refresh · Ctrl+S start queue · Ctrl+Shift+L paste · \
                 Ctrl+G collect · Ctrl+H hide · Ctrl+Q quit · drop text, HTML or .url files",
            )
            .size(12),
        );
        if let Some(error) = self.desktop.status {
            panel = panel.push(text(error.to_string()).size(13));
        }
        panel.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jobs(lines: &[&str]) -> BTreeMap<u64, Job> {
        lines
            .iter()
            .map(|line| {
                let job = Job::parse(line, false).unwrap();
                (job.id, job)
            })
            .collect()
    }

    #[test]
    fn reports_only_fresh_terminal_transitions() {
        let before = states(&jobs(&[
            "1 Running /d/a.bin",
            "2 Queued /d/b.bin",
            "3 Completed /d/c.bin",
            "4 Running /d/e.bin",
        ]));
        let after = jobs(&[
            "1 Completed /d/a.bin",
            "2 Failed /d/b<i>.bin",
            "3 Completed /d/c.bin",
            "4 Running /d/e.bin",
            "5 Completed /d/new.bin",
        ]);
        let found = changes(&before, &after);
        assert_eq!(
            found,
            [
                Change {
                    name: "a.bin".into(),
                    failed: false
                },
                Change {
                    name: "bi.bin".into(),
                    failed: true
                }
            ]
        );
        assert_eq!(
            summary(&found),
            Some(("1 complete, 1 failed".into(), "a.bin\nbi.bin".into()))
        );
        assert_eq!(
            summary(&found[1..]),
            Some(("Download failed".into(), "bi.bin".into()))
        );
        assert_eq!(summary(&[]), None);
        let many = vec![found[0].clone(); 4];
        assert_eq!(
            summary(&many).unwrap(),
            (
                "4 downloads complete".into(),
                "Open JDownloader for details.".into()
            )
        );
        assert_eq!(changes(&BTreeMap::new(), &after), []);
    }

    #[test]
    fn notifications_are_opt_in() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("private state");
        let mut desktop = Desktop::load(&state);
        assert_eq!(desktop.prefs, Prefs::read(&state).unwrap());
        assert!(!desktop.prefs.notify && !desktop.prefs.tray);
        assert_eq!(desktop.subscription().units(), 0);
        let before = states(&jobs(&["1 Running /d/a.bin"]));
        let after = jobs(&["1 Completed /d/a.bin"]);
        assert_eq!(desktop.announce(&before, &after).units(), 0);
        desktop.set(Prefs {
            notify: true,
            ..desktop.prefs
        });
        assert!(desktop.announce(&before, &after).units() > 0);
        let idle = desktop.announce(&before, &jobs(&["1 Running /d/a.bin"]));
        assert_eq!(idle.units(), 0);
        let reloaded = Desktop::load(&state);
        assert!(reloaded.prefs.notify && reloaded.status.is_none());
        fs::write(
            state.join(FILE),
            b"{\"version\":9,\"notify\":true,\"tray\":true}",
        )
        .unwrap();
        let broken = Desktop::load(&state);
        assert_eq!(broken.status, Some(Error::Load));
        assert!(!broken.prefs.notify && !broken.prefs.tray);
    }

    #[test]
    fn toggles_persist_without_touching_queue_settings() {
        let dir = tempfile::tempdir().unwrap();
        let cli = Cli::isolated(dir.path());
        let (mut app, _) = App::boot(cli.clone());
        let _ = app.desktop_update(Msg::Tray(true));
        let _ = app.desktop_update(Msg::Notify(true));
        assert_eq!(app.desktop.prefs.tray, Desktop::tray_supported());
        assert_eq!(
            app.desktop.subscription().units(),
            usize::from(Desktop::tray_supported())
        );
        let _ = app.desktop_update(Msg::TrayFailed);
        assert_eq!(app.desktop.status, Some(Error::Tray));
        assert_eq!(app.desktop.subscription().units(), 0);
        assert!(!cli.state.join("desktop-settings.json").exists());
        let (restored, _) = App::boot(cli);
        assert!(restored.desktop.prefs.notify);
    }

    #[test]
    fn resolves_exact_output_without_opening() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("a b#cd");
        fs::create_dir(&folder).unwrap();
        let file = folder.join("x y.bin");
        let list = format!(
            "1 Queued relative.bin\n12 Completed {}\n2 Queued {}\n",
            file.display(),
            folder.join("missing.bin").display()
        );
        assert_eq!(output(&list, 1), Err(Error::Path));
        assert_eq!(output(&list, 3), Err(Error::Path));
        assert_eq!(output(&list, 12).unwrap(), file);
        assert_eq!(
            target(&output(&list, 2).unwrap()).unwrap(),
            Target::Folder(folder.clone())
        );
        assert_eq!(target(&file), Ok(Target::Folder(folder)));
        fs::write(&file, b"x").unwrap();
        assert_eq!(target(&file), Ok(Target::Reveal(file.clone())));
        assert_eq!(target(&dir.path().join("gone").join("x")), Err(Error::Path));
    }
}
