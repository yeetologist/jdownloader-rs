use crate::{App, Message, model::Command};
use iced::{
    Element, Fill,
    widget::{button, container, row, text, text_input},
};
use reqwest::Url;
use std::sync::{Arc, Mutex, PoisonError};

pub const FLAG: &str = "--cyberfile-passwords-stdin";
const VERBS: [&str; 5] = ["grab", "add-link", "add-links", "start", "daemon"];
const HOSTS: [&str; 4] = [
    "cyberfile.me",
    "cyberfile.su",
    "www.cyberfile.me",
    "www.cyberfile.su",
];

#[derive(Clone, Default)]
pub struct Book(Arc<Mutex<Vec<(String, String)>>>);

impl Book {
    fn with<T>(&self, f: impl FnOnce(&mut Vec<(String, String)>) -> T) -> T {
        f(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn add(&self, url: &str, password: &str) {
        if parse(url).is_some() && !password.is_empty() {
            self.with(|list| list.push((url.to_owned(), password.to_owned())));
        }
    }

    pub fn preamble(&self, args: &[&str]) -> Option<String> {
        if !args.first().is_some_and(|verb| VERBS.contains(verb)) {
            return None;
        }
        self.with(|list| {
            (!list.is_empty()).then(|| {
                let mut out = String::new();
                for (url, password) in list.iter() {
                    out.push_str(
                        &serde_json::json!({"url": url, "password": password}).to_string(),
                    );
                    out.push('\n');
                }
                out.push('\n');
                out
            })
        })
    }

    pub fn absorb(&self, stdout: &str) {
        self.with(|list| {
            for line in stdout.lines() {
                let Some((url, index)) = line
                    .strip_prefix("cyberfile-protected ")
                    .and_then(|rest| rest.rsplit_once(' '))
                else {
                    continue;
                };
                let password = index
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| list.get(i))
                    .map(|(_, p)| p.clone());
                if let Some(password) = password
                    && parse(url).is_some()
                {
                    list.push((url.to_owned(), password));
                }
            }
        });
    }
}

fn parse(raw: &str) -> Option<Url> {
    let url = Url::parse(raw.trim()).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    (matches!(url.scheme(), "http" | "https")
        && HOSTS.contains(&host.as_str())
        && url.username().is_empty()
        && url.password().is_none()
        && url.path().len() > 1)
        .then_some(url)
}

#[must_use]
pub fn links(input: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for token in input.split_whitespace() {
        let token = token.trim_end_matches([',', ';', ')', '>', '"']);
        if parse(token).is_some() && !out.iter().any(|u| u == token) {
            out.push(token.to_owned());
        }
    }
    out
}

#[must_use]
pub fn label(raw: &str) -> String {
    let Some(url) = parse(raw) else {
        return "CyberFile link".to_owned();
    };
    let mut segments = url.path_segments().into_iter().flatten();
    match segments.next() {
        Some("folder") => "cyberfile.me/folder/…".to_owned(),
        Some("shared") => "cyberfile.me/shared/…".to_owned(),
        Some(id) => format!("cyberfile.me/{id}"),
        None => "CyberFile link".to_owned(),
    }
}

#[derive(Clone)]
pub enum Retry {
    Collect(String),
    Run(Command),
}

pub struct Prompt {
    urls: Vec<String>,
    typed: String,
    retry: Retry,
}

#[derive(Clone)]
pub enum Msg {
    Typed(String),
    Submit,
    Dismiss,
}

impl App {
    pub(crate) fn offer_cyberfile(&mut self, command: Command, locked: bool) {
        if !locked {
            return;
        }
        let urls = match command {
            Command::Promote(id) => self
                .model
                .data
                .links
                .iter()
                .filter(|link| link.id == id)
                .flat_map(|link| links(&link.name))
                .collect(),
            _ => Vec::new(),
        };
        self.ask_cyberfile(urls, Retry::Run(command));
    }

    pub(crate) fn ask_cyberfile(&mut self, urls: Vec<String>, retry: Retry) {
        if !urls.is_empty() {
            self.cyberfile = Some(Prompt {
                urls,
                typed: String::new(),
                retry,
            });
        }
    }

    pub(crate) fn update_cyberfile(&mut self, msg: Msg) -> iced::Task<Message> {
        match msg {
            Msg::Typed(value) => {
                if let Some(prompt) = &mut self.cyberfile {
                    prompt.typed = value;
                }
            }
            Msg::Dismiss => self.cyberfile = None,
            Msg::Submit => {
                let Some(prompt) = self.cyberfile.take_if(|p| !p.typed.is_empty()) else {
                    return iced::Task::none();
                };
                for url in &prompt.urls {
                    self.cli.secrets.add(url, &prompt.typed);
                }
                self.model.error = None;
                return match prompt.retry {
                    Retry::Collect(input) => {
                        if self.model.set_input(input).is_err() {
                            return iced::Task::none();
                        }
                        iced::Task::done(Message::Run(Command::Fetch))
                    }
                    Retry::Run(command) => iced::Task::done(Message::Run(command)),
                };
            }
        }
        iced::Task::none()
    }

