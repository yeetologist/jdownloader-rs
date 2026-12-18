use crate::{App, Error, Message, model::Work};
use iced::{
    Alignment::Center,
    Element, Fill, Task,
    widget::{button, column, container, row, scrollable, text, text_input},
};
use std::{fs, io, path::Path};

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum Mode {
    #[default]
    Create,
    Edit,
    Remove,
    Unbind,
}

impl Mode {
    fn title(self) -> &'static str {
        match self {
            Self::Create => "Create",
            Self::Edit => "Edit",
            Self::Remove => "Remove",
            Self::Unbind => "Unbind",
        }
    }

    fn success(self) -> &'static str {
        match self {
            Self::Create => "Package created.",
            Self::Edit => "Package updated.",
            Self::Remove => "Package removed.",
            Self::Unbind => "Download unbound.",
        }
    }

    fn failure(self) -> &'static str {
        match self {
            Self::Create => "Creation failed. Check for a duplicate name or an unwritable folder.",
            Self::Edit => "Update failed. Check both names and the destination folder.",
            Self::Remove => "Removal failed. Check the exact name and unbind its downloads first.",
            Self::Unbind => "Unbind failed. Check that the download belongs to a package.",
        }
    }
}

#[derive(Default)]
pub struct State {
    mode: Mode,
    target: String,
    rename: String,
    folder: String,
    priority: String,
    confirming: bool,
    browser: Option<Browser>,
}

#[derive(Clone)]
pub enum Msg {
    Mode(Mode),
    Target(String),
    Rename(String),
    Folder(String),
    Priority(String),
    Browse(String),
    Listed(String, Result<Directory, io::ErrorKind>),
    Location(String),
    Choose,
    Cancel,
    Submit,
    Confirm,
    Finished(Result<(), Error>),
}

fn valid_name(value: &str) -> bool {
    !matches!(value, "" | "." | "..")
        && value.trim() == value
        && !value.contains(['/', '\\'])
        && !value.chars().any(char::is_control)
}

impl State {
    pub fn cancel_confirmation(&mut self) {
        self.confirming = false;
    }

    fn arguments(&self) -> Result<Vec<&str>, &'static str> {
        if self.mode == Mode::Unbind {
            if !self.target.bytes().all(|b| b.is_ascii_digit())
                || !self.target.parse::<i64>().is_ok_and(|id| id > 0)
            {
                return Err("Enter a positive download ID without the #.");
            }
            return Ok(vec!["unbind", &self.target]);
        }
        if !valid_name(&self.target) || (!self.rename.is_empty() && !valid_name(&self.rename)) {
            return Err("Use a name without slashes, control characters or outer spaces.");
        }
        let mut args = match self.mode {
            Mode::Create => vec!["add-package", self.target.as_str()],
            Mode::Edit => vec!["edit-package", self.target.as_str()],
            Mode::Remove => return Ok(vec!["remove-package", &self.target]),
            Mode::Unbind => return Err("Enter a download ID."),
        };
        if self.mode == Mode::Edit && !self.rename.is_empty() && self.rename != self.target {
            args.extend(["--name", &self.rename]);
        }
        if !self.folder.is_empty() {
            if self.folder.starts_with('-') || self.folder.chars().any(char::is_control) {
                return Err("Use a folder without a leading dash or control characters.");
            }
            args.extend(["--folder", &self.folder]);
        }
        if !self.priority.is_empty() {
            if self.priority.parse::<i32>().is_err() {
                return Err("Priority must be an integer from −2147483648 to 2147483647.");
            }
            args.extend(["--priority", &self.priority]);
        }
        if self.mode == Mode::Edit && args.len() == 2 {
            return Err("Change the name, folder or priority to save.");
        }
        Ok(args)
    }

    fn submit(&mut self, confirmed: bool) -> Option<Vec<String>> {
        let args = self.arguments().ok()?;
        if matches!(self.mode, Mode::Remove | Mode::Unbind) && !(confirmed && self.confirming) {
            self.confirming = true;
            return None;
        }
        let args = args.into_iter().map(str::to_owned).collect();
        self.confirming = false;
        Some(args)
    }
}

