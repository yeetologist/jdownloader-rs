use crate::{
    App, Message,
    layout::{self, Layout},
    model::{Command, Tab},
    table::Column,
};
use iced::{
    Alignment::Center,
    Element, Event, Point, Size, Subscription, Task, event,
    keyboard::{self, Key, Modifiers, key::Named},
    widget::{button, row, text},
    window,
};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const DROP_BYTES: u64 = 1 << 20;
const TABS: [Tab; 8] = [
    Tab::Downloads,
    Tab::Links,
    Tab::Packages,
    Tab::Activity,
    Tab::Logs,
    Tab::Settings,
    Tab::Automation,
    Tab::Mirrors,
];

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Hover(bool),
    Dropped(PathBuf),
    Resized(Size),
    Moved(Point),
    Shortcut(Shortcut),
    Width(Column, i16),
    ResetWidths,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Shortcut {
    Tab(Tab),
    Refresh,
    Start,
    Paste,
    Collect,
    Hide,
    Quit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("Drop a regular text, HTML or link file up to 1 MiB.")]
    Drop,
    #[error("The dropped file contains no text.")]
    Empty,
}

#[derive(Default)]
pub struct Shell {
    pub layout: Layout,
    pub hovering: bool,
    pub hidden: bool,
    pub quitting: bool,
    pub status: Option<Result<String, Error>>,
}

impl Shell {
    pub fn load(state: &Path) -> Self {
        Self {
            layout: Layout::load(state),
            ..Self::default()
        }
    }
}

pub fn shortcut(key: &Key, modifiers: Modifiers) -> Option<Shortcut> {
    if let Key::Named(Named::F5) = key.as_ref() {
        return Some(Shortcut::Refresh);
    }
    if !modifiers.command() || modifiers.alt() {
        return None;
    }
    let Key::Character(c) = key.as_ref() else {
        return None;
    };
    let found = match c {
        "r" => Shortcut::Refresh,
        "s" => Shortcut::Start,
        "l" if modifiers.shift() => Shortcut::Paste,
        "g" | "\r" => Shortcut::Collect,
        "h" | "m" => Shortcut::Hide,
        "q" => Shortcut::Quit,
        digit => {
            let index = digit.parse::<usize>().ok()?.checked_sub(1)?;
            Shortcut::Tab(*TABS.get(index)?)
        }
    };
    Some(found)
}

fn translate(event: Event, status: event::Status, _: window::Id) -> Option<Message> {
    let msg = match event {
        Event::Window(window::Event::FileHovered(_)) => Msg::Hover(true),
        Event::Window(window::Event::FilesHoveredLeft) => Msg::Hover(false),
        Event::Window(window::Event::FileDropped(path)) => Msg::Dropped(path),
        Event::Window(window::Event::Resized(size)) => Msg::Resized(size),
        Event::Window(
            window::Event::Moved(point)
            | window::Event::Opened {
                position: Some(point),
                ..
            },
        ) => Msg::Moved(point),
        Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modifiers,
            repeat: false,
            ..
        }) => {
            let found = shortcut(&key, modifiers)?;
            let text_safe = matches!(found, Shortcut::Tab(_) | Shortcut::Hide | Shortcut::Quit)
                || key == Key::Named(Named::F5);
            if status == event::Status::Captured && !text_safe {
                return None;
            }
            Msg::Shortcut(found)
        }
        _ => return None,
    };
    Some(Message::Shell(msg))
}

pub fn listen() -> Subscription<Message> {
    event::listen_with(translate)
}

pub fn ingest(path: &Path) -> Result<String, Error> {
    let meta = fs::symlink_metadata(path).map_err(|_| Error::Drop)?;
    if !meta.is_file() || meta.len() > DROP_BYTES {
        return Err(Error::Drop);
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(DROP_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| Error::Drop)?;
    if u64::try_from(bytes.len()).map_or(true, |n| n > DROP_BYTES) {
        return Err(Error::Drop);
    }
    let text = String::from_utf8(bytes).map_err(|_| Error::Drop)?;
    let text = shortcut_url(&text).unwrap_or(text);
    if text.trim().is_empty() {
        return Err(Error::Empty);
    }
    Ok(text)
}

fn shortcut_url(text: &str) -> Option<String> {
    let mut lines = text.lines().map(str::trim);
    lines
        .clone()
        .next()
        .filter(|l| l.eq_ignore_ascii_case("[InternetShortcut]"))?;
    lines
        .find_map(|line| line.strip_prefix("URL="))
        .map(str::to_owned)
}

pub fn merge(input: &str, addition: &str) -> Option<String> {
    let merged = if input.trim().is_empty() {
        addition.to_owned()
    } else {
        format!("{}\n{addition}", input.trim_end())
    };
    (u64::try_from(merged.len()).ok()? <= DROP_BYTES).then_some(merged)
}

pub fn widths(widths: layout::Widths) -> Element<'static, Message> {
    let mut bar = row![text("Column widths").size(13)]
        .spacing(10)
        .align_y(Center);
    for (column, label) in [
        (Column::Id, "ID"),
        (Column::State, "State"),
        (Column::Progress, "Progress"),
        (Column::Actions, "Actions"),
    ] {
        let step = |label, delta| {
            button(text(label).size(13))
                .padding([2, 8])
                .style(button::subtle)
                .on_press(Message::Shell(Msg::Width(column, delta)))
        };
        bar = bar.push(
            row![
                text(format!("{label} {}", widths.get(column))).size(12),
                step("−", -16),
                step("+", 16)
            ]
            .spacing(2)
            .align_y(Center),
        );
    }
    bar.push(
        button(text("Reset widths").size(12))
            .padding([2, 8])
            .style(button::subtle)
            .on_press(Message::Shell(Msg::ResetWidths)),
    )
    .into()
}