    pub(crate) fn cyberfile_prompt(&self) -> Option<Element<'_, Message>> {
        let prompt = self.cyberfile.as_ref()?;
        let target = match prompt.urls.as_slice() {
            [one] => label(one),
            many => format!("{} CyberFile links", many.len()),
        };
        Some(
            container(
                row![
                    text(format!(
                        "Password for {target} (kept only for this session)"
                    ))
                    .size(14),
                    text_input("Password", &prompt.typed)
                        .secure(true)
                        .on_input(|v| Message::Cyberfile(Msg::Typed(v)))
                        .on_submit(Message::Cyberfile(Msg::Submit))
                        .width(260),
                    button("Unlock").on_press(Message::Cyberfile(Msg::Submit)),
                    button("Cancel")
                        .style(button::secondary)
                        .on_press(Message::Cyberfile(Msg::Dismiss)),
                ]
                .spacing(10)
                .align_y(iced::Alignment::Center),
            )
            .style(container::bordered_box)
            .padding([8, 20])
            .width(Fill)
            .into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn book_is_scoped_ordered_and_extended_by_markers() {
        let book = Book::default();
        assert_eq!(book.preamble(&["start"]), None);
        book.add("https://example.test/folder/x", "nope");
        book.add("https://cyberfile.su/folder/abc", "s3cret");
        assert_eq!(book.preamble(&["links"]), None);
        let first = book.preamble(&["grab", "-"]).unwrap_or_default();
        assert_eq!(first.lines().count(), 2);
        assert!(first.ends_with("\n\n"));
        book.absorb("Collected 1 new links\ncyberfile-protected https://cyberfile.me/Pw01 0\ncyberfile-protected https://evil.test/x 0\ncyberfile-protected https://cyberfile.me/X 9\n");
        let second = book.preamble(&["daemon"]).unwrap_or_default();
        assert_eq!(second.lines().filter(|l| !l.is_empty()).count(), 2);
        assert!(second.contains("https://cyberfile.me/Pw01"));
        assert!(!second.contains("evil.test"));
    }

    #[cfg(unix)]
    #[test]
    fn cli_receives_book_on_stdin_only_for_transfer_verbs() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake-cli");
        std::fs::write(
            &script,
            "#!/bin/sh\nprintf 'ARGS %s\\n' \"$*\"\ncat\necho 'cyberfile-protected https://cyberfile.me/Pw01 0'\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::create_dir_all(dir.path().join("state")).unwrap();
        let cli = crate::cli::Cli::with_program(script, dir.path().join("state"));
        cli.secrets.add(
            "https://cyberfile.me/folder/0123456789abcdef0123456789abcdef",
            "s3cret",
        );
        let rt = tokio::runtime::Runtime::new().unwrap();
        let out = rt
            .block_on(cli.call(
                &["grab", "-", "--expand"],
                Some("https://cyberfile.me/shared/S\n"),
                crate::cli::Error::Grab,
            ))
            .unwrap();
        let args = out.lines().next().unwrap_or_default();
        assert!(args.contains(FLAG) && !args.contains("s3cret"), "{args}");
        assert!(out.contains("\"password\":\"s3cret\""));
        assert!(out.contains("\n\nhttps://cyberfile.me/shared/S"));
        let listed = rt
            .block_on(cli.call(&["links"], None, crate::cli::Error::Read))
            .unwrap();
        assert!(!listed.contains(FLAG) && !listed.contains("s3cret"));
        assert_eq!(
            cli.secrets
                .preamble(&["start"])
                .unwrap_or_default()
                .matches("s3cret")
                .count(),
            2
        );
    }

    #[test]
    fn links_and_labels_never_show_collection_secrets() {
        let found = links(
            "x https://www.cyberfile.me/folder/0123456789abcdef0123456789abcdef, https://cyberfile.me.evil.test/a https://cyberfile.su/AbCd",
        );
        assert_eq!(found.len(), 2);
        assert_eq!(label(&found[0]), "cyberfile.me/folder/…");
        assert_eq!(label(&found[1]), "cyberfile.me/AbCd");
        assert_eq!(
            label("https://cyberfile.me/shared/key"),
            "cyberfile.me/shared/…"
        );
    }
}