impl App {
    pub fn update_folders(&mut self, msg: Msg) -> Task<Message> {
        let state = &mut self.folders;
        match msg {
            Msg::Finished(result) => {
                self.model.work = Work::Idle;
                match result {
                    Ok(()) => {
                        self.model.notice = state.mode.success();
                        *state = State {
                            mode: state.mode,
                            ..State::default()
                        };
                    }
                    Err(Error::Control) => self.model.notice = state.mode.failure(),
                    Err(error) => self.model.error = Some(error),
                }
                return self.refresh();
            }
            Msg::Listed(path, result) => {
                if let Some(browser) = &mut state.browser {
                    browser.loaded(&path, result);
                }
            }
            _ if !self.model.idle() => (),
            Msg::Mode(mode) if mode == state.mode => (),
            Msg::Mode(mode) => {
                *state = State {
                    mode,
                    ..State::default()
                }
            }
            Msg::Browse(path) => {
                let browser = state.browser.get_or_insert_with(Browser::default);
                if !browser.loading {
                    *browser = Browser {
                        location: path.clone(),
                        loading: true,
                        ..Browser::default()
                    };
                    return Task::perform(
                        async move {
                            let source = path.clone();
                            let result = tokio::task::spawn_blocking(move || list(&source))
                                .await
                                .unwrap_or(Err(io::ErrorKind::Other));
                            Msg::Listed(path, result)
                        },
                        Message::Folders,
                    );
                }
            }
            Msg::Location(value) => {
                if let Some(browser) = &mut state.browser {
                    browser.location = value;
                }
            }
            Msg::Choose => {
                if let Some(path) = state.browser.as_ref().and_then(Browser::selection) {
                    state.folder = path.to_owned();
                    state.browser = None;
                }
            }
            Msg::Cancel => {
                state.cancel_confirmation();
                state.browser = None;
            }
            Msg::Submit | Msg::Confirm => {
                if let Some(args) = state.submit(matches!(msg, Msg::Confirm)) {
                    self.model.work = Work::Sending;
                    self.model.error = None;
                    self.model.notice = "";
                    let cli = self.cli.clone();
                    return Task::perform(
                        async move {
                            let args: Vec<_> = args.iter().map(String::as_str).collect();
                            cli.call(&args, None, Error::Control).await.map(drop)
                        },
                        |result| Message::Folders(Msg::Finished(result)),
                    );
                }
            }
            Msg::Target(value) => {
                state.cancel_confirmation();
                state.target = value;
            }
            Msg::Rename(value) => state.rename = value,
            Msg::Folder(value) => state.folder = value,
            Msg::Priority(value) => state.priority = value,
        }
        Task::none()
    }

    pub fn packages(&self) -> Element<'_, Message> {
        let items = &self.model.data.packages;
        let mut list =
            column![row![text("Priority").width(106), text("Package and folder")].padding([0, 20])]
                .spacing(10);
        if items.is_empty() {
            list = list.push(
                container(
                    column![
                        text("No packages yet").size(20),
                        text("Create one to group downloads by destination and priority.").size(14)
                    ]
                    .spacing(6),
                )
                .padding(14)
                .width(Fill)
                .style(container::rounded_box),
            );
        } else {
            list = list.push(scrollable(
                column(items.iter().map(|(priority, label)| {
                    container(row![text(priority).width(106), text(label).width(Fill)])
                        .style(container::rounded_box)
                        .padding(10)
                        .into()
                }))
                .spacing(6)
                .padding([0, 10]),
            ));
        }
        let idle = self.model.idle();
        let editor = match &self.folders.browser {
            Some(browser) => browser.view(idle),
            None => self.folders.form(idle),
        };
        row![
            list.width(Fill),
            container(editor.map(Message::Folders))
                .style(container::bordered_box)
                .width(440)
                .height(Fill)
                .padding(14)
        ]
        .spacing(16)
        .into()
    }
}

