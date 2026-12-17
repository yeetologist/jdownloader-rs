use crate::{App, Cli, Message, cli};
use iced::{
    Alignment::Center,
    Element, Fill,
    widget::{button, checkbox, column, container, row, scrollable, text, text_input},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    path::{Component, Path, PathBuf},
};

const FILE: &str = "desktop-settings.json";
const VERSION: u8 = 1;
const MAX_BYTES: u64 = 32 * 1024;

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("Cannot access desktop-settings.json. Check the state directory and permissions.")]
    Storage,
    #[error(
        "Invalid or unsupported desktop-settings.json. Move it aside or repair it before saving."
    )]
    Format,
    #[error("Jobs and per-host limits must be 1–256. Connections must be 1–16.")]
    Limits,
    #[error("Jobs × connections cannot exceed 256.")]
    Total,
    #[error("Use an existing absolute folder outside state, without symlinks or parent steps.")]
    Directory,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Defaults {
    version: u8,
    light: bool,
    #[serde(default)]
    extract: bool,
    jobs: u16,
    per_host: u16,
    connections: u16,
    directory: String,
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            version: VERSION,
            light: false,
            extract: false,
            jobs: 3,
            per_host: 1,
            connections: 1,
            directory: String::new(),
        }
    }
}

impl Defaults {
    fn limits(&self) -> [String; 3] {
        [self.jobs, self.per_host, self.connections].map(|n| n.to_string())
    }

    pub fn start_args(&self) -> Vec<String> {
        let [jobs, host, connections] = self.limits();
        let mut args = vec![
            "start".into(),
            "--jobs".into(),
            jobs,
            "--per-host".into(),
            host,
            "--connections".into(),
            connections,
        ];
        if self.extract {
            args.push("--extract".into());
        }
        args
    }

    fn validate(&self) -> Result<(), Error> {
        if self.version != VERSION {
            return Err(Error::Format);
        }
        if !(1..=256).contains(&self.jobs)
            || !(1..=256).contains(&self.per_host)
            || !(1..=16).contains(&self.connections)
        {
            return Err(Error::Limits);
        }
        if self.jobs * self.connections > 256 {
            return Err(Error::Total);
        }
        Ok(())
    }

    pub fn destination(&self, state: &Path) -> Result<Option<PathBuf>, cli::Error> {
        if self.directory.is_empty() {
            return Ok(None);
        }
        let path = Path::new(&self.directory);
        #[cfg(windows)]
        if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
        {
            return Err(cli::Error::Directory);
        }
        if self.directory.len() > 8192
            || !path.is_absolute()
            || self.directory.chars().any(char::is_control)
            || path.components().any(|c| c == Component::ParentDir)
        {
            return Err(cli::Error::Directory);
        }
        let mut checked = PathBuf::new();
        for component in path.components() {
            #[cfg(windows)]
            if let Component::Normal(name) = component
                && name.as_encoded_bytes().contains(&b':')
            {
                return Err(cli::Error::Directory);
            }
            checked.push(component);
            if matches!(component, Component::Normal(_))
                && !checked.symlink_metadata().is_ok_and(|m| m.is_dir())
            {
                return Err(cli::Error::Directory);
            }
        }
        let directory = checked.canonicalize().map_err(|_| cli::Error::Directory)?;
        if directory.starts_with(state.canonicalize().map_err(|_| cli::Error::Directory)?) {
            return Err(cli::Error::Directory);
        }
        Ok(Some(directory))
    }

    fn read(state: &Path) -> Result<Self, Error> {
        match state.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Ok(m) if m.is_dir() => (),
            _ => return Err(Error::Storage),
        }
        let path = state.join(FILE);
        match path.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Ok(m) if m.is_file() && m.len() <= MAX_BYTES => (),
            _ => return Err(Error::Storage),
        }
        let file = fs::File::open(path).map_err(|_| Error::Storage)?;
        let settings: Self =
            serde_json::from_reader(file.take(MAX_BYTES)).map_err(|_| Error::Format)?;
        settings.validate().map_err(|_| Error::Format)?;
        Ok(settings)
    }

    fn save(&self, state: &Path) -> Result<(), Error> {
        self.validate()?;
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .recursive(true)
            .create(state)
            .map_err(|_| Error::Storage)?;
        Self::read(state)?;
        self.destination(state).map_err(|_| Error::Directory)?;
        let mut file = tempfile::NamedTempFile::new_in(state).map_err(|_| Error::Storage)?;
        serde_json::to_writer_pretty(&mut file, self).map_err(|_| Error::Storage)?;
        file.as_file().sync_all().map_err(|_| Error::Storage)?;
        file.persist(state.join(FILE)).map_err(|_| Error::Storage)?;
        Ok(())
    }
}

