use crate::{App, Message, cli::Error, model::Tab, style::BOLD};
use iced::{
    Element, Fill, Task,
    widget::{button, checkbox, column, container, row, text, text_input},
};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Summary {
    pub pending: usize,
    pub downloads: usize,
    pub links: usize,
    pub expired: usize,
    #[serde(default)]
    pub by_kind: BTreeMap<String, usize>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub provider: String,
    pub host: String,
    pub source_url: String,
    #[serde(default)]
    pub filename: Option<String>,
    pub detection: String,
    pub restriction: String,
    pub workflow: String,
    pub reason: String,
    #[serde(default)]
    pub limitation: Option<String>,
    #[serde(default)]
    pub retry_after_ms: Option<u64>,
}

impl Item {
    #[must_use]
    pub fn is_job(&self) -> bool {
        self.id.starts_with("job:")
    }

    #[must_use]
    pub fn is_link(&self) -> bool {
        self.id.starts_with("link:")
    }
}

#[derive(Deserialize)]
struct Listing {
    summary: Summary,
    items: Vec<Item>,
}

#[derive(Default)]
pub struct Attention {
    pub summary: Summary,
    pub items: Vec<Item>,
    pub expanded: bool,
    import_target: Option<String>,
    import_path: String,
    import_confirm: bool,
    busy: bool,
    notice: Option<String>,
    error: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Load,
    Loaded(Result<String, Error>),
    TogglePanel,
    JumpTo(Tab),
    Action(String, &'static str),
    OpenPage(String),
    Opened(Result<String, Error>),
    StartImport(String),
    CancelImport,
    ImportPath(String),
    ImportConfirm(bool),
    SubmitImport,
    Done(Result<String, Error>),
}

pub fn parse_listing(raw: &str) -> Result<(Summary, Vec<Item>), Error> {
    let parsed: Listing = serde_json::from_str(raw).map_err(|_| Error::Format)?;
    Ok((parsed.summary, parsed.items))
}

#[must_use]
pub fn is_safe_http_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 4096
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    let Some(rest) = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
    else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    !authority.is_empty() && !authority.contains('@')
}

#[must_use]
pub fn complete_args(id: &str, path: &str, confirmed: bool) -> Vec<String> {
    let mut args = vec![
        "attention".to_owned(),
        "complete".to_owned(),
        id.to_owned(),
        path.trim().to_owned(),
    ];
    if confirmed {
        args.push("--confirm".to_owned());
    }
    args
}

impl App {
    fn attention_call(&self, args: Vec<String>) -> Task<Message> {
        let cli = self.cli.clone();
        Task::perform(
            async move {
                let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                cli.call(&refs, None, Error::Control).await
            },
            |r| Message::Attention(Msg::Done(r)),
        )
    }