impl State {
    fn form(&self, idle: bool) -> Element<'_, Msg> {
        let modes = row([Mode::Create, Mode::Edit, Mode::Remove, Mode::Unbind]
            .into_iter()
            .map(|mode| {
                button(text(mode.title()).size(15).center().width(Fill))
                    .style(if self.mode == mode {
                        button::primary
                    } else {
                        button::secondary
                    })
                    .on_press_maybe(idle.then_some(Msg::Mode(mode)))
                    .into()
            }))
        .spacing(5);
        let mut fields = column![modes].spacing(10);
        if self.confirming {
            let question = if self.mode == Mode::Remove {
                format!(
                    "Remove the empty package “{}”? Its folder and files will stay on disk.",
                    self.target
                )
            } else {
                format!(
                    "Detach download #{} from its package? It will lose the package priority.",
                    self.target
                )
            };
            fields = fields.push(text(question)).push(
                row![
                    button("Cancel")
                        .style(button::secondary)
                        .on_press_maybe(idle.then_some(Msg::Cancel)),
                    button(text(format!(
                        "Confirm {}",
                        self.mode.title().to_lowercase()
                    )))
                    .style(button::danger)
                    .on_press_maybe(idle.then_some(Msg::Confirm))
                ]
                .spacing(8),
            );
        } else {
            fields = fields.push(self.inputs(idle));
        }
        scrollable(fields.padding([0, 6])).into()
    }

    fn inputs(&self, idle: bool) -> Element<'_, Msg> {
        let (label, hint, action) = match self.mode {
            Mode::Create => (
                "Package name",
                "Higher priorities run first. Missing folders are created.",
                "Create package",
            ),
            Mode::Edit => (
                "Exact current name",
                "Enter the name without the folder. Blank fields keep their values. Only new downloads use a changed folder.",
                "Save changes",
            ),
            Mode::Remove => (
                "Exact package name",
                "Only empty packages can be removed. Enter the name without the folder.",
                "Remove package",
            ),
            Mode::Unbind => (
                "Download ID",
                "Use the number from Downloads, not LinkGrabber. The file and download will be kept.",
                "Unbind download",
            ),
        };
        let placeholder = if self.mode == Mode::Unbind {
            "e.g. 42"
        } else {
            "e.g. Travel photos"
        };
        let mut fields = column![
            text(hint).size(14),
            text(label).size(14),
            text_input(placeholder, &self.target)
                .on_input_maybe(idle.then_some(Msg::Target))
                .padding(7)
        ]
        .spacing(7);
        if self.mode == Mode::Edit {
            fields = fields.push(
                text_input("Rename to (optional)", &self.rename)
                    .on_input_maybe(idle.then_some(Msg::Rename))
                    .padding(7),
            );
        }
        let destructive = matches!(self.mode, Mode::Remove | Mode::Unbind);
        if !destructive {
            let edit = self.mode == Mode::Edit;
            fields = fields
                .push(text("Destination folder").size(14))
                .push(
                    row![
                        text_input(
                            if edit {
                                "Keep folder"
                            } else {
                                "Working directory"
                            },
                            &self.folder
                        )
                        .on_input_maybe(idle.then_some(Msg::Folder))
                        .padding(7),
                        button("Browse")
                            .style(button::secondary)
                            .on_press_maybe(idle.then(|| Msg::Browse(self.folder.clone())))
                    ]
                    .spacing(8)
                    .align_y(Center),
                )
                .push(
                    row![
                        text("Priority").size(14),
                        text_input(if edit { "Keep priority" } else { "0" }, &self.priority)
                            .on_input_maybe(idle.then_some(Msg::Priority))
                            .padding(7)
                    ]
                    .spacing(12)
                    .align_y(Center),
                );
        }
        let validation = self.arguments();
        if !self.target.is_empty()
            && let Err(reason) = validation
        {
            fields = fields.push(text(reason).size(14));
        }
        fields
            .push(
                button(action)
                    .style(if destructive {
                        button::danger
                    } else {
                        button::primary
                    })
                    .on_press_maybe((idle && validation.is_ok()).then_some(Msg::Submit)),
            )
            .into()
    }
}