#[derive(Clone)]
pub enum Msg {
    Light(bool),
    Extract(bool),
    Jobs(String),
    Host(String),
    Connections(String),
    Directory(String),
    Save,
    Revert,
}

pub struct Settings {
    pub light: bool,
    extract: bool,
    jobs: String,
    per_host: String,
    connections: String,
    directory: String,
    notice: Option<Result<(), Error>>,
}

impl Settings {
    pub fn load(cli: &mut Cli) -> Self {
        let notice = match Defaults::read(&cli.state) {
            Ok(values) => {
                cli.defaults = values;
                None
            }
            Err(error) => Some(Err(error)),
        };
        let mut settings = Self::from(&cli.defaults);
        settings.notice = notice;
        settings
    }

    fn from(defaults: &Defaults) -> Self {
        let [jobs, per_host, connections] = defaults.limits();
        Self {
            light: defaults.light,
            extract: defaults.extract,
            jobs,
            per_host,
            connections,
            directory: defaults.directory.clone(),
            notice: None,
        }
    }

    fn apply(&self, cli: &mut Cli) -> Result<(), Error> {
        let values = Defaults {
            version: VERSION,
            light: self.light,
            extract: self.extract,
            jobs: self.jobs.parse().map_err(|_| Error::Limits)?,
            per_host: self.per_host.parse().map_err(|_| Error::Limits)?,
            connections: self.connections.parse().map_err(|_| Error::Limits)?,
            directory: self.directory.clone(),
        };
        values.save(&cli.state)?;
        cli.defaults = values;
        Ok(())
    }
}

impl App {
    pub fn update_settings(&mut self, msg: Msg) {
        let s = &mut self.settings;
        s.notice = None;
        match msg {
            Msg::Light(light) => s.light = light,
            Msg::Extract(value) => s.extract = value,
            Msg::Jobs(value) => s.jobs = value,
            Msg::Host(value) => s.per_host = value,
            Msg::Connections(value) => s.connections = value,
            Msg::Directory(value) => s.directory = value,
            Msg::Save => s.notice = Some(s.apply(&mut self.cli)),
            Msg::Revert => *s = Settings::from(&self.cli.defaults),
        }
    }