    pub fn update_attention(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::Load => {
                self.attention.busy = true;
                let cli = self.cli.clone();
                return Task::perform(
                    async move { cli.call(&["attention", "--json"], None, Error::Read).await },
                    |r| Message::Attention(Msg::Loaded(r)),
                );
            }
            Msg::Loaded(Ok(raw)) => {
                self.attention.busy = false;
                match parse_listing(&raw) {
                    Ok((summary, items)) => {
                        self.attention.summary = summary;
                        self.attention.items = items;
                        self.attention.error = None;
                    }
                    Err(err) => self.attention.error = Some(err.to_string()),
                }
            }
            Msg::Loaded(Err(err)) | Msg::Opened(Err(err)) | Msg::Done(Err(err)) => {
                self.attention.busy = false;
                self.attention.error = Some(err.to_string());
            }
            Msg::TogglePanel => {
                self.attention.expanded = !self.attention.expanded;
            }
            Msg::JumpTo(tab) => {
                self.attention.expanded = true;
                self.model.tab = tab;
            }
            Msg::Action(id, op) => {
                self.attention.busy = true;
                self.attention.error = None;
                return self.attention_call(vec!["attention".to_owned(), op.to_owned(), id]);
            }
            Msg::OpenPage(id) => {
                self.attention.busy = true;
                self.attention.error = None;
                let cli = self.cli.clone();
                return Task::perform(
                    async move {
                        cli.call(&["attention", "open-url", &id], None, Error::Control)
                            .await
                    },
                    |r| Message::Attention(Msg::Opened(r)),
                );
            }
            Msg::Opened(Ok(raw_url)) => return self.handle_opened_url(&raw_url),
            Msg::StartImport(id) => {
                self.attention.import_target = Some(id);
                self.attention.import_path.clear();
                self.attention.import_confirm = false;
                self.attention.error = None;
            }
            Msg::CancelImport => {
                self.attention.import_target = None;
                self.attention.import_path.clear();
                self.attention.import_confirm = false;
            }
            Msg::ImportPath(path) => self.attention.import_path = path,
            Msg::ImportConfirm(v) => self.attention.import_confirm = v,
            Msg::SubmitImport => {
                if let Some(id) = self.attention.import_target.clone() {
                    let path = self.attention.import_path.trim().to_owned();
                    if path.is_empty() {
                        self.attention.error =
                            Some("Enter a local file path to import.".to_owned());
                        return Task::none();
                    }
                    self.attention.busy = true;
                    let args = complete_args(&id, &path, self.attention.import_confirm);
                    return self.attention_call(args);
                }
            }
            Msg::Done(Ok(output)) => {
                self.attention.busy = false;
                self.attention.import_target = None;
                self.attention.import_path.clear();
                self.attention.import_confirm = false;
                self.attention.error = None;
                let line = output.trim();
                if !line.is_empty() {
                    self.attention.notice = Some(line.to_owned());
                }
                return Task::batch([
                    self.update_attention(Msg::Load),
                    Task::done(Message::Refresh),
                ]);
            }
        }
        Task::none()
    }

    fn handle_opened_url(&mut self, raw_url: &str) -> Task<Message> {
        self.attention.busy = false;
        let url = raw_url.trim().to_owned();
        if is_safe_http_url(&url) {
            if opener::open(&url).is_ok() {
                self.attention.notice = Some(
                    "Opened provider page in browser. Browser verification does not transfer authorization to Rust."
                        .to_owned(),
                );
            } else {
                self.attention.error = Some("Could not launch system browser.".to_owned());
            }
        } else {
            self.attention.error =
                Some("Refused to open unsafe or non-HTTP provider URL.".to_owned());
        }
        self.update_attention(Msg::Load)
    }

    pub fn attention_badge(&self) -> Option<Element<'_, Message>> {
        let s = &self.attention.summary;
        if s.pending == 0 {
            return None;
        }
        let target = if s.downloads > 0 {
            Tab::Downloads
        } else {
            Tab::Links
        };
        let label = format!(
            "Needs attention: {} ({} downloads, {} links)",
            s.pending, s.downloads, s.links
        );
        Some(
            button(text(label).size(13).font(BOLD))
                .padding([6, 12])
                .on_press(Message::Attention(Msg::JumpTo(target)))
                .into(),
        )
    }

    pub fn attention_strip(&self, downloads_only: bool) -> Option<Element<'_, Message>> {
        let matching: Vec<&Item> = self
            .attention
            .items
            .iter()
            .filter(|i| {
                if downloads_only {
                    i.is_job()
                } else {
                    i.is_link()
                }
            })
            .collect();
        if matching.is_empty() {
            return None;
        }
        let toggle_label = if self.attention.expanded {
            "Hide details"
        } else {
            "Review items"
        };
        let header = row![
            text(format!("Needs attention ({})", matching.len()))
                .size(14)
                .font(BOLD),
            button(text(toggle_label).size(13))
                .padding([4, 10])
                .on_press(Message::Attention(Msg::TogglePanel)),
        ]
        .spacing(10);

        let mut content = column![header].spacing(8);
        if let Some(notice) = &self.attention.notice {
            content = content.push(text(notice).size(12));
        }
        if let Some(err) = &self.attention.error {
            content = content.push(text(err).size(12).font(BOLD));
        }
        if self.attention.expanded {
            for item in matching {
                content = content.push(Self::attention_row(item, downloads_only));
            }
            if let Some(target_id) = &self.attention.import_target {
                content = content.push(self.attention_import_form(target_id));
            }
        }
        Some(
            container(content)
                .style(container::bordered_box)
                .padding([8, 12])
                .width(Fill)
                .into(),
        )
    }

    fn attention_row(item: &Item, allow_import: bool) -> Element<'_, Message> {
        let name = item.filename.as_deref().unwrap_or(&item.source_url);
        let summary_line = format!(
            "{} [{} / {}] {} — {}",
            item.id, item.provider, item.detection, name, item.reason
        );
        let mut actions = row![
            button(text("Open Page").size(12))
                .padding([3, 8])
                .on_press(Message::Attention(Msg::OpenPage(item.id.clone()))),
            button(text("Retry").size(12))
                .padding([3, 8])
                .on_press(Message::Attention(Msg::Action(item.id.clone(), "retry"))),
            button(text("Skip").size(12))
                .padding([3, 8])
                .on_press(Message::Attention(Msg::Action(item.id.clone(), "skip"))),
            button(text("Cancel").size(12))
                .padding([3, 8])
                .on_press(Message::Attention(Msg::Action(item.id.clone(), "cancel"))),
        ]
        .spacing(6);
        if allow_import {
            actions = actions.push(
                button(text("Import Local File").size(12))
                    .padding([3, 8])
                    .on_press(Message::Attention(Msg::StartImport(item.id.clone()))),
            );
        }
        let mut col = column![text(summary_line).size(13), actions].spacing(4);
        if let Some(note) = &item.limitation {
            col = col.push(text(note).size(12));
        }
        col.into()
    }

    fn attention_import_form<'a>(&'a self, target_id: &'a str) -> Element<'a, Message> {
        column![
            text(format!("Manual browser completion for {target_id}"))
                .size(13)
                .font(BOLD),
            row![
                text_input("Path to completed local file...", &self.attention.import_path)
                    .on_input(|v| Message::Attention(Msg::ImportPath(v)))
                    .size(13),
                button(text("Import").size(12))
                    .padding([4, 10])
                    .on_press(Message::Attention(Msg::SubmitImport)),
                button(text("Close").size(12))
                    .padding([4, 10])
                    .on_press(Message::Attention(Msg::CancelImport)),
            ]
            .spacing(8),
            checkbox(self.attention.import_confirm)
                .label("Confirm manually when no trusted checksum is available (marked separately from verified digest)")
                .on_toggle(|v| Message::Attention(Msg::ImportConfirm(v))),
        ]
        .spacing(6)
        .into()
    }

    pub fn attention_diagnostics_summary(&self) -> Element<'_, Message> {
        let s = &self.attention.summary;
        let line = format!(
            "Needs attention: {} pending ({} downloads, {} links), {} expired",
            s.pending, s.downloads, s.links, s.expired
        );
        let mut col = column![text(line).size(13).font(BOLD)].spacing(4);
        for item in self.attention.items.iter().take(10) {
            col = col.push(
                text(format!(
                    "{} [{}] {} ({}) — {}",
                    item.id, item.workflow, item.provider, item.detection, item.reason
                ))
                .size(12),
            );
        }
        container(col)
            .style(container::bordered_box)
            .padding([8, 12])
            .width(Fill)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_attention_listing_and_validates_urls() {
        let raw = r#"{
            "version": 1,
            "summary": {"pending": 1, "downloads": 1, "links": 0, "expired": 0, "by_kind": {"turnstile": 1}},
            "items": [{
                "id": "job:4",
                "provider": "KatFile",
                "host": "katfile.com",
                "source_url": "https://katfile.com/abc/file.bin",
                "filename": "file.bin",
                "detection": "turnstile",
                "restriction": "captcha",
                "workflow": "pending",
                "reason": "Cloudflare Turnstile challenge",
                "limitation": "Browser verification does not transfer authorization to Rust."
            }]
        }"#;
        let (summary, items) = parse_listing(raw).unwrap();
        assert_eq!(summary.pending, 1);
        assert_eq!(items.len(), 1);
        assert!(items[0].is_job());
        assert!(!items[0].is_link());
        assert!(is_safe_http_url("https://katfile.com/abc/file.bin"));
        assert!(!is_safe_http_url("file:///etc/passwd"));
        assert!(!is_safe_http_url("javascript:alert(1)"));
        assert!(!is_safe_http_url("https://user:pass@katfile.com/x"));
        assert_eq!(
            complete_args("job:4", "/tmp/a.bin", true),
            vec!["attention", "complete", "job:4", "/tmp/a.bin", "--confirm"]
        );
    }

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn desktop_attention_roundtrip_and_manual_complete_via_cli() {
        let dir = tempfile::tempdir().unwrap();
        let cli = crate::cli::Cli::built(dir.path()).unwrap();
        let state = cli.state.clone();
        std::fs::create_dir_all(&state).unwrap();
        let dst = dir.path().join("file.bin");
        let src = dir.path().join("browser.bin");
        std::fs::write(&src, b"desktop-manual-bytes").unwrap();

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            cli.call(
                &[
                    "add",
                    "http://127.0.0.1:9/file.bin",
                    "--output",
                    dst.to_str().unwrap(),
                ],
                None,
                Error::Control,
            )
            .await
            .unwrap();

            std::fs::write(
                state.join("attention.json"),
                serde_json::json!({
                    "version": 1,
                    "items": [{
                        "id": "job:1",
                        "subject": {"scope": "job", "id": 1},
                        "provider": "KatFile",
                        "host": "127.0.0.1",
                        "source_url": "http://127.0.0.1:9/file.bin",
                        "filename": "file.bin",
                        "detection": "turnstile",
                        "restriction": "captcha",
                        "workflow": "pending",
                        "reason": "Cloudflare Turnstile challenge",
                        "created_ms": 1000,
                        "updated_ms": 1000
                    }]
                })
                .to_string(),
            )
            .unwrap();

            let raw = cli
                .call(&["attention", "--json"], None, Error::Read)
                .await
                .unwrap();
            let (summary, items) = parse_listing(&raw).unwrap();
            assert_eq!(summary.pending, 1);
            assert_eq!(items[0].id, "job:1");

            let args = complete_args("job:1", src.to_str().unwrap(), true);
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let completed = cli.call(&refs, None, Error::Control).await.unwrap();
            assert!(completed.contains("manually_confirmed"));
            assert_eq!(std::fs::read(&dst).unwrap(), b"desktop-manual-bytes");
        });
    }
}