#[derive(Default)]
struct Browser {
    location: String,
    directory: Option<Directory>,
    loading: bool,
}

#[derive(Clone)]
pub struct Directory {
    path: String,
    children: Vec<String>,
}

fn list(path: &str) -> Result<Directory, io::ErrorKind> {
    let path = Path::new(if path.is_empty() { "." } else { path })
        .canonicalize()
        .map_err(|error| error.kind())?;
    let path = path
        .into_os_string()
        .into_string()
        .map_err(|_| io::ErrorKind::InvalidData)?;
    if path.chars().any(char::is_control) {
        return Err(io::ErrorKind::InvalidData);
    }
    let mut children: Vec<_> = fs::read_dir(&path)
        .map_err(|error| error.kind())?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| !name.chars().any(char::is_control))
        .collect();
    children.sort_unstable();
    Ok(Directory { path, children })
}

impl Browser {
    fn selection(&self) -> Option<&str> {
        let directory = self.directory.as_ref()?;
        (!self.loading && self.location == directory.path).then_some(directory.path.as_str())
    }

    fn loaded(&mut self, path: &str, result: Result<Directory, io::ErrorKind>) {
        if !self.loading || self.location != path {
            return;
        }
        self.loading = false;
        self.directory = result.ok();
        if let Some(dir) = &self.directory {
            self.location.clone_from(&dir.path);
        }
    }

    fn view(&self, idle: bool) -> Element<'_, Msg> {
        let ready = idle && !self.loading;
        let go = ready.then(|| Msg::Browse(self.location.clone()));
        let mut content = column![
            row![
                text("Choose a folder").size(20).width(Fill),
                button("Cancel")
                    .style(button::secondary)
                    .on_press_maybe(idle.then_some(Msg::Cancel))
            ]
            .align_y(Center),
            row![
                text_input("Working directory", &self.location)
                    .on_input_maybe(ready.then_some(Msg::Location))
                    .on_submit_maybe(go.clone())
                    .padding(7),
                button("Go").on_press_maybe(go)
            ]
            .spacing(8)
            .align_y(Center),
        ]
        .spacing(10);
        if self.loading {
            return content.push(text("Reading folders…")).into();
        }
        let Some(dir) = &self.directory else {
            return content
                .push(text(
                    "Cannot open this directory. Check the path and permissions.",
                ))
                .push(
                    button("Open working directory")
                        .on_press_maybe(ready.then_some(Msg::Browse(String::new()))),
                )
                .into();
        };
        let parent = Path::new(&dir.path).parent().and_then(Path::to_str);
        content = content.push(
            row![
                button("Up").style(button::secondary).on_press_maybe(
                    parent
                        .filter(|_| ready)
                        .map(|path| Msg::Browse(path.into()))
                ),
                button("Use this folder")
                    .on_press_maybe((idle && self.selection().is_some()).then_some(Msg::Choose))
            ]
            .spacing(8),
        );
        if self.location != dir.path {
            return content
                .push(text("Press Go to open the edited path.").size(14))
                .into();
        }
        if let Some(name) = Path::new(&dir.path)
            .file_name()
            .and_then(|name| name.to_str())
        {
            content = content.push(text(name).size(15));
        }
        if dir.children.is_empty() {
            return content.push(text("No subfolders").size(14)).into();
        }
        content
            .push(scrollable(
                column(dir.children.iter().map(|name| {
                    let path = Path::new(&dir.path).join(name);
                    button(text(name).width(Fill))
                        .style(button::subtle)
                        .on_press_maybe(
                            ready.then(|| Msg::Browse(path.to_string_lossy().into_owned())),
                        )
                        .into()
                }))
                .spacing(3)
                .padding([0, 8]),
            ))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creation_and_edits_preserve_argument_boundaries() {
        let mut state = State {
            target: "North  coast 2026".into(),
            ..State::default()
        };
        assert_eq!(
            state.arguments().unwrap(),
            ["add-package", "North  coast 2026"]
        );
        state.mode = Mode::Edit;
        assert!(state.arguments().is_err());
        state.priority = "-12".into();
        assert_eq!(
            state.arguments().unwrap(),
            ["edit-package", "North  coast 2026", "--priority", "-12"]
        );
        state.rename = "Summer photos".into();
        state.folder = "New folder/Photos 2026".into();
        assert_eq!(
            state.arguments().unwrap(),
            [
                "edit-package",
                "North  coast 2026",
                "--name",
                "Summer photos",
                "--folder",
                "New folder/Photos 2026",
                "--priority",
                "-12"
            ]
        );
        state.mode = Mode::Create;
        assert_eq!(
            state.arguments().unwrap(),
            [
                "add-package",
                "North  coast 2026",
                "--folder",
                "New folder/Photos 2026",
                "--priority",
                "-12"
            ]
        );
    }