impl App {
    pub fn shell_update(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::Hover(on) => self.shell.hovering = on,
            Msg::Dropped(path) => {
                self.shell.hovering = false;
                self.drop_file(&path);
            }
            Msg::Resized(size) => {
                if !self.shell.hidden {
                    self.shell.layout.resized(size);
                }
            }
            Msg::Moved(point) => self.shell.layout.moved(point),
            Msg::Width(column, delta) => {
                if self.shell.layout.columns.adjust(column, delta) {
                    self.table.widths = self.shell.layout.columns;
                    self.save_layout();
                }
            }
            Msg::ResetWidths => {
                self.shell.layout.columns = layout::Widths::default();
                self.table.widths = self.shell.layout.columns;
                self.save_layout();
            }
            Msg::Shortcut(found) => return self.shortcut(found),
        }
        Task::none()
    }

    fn drop_file(&mut self, path: &Path) {
        let result = ingest(path)
            .and_then(|text| merge(&self.model.input, &text).ok_or(Error::Drop))
            .and_then(|merged| self.model.set_input(merged).map_err(|_| Error::Drop));
        self.shell.status = Some(match result {
            Ok(()) => {
                self.model.error = None;
                self.model.tab = Tab::Links;
                let name = path.file_name().map_or_else(String::new, |n| {
                    n.to_string_lossy().chars().take(80).collect::<String>()
                });
                Ok(format!(
                    "Added {name} to LinkGrabber input. Choose Add links to resolve it."
                ))
            }
            Err(error) => Err(error),
        });
    }

    fn shortcut(&mut self, found: Shortcut) -> Task<Message> {
        match found {
            Shortcut::Tab(tab) => Task::done(Message::Select(tab)),
            Shortcut::Refresh => Task::done(Message::Refresh),
            Shortcut::Start => Task::done(Message::Run(Command::Start)),
            Shortcut::Collect if self.model.tab == Tab::Links => {
                Task::done(Message::Run(Command::Fetch))
            }
            Shortcut::Collect => Task::none(),
            Shortcut::Paste => {
                self.model.tab = Tab::Links;
                Task::done(Message::Paste)
            }
            Shortcut::Hide => self.hide(),
            Shortcut::Quit => self.quit(),
        }
    }

    pub fn quit(&mut self) -> Task<Message> {
        self.shell.quitting = true;
        window::latest().and_then(|id| Task::done(Message::Close(id)))
    }

    pub fn tray_ready(&self) -> bool {
        self.desktop.prefs.tray && crate::desktop::Desktop::tray_supported()
    }

    pub fn hide(&mut self) -> Task<Message> {
        if self.tray_ready() {
            self.shell.hidden = true;
            self.save_layout();
            window::latest().and_then(|id| window::set_mode(id, window::Mode::Hidden))
        } else {
            window::latest().and_then(|id| window::minimize(id, true))
        }
    }

    pub fn show(&mut self) -> Task<Message> {
        self.shell.hidden = false;
        window::latest().and_then(|id| {
            Task::batch([
                window::set_mode(id, window::Mode::Windowed),
                window::minimize(id, false),
                window::gain_focus(id),
            ])
        })
    }

    pub fn save_layout(&mut self) {
        self.shell.layout.columns = self.table.widths;
        if let Err(error) = self.shell.layout.save(&self.cli.state) {
            self.shell.status = Some(Ok(error.to_string()));
        }
    }

    pub fn shell_notice(&self) -> Option<String> {
        if self.shell.hovering {
            return Some("Drop text, HTML or .url files to add them to LinkGrabber.".into());
        }
        match &self.shell.status {
            Some(Ok(text)) => Some(text.clone()),
            Some(Err(error)) => Some(error.to_string()),
            None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Cli;

    #[test]
    fn maps_global_shortcuts() {
        let ctrl = Modifiers::CTRL;
        let key = |c: &str| Key::Character(c.into());
        assert_eq!(shortcut(&key("2"), ctrl), Some(Shortcut::Tab(Tab::Links)));
        assert_eq!(
            shortcut(&key("6"), ctrl),
            Some(Shortcut::Tab(Tab::Settings))
        );
        assert_eq!(
            shortcut(&key("7"), ctrl),
            Some(Shortcut::Tab(Tab::Automation))
        );
        assert_eq!(shortcut(&key("8"), ctrl), Some(Shortcut::Tab(Tab::Mirrors)));
        assert_eq!(shortcut(&key("9"), ctrl), None);
        assert_eq!(shortcut(&key("0"), ctrl), None);
        assert_eq!(shortcut(&key("2"), Modifiers::empty()), None);
        assert_eq!(shortcut(&key("s"), ctrl), Some(Shortcut::Start));
        assert_eq!(shortcut(&key("l"), ctrl), None);
        assert_eq!(
            shortcut(&key("l"), ctrl | Modifiers::SHIFT),
            Some(Shortcut::Paste)
        );
        assert_eq!(shortcut(&key("q"), ctrl | Modifiers::ALT), None);
        assert_eq!(
            shortcut(&Key::Named(Named::F5), Modifiers::empty()),
            Some(Shortcut::Refresh)
        );
    }

    #[test]
    fn ingests_dropped_files_safely() {
        let dir = tempfile::tempdir().unwrap();
        let text = dir.path().join("links.txt");
        fs::write(&text, "https://a.example/x\n").unwrap();
        assert_eq!(ingest(&text).unwrap(), "https://a.example/x\n");
        let url = dir.path().join("x.url");
        fs::write(&url, "[InternetShortcut]\r\nURL=https://b.example/y\r\n").unwrap();
        assert_eq!(ingest(&url).unwrap(), "https://b.example/y");
        fs::write(dir.path().join("blank"), "  \n").unwrap();
        assert_eq!(ingest(&dir.path().join("blank")), Err(Error::Empty));
        fs::write(dir.path().join("bin"), [0xff, 0xfe]).unwrap();
        assert_eq!(ingest(&dir.path().join("bin")), Err(Error::Drop));
        assert_eq!(ingest(dir.path()), Err(Error::Drop));
        let big = dir.path().join("big");
        fs::write(&big, vec![b'a'; 1_048_577]).unwrap();
        assert_eq!(ingest(&big), Err(Error::Drop));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&text, dir.path().join("link")).unwrap();
            assert_eq!(ingest(&dir.path().join("link")), Err(Error::Drop));
        }
        assert_eq!(merge("", "b").unwrap(), "b");
        assert_eq!(merge("a\n\n", "b").unwrap(), "a\nb");
        assert_eq!(merge(&"a".repeat(1 << 20), "b"), None);
    }

    #[test]
    fn drop_and_widths_update_app_and_persist() {
        let dir = tempfile::tempdir().unwrap();
        let cli = Cli::isolated(dir.path());
        let (mut app, _) = App::boot(cli.clone());
        let busy = dir.path().join("busy.txt");
        fs::write(&busy, "https://d.example/").unwrap();
        app.model.running = true;
        let _ = app.shell_update(Msg::Dropped(busy));
        assert!(matches!(app.shell.status, Some(Ok(_))));
        assert!(app.model.editor.text().contains("d.example"));
        let large = dir.path().join("large.txt");
        fs::write(&large, "x".repeat(crate::model::INPUT_LIMIT)).unwrap();
        let _ = app.shell_update(Msg::Dropped(large));
        assert_eq!(app.shell.status, Some(Err(Error::Drop)));
        app.model.work = crate::model::Work::Idle;
        let file = dir.path().join("in.html");
        fs::write(&file, "<a href=\"https://c.example/z\">z</a>").unwrap();
        let _ = app.shell_update(Msg::Dropped(file));
        assert_eq!(app.model.tab, Tab::Links);
        assert!(app.model.input.contains("c.example"));
        assert!(matches!(app.shell.status, Some(Ok(_))));
        let _ = app.shell_update(Msg::Width(Column::State, 30));
        let _ = app.shell_update(Msg::Resized(Size::new(1300., 800.)));
        let _ = app.shell_update(Msg::Moved(Point::new(10., 20.)));
        let _ = app.shell_update(Msg::Shortcut(Shortcut::Hide));
        assert_eq!(app.shell.hidden, app.tray_ready());
        app.save_layout();
        let (restored, _) = App::boot(cli);
        assert_eq!(restored.table.widths.state, 132);
        assert_eq!(restored.shell.layout.width, 1300.);
        assert_eq!(restored.shell.layout.x, Some(10.));
    }
}
