use crate::{App, Message, cli::Error};
use iced::{
    Element, Fill, Task,
    widget::{button, checkbox, column, container, row, scrollable, text},
};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Default)]
pub struct Logs {
    rows: Vec<Entry>,
    loading: bool,
    failures: bool,
    error: Option<Error>,
}

struct Entry {
    time: u64,
    failed: bool,
    summary: String,
    action: String,
}

impl Entry {
    fn parse(line: &str) -> Result<Self, Error> {
        let fields: Vec<_> = line.split('\t').collect();
        let [job, attempt, time, state, category, detail, action] = fields.as_slice() else {
            return Err(Error::Format);
        };
        let number = |s: &str| s.parse::<u64>().map_err(|_| Error::Format);
        if ![state, category, detail].iter().all(|v| {
            !v.is_empty()
                && v.len() <= 40
                && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }) || action.contains(['/', '\\', '?', '@'])
            || action.chars().any(char::is_control)
        {
            return Err(Error::Format);
        }
        let summary = format!(
            "#{} · Attempt {} · {state} · {category} {detail}",
            number(job)?,
            number(attempt)?
        );
        Ok(Self {
            time: number(time)?,
            failed: *state == "Failed",
            summary,
            action: (*action).into(),
        })
    }
}

#[derive(Clone)]
pub enum Msg {
    Load,
    Loaded(Result<String, Error>),
    Failures(bool),
    Copy,
}

impl Logs {
    fn visible(&self) -> impl Iterator<Item = &Entry> {
        self.rows
            .iter()
            .rev()
            .filter(|e| !self.failures || e.failed)
    }

    fn report(&self) -> String {
        use std::fmt::Write;
        let mut report = String::new();
        for e in self.visible() {
            let _ = writeln!(report, "{} {} — {}", e.time, e.summary, e.action);
        }
        report
    }
}

impl App {
    pub fn update_logs(&mut self, msg: Msg) -> Task<Message> {
        let logs = &mut self.logs;
        match msg {
            Msg::Load if !logs.loading => {
                logs.loading = true;
                logs.error = None;
                let cli = self.cli.clone();
                return Task::perform(
                    async move { cli.call(&["logs"], None, Error::Read).await },
                    |r| Message::Logs(Msg::Loaded(r)),
                );
            }
            Msg::Loaded(result) => {
                logs.loading = false;
                logs.rows.clear();
                match result.and_then(|s| s.lines().map(Entry::parse).collect()) {
                    Ok(rows) => logs.rows = rows,
                    Err(error) => logs.error = Some(error),
                }
            }
            Msg::Failures(value) => logs.failures = value,
            Msg::Copy => return iced::clipboard::write(logs.report()),
            Msg::Load => (),
        }
        Task::none()
    }

    pub fn logs(&self) -> Element<'_, Message> {
        let logs = &self.logs;
        let count = logs.visible().count();
        let controls = row![
            text(format!("Download attempts ({count})"))
                .size(20)
                .width(Fill),
            checkbox(logs.failures)
                .label("Failures only")
                .on_toggle(|v| Message::Logs(Msg::Failures(v))),
            button("Reload").on_press_maybe((!logs.loading).then_some(Message::Logs(Msg::Load))),
            button("Copy report").on_press_maybe((count > 0).then_some(Message::Logs(Msg::Copy)))
        ]
        .spacing(14)
        .align_y(iced::Center);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let body: Element<'_, Message> = if let Some(e) = logs.error {
            text(e.to_string()).into()
        } else if logs.loading {
            text("Loading attempts…").into()
        } else if count == 0 {
            text("No matching attempts recorded.").into()
        } else {
            scrollable(
                column(logs.visible().map(|e| {
                    let age = now.saturating_sub(e.time);
                    let ago = match age {
                        0..60 => format!("{age}s ago"),
                        60..3600 => format!("{}m ago", age / 60),
                        3600..86400 => format!("{}h ago", age / 3600),
                        _ => format!("{}d ago", age / 86400),
                    };
                    container(
                        column![
                            row![text(&e.summary).width(Fill), text(ago)],
                            text(&e.action).size(14)
                        ]
                        .spacing(4),
                    )
                    .style(container::rounded_box)
                    .width(Fill)
                    .padding(12)
                    .into()
                }))
                .spacing(6),
            )
            .into()
        };
        column![self.decisions(), controls, body].spacing(12).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_respects_filter_and_rejects_urls() -> Result<(), Error> {
        let bad = "1\t2\t123\tFailed\tserver\t503\tTry later";
        let good = "2\t1\t124\tCompleted\tnone\t-\tNo action needed";
        let mut logs = Logs {
            rows: vec![Entry::parse(bad)?, Entry::parse(good)?],
            ..Logs::default()
        };
        assert!(logs.report().starts_with("124 #2"));
        logs.failures = true;
        assert_eq!(
            logs.report(),
            "123 #1 · Attempt 2 · Failed · server 503 — Try later\n"
        );
        assert!(Entry::parse(&bad.replace("503", "https://example.test/?secret")).is_err());
        assert!(Entry::parse("malformed").is_err());
        Ok(())
    }
}