    #[test]
    fn invalid_fields_cannot_submit() {
        let mut state = State::default();
        for value in ["", ".", "..", " a", "a ", "a/b", "a\\b", "a\tb"] {
            state.target = value.into();
            assert!(state.submit(false).is_none());
        }
        state.target = "Valid".into();
        for value in ["1.2", "-2147483649", "2147483648", "high"] {
            state.priority = value.into();
            assert!(state.submit(false).is_none());
        }
        state.priority = i32::MIN.to_string();
        state.folder = "--name".into();
        assert!(state.submit(false).is_none());
        state.folder.clear();
        assert!(state.submit(false).is_some());
        state.mode = Mode::Edit;
        state.rename = "a/b".into();
        assert!(state.submit(false).is_none());
    }

    #[test]
    fn removal_and_unbinding_require_confirmation() {
        for (mode, target, command) in [
            (Mode::Remove, "Package with spaces", "remove-package"),
            (Mode::Unbind, "42", "unbind"),
        ] {
            let mut state = State {
                mode,
                target: target.into(),
                ..State::default()
            };
            assert!(state.submit(false).is_none());
            assert!(state.confirming);
            state.cancel_confirmation();
            assert!(!state.confirming);
            assert!(state.submit(false).is_none());
            assert_eq!(state.submit(true).unwrap(), [command, target]);
            assert!(!state.confirming);
        }
    }

    #[test]
    fn unbind_checks_the_cli_job_id_range() {
        let mut state = State {
            mode: Mode::Unbind,
            ..State::default()
        };
        for id in ["", "0", "-1", "+1", "#1", "1 2", "9223372036854775808"] {
            state.target = id.into();
            assert!(state.submit(false).is_none());
            assert!(!state.confirming);
        }
    }

    #[test]
    fn picker_lists_only_directories_and_rejects_stale_selection() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path();
        fs::create_dir(base.join("Zebra")).unwrap();
        fs::create_dir(base.join("Audio tracks")).unwrap();
        let file = base.join("sample.txt");
        fs::write(&file, "test").unwrap();
        assert!(list(file.to_str().unwrap()).is_err());
        let path = base.to_str().unwrap();
        let directory = list(path).unwrap();
        assert_eq!(directory.children, ["Audio tracks", "Zebra"]);
        let mut browser = Browser {
            location: path.into(),
            loading: true,
            directory: None,
        };
        browser.loaded("old request", Err(io::ErrorKind::NotFound));
        assert!(browser.loading);
        browser.loaded(path, Ok(directory));
        assert_eq!(browser.selection(), base.canonicalize().unwrap().to_str());
        browser.location.push_str("/missing");
        assert!(browser.selection().is_none());
    }
}