    pub fn settings(&self) -> Element<'_, Message> {
        let s = &self.settings;
        let limit = |label: &'static str, value: &str, edit: fn(String) -> Msg| {
            column![text(label), text_input("", value).on_input(edit)]
                .spacing(6)
                .width(Fill)
        };
        let limits = row![
            limit("Parallel jobs (1–256)", &s.jobs, Msg::Jobs),
            limit("Per host (1–256)", &s.per_host, Msg::Host),
            limit(
                "Connections per job (1–16)",
                &s.connections,
                Msg::Connections
            ),
        ]
        .spacing(16);
        let queue = column![
            text("Next queue start").size(18),
            limits,
            text("Jobs × connections must not exceed 256.").size(14),
            checkbox(s.extract)
                .label("Automatically extract archives after download")
                .on_toggle(Msg::Extract),
        ]
        .spacing(10);
        let destination = column![
            text("Default download directory").size(18),
            text_input("Working directory", &s.directory).on_input(Msg::Directory),
            text("Enter an existing absolute path or leave blank. Only newly queued, unpackaged links use this folder.").size(14),
        ]
        .spacing(8);
        let mut form = column![
            row![
                text("Settings").size(22).width(Fill),
                checkbox(s.light).label("Light theme").on_toggle(Msg::Light)
            ]
            .align_y(Center),
            container(queue).padding(16).style(container::rounded_box),
            container(destination)
                .padding(16)
                .style(container::rounded_box),
            row![
                button("Save settings").on_press(Msg::Save),
                button("Revert")
                    .style(button::secondary)
                    .on_press(Msg::Revert)
            ]
            .spacing(10),
        ]
        .spacing(14)
        .padding([0, 14]);
        if let Some(result) = &s.notice {
            form = form.push(match result {
                Ok(()) => text("Settings saved."),
                Err(error) => text(error.to_string()).style(text::danger),
            });
        }
        Element::from(scrollable(form)).map(Message::Settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_apply_only_after_valid_save_and_restore_on_revert() {
        let dir = tempfile::tempdir().unwrap();
        let cli = Cli::isolated(dir.path());
        let (mut app, _) = crate::App::boot(cli.clone());
        app.update_settings(Msg::Light(true));
        app.update_settings(Msg::Extract(true));
        app.update_settings(Msg::Jobs("8".into()));
        app.update_settings(Msg::Host("2".into()));
        app.update_settings(Msg::Connections("bad".into()));
        app.update_settings(Msg::Save);
        assert_eq!(app.cli.defaults, Defaults::default());
        app.update_settings(Msg::Connections("4".into()));
        app.update_settings(Msg::Save);
        app.update_settings(Msg::Light(false));
        app.update_settings(Msg::Revert);
        assert!(app.settings.light);
        let (restored, _) = crate::App::boot(cli);
        assert!(restored.settings.light);
        assert_eq!(
            restored.cli.defaults.start_args(),
            [
                "start",
                "--jobs",
                "8",
                "--per-host",
                "2",
                "--connections",
                "4",
                "--extract"
            ]
        );
    }

    #[test]
    fn saves_versioned_defaults_and_replaces_only_the_settings_file() {
        let temp = tempfile::tempdir().unwrap();
        let state = temp.path().join("private state");
        let initial = Defaults::read(&state).unwrap();
        assert!(!initial.light && !initial.extract);
        assert_eq!(
            initial.start_args(),
            [
                "start",
                "--jobs",
                "3",
                "--per-host",
                "1",
                "--connections",
                "1"
            ]
        );
        assert_eq!(initial.destination(&state), Ok(None));
        initial.save(&state).unwrap();
        let previous = fs::File::open(state.join(FILE)).unwrap();
        let edited = Defaults {
            light: true,
            extract: true,
            jobs: 16,
            per_host: 4,
            connections: 16,
            ..Defaults::default()
        };
        edited.save(&state).unwrap();
        assert_eq!(
            serde_json::from_reader::<_, Defaults>(previous).unwrap(),
            initial
        );
        let loaded = Defaults::read(&state).unwrap();
        assert_eq!(loaded, edited);
        assert_eq!(
            loaded.start_args(),
            [
                "start",
                "--jobs",
                "16",
                "--per-host",
                "4",
                "--connections",
                "16",
                "--extract"
            ]
        );
        assert_eq!(fs::read_dir(state).unwrap().count(), 1);
    }

    #[test]
    fn invalid_limits_never_replace_saved_values() {
        let temp = tempfile::tempdir().unwrap();
        let saved = Defaults::default();
        saved.save(temp.path()).unwrap();
        for (jobs, per_host, connections) in [
            (0, 1, 1),
            (1, 0, 1),
            (1, 1, 0),
            (257, 1, 1),
            (1, 257, 1),
            (1, 1, 17),
            (17, 1, 16),
        ] {
            let bad = Defaults {
                jobs,
                per_host,
                connections,
                ..Defaults::default()
            };
            assert!(bad.save(temp.path()).is_err());
        }
        assert_eq!(Defaults::read(temp.path()).unwrap(), saved);
    }

    #[test]
    fn preserves_unrecognized_or_damaged_settings() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join(FILE);
        let future = Defaults {
            version: VERSION + 1,
            ..Defaults::default()
        };
        for data in [
            serde_json::to_vec(&future).unwrap(),
            b"{".to_vec(),
            vec![b' '; 32769],
        ] {
            fs::write(&file, &data).unwrap();
            assert!(Defaults::read(temp.path()).is_err());
            assert!(Defaults::default().save(temp.path()).is_err());
            assert_eq!(fs::read(&file).unwrap(), data);
        }
    }

    #[test]
    fn rejects_relative_missing_traversal_and_private_destinations() {
        let temp = tempfile::tempdir().unwrap();
        let state = temp.path().join("state");
        let child = state.join("data");
        fs::create_dir_all(&child).unwrap();
        for path in [
            PathBuf::from("relative"),
            temp.path().join("missing"),
            state.join(".."),
            state.clone(),
            child,
        ] {
            let values = Defaults {
                directory: path.display().to_string(),
                ..Defaults::default()
            };
            assert_eq!(values.destination(&state), Err(cli::Error::Directory));
            assert!(matches!(values.save(&state), Err(Error::Directory)));
        }
    }

    #[cfg(unix)]
    #[test]
    fn rechecks_destination_and_refuses_symlinked_settings() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let state = root.join("state");
        let folder = root.join("downloads");
        fs::create_dir_all(folder.join("sub")).unwrap();
        let saved = Defaults {
            directory: folder.join("sub").display().to_string(),
            ..Defaults::default()
        };
        saved.save(&state).unwrap();
        let target = root.join("target");
        fs::rename(&folder, &target).unwrap();
        symlink(&target, &folder).unwrap();
        assert_eq!(
            Defaults::read(&state).unwrap().destination(&state),
            Err(cli::Error::Directory)
        );
        let file = state.join(FILE);
        let other = root.join("other");
        fs::rename(&file, &other).unwrap();
        symlink(&other, &file).unwrap();
        assert!(matches!(Defaults::read(&state), Err(Error::Storage)));
        assert!(Defaults::default().save(&state).is_err());
        assert!(file.is_symlink());
    }
}
