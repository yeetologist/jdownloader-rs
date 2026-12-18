use crate::{App, Message, cli::Error};
use iced::{
    Element, Fill, Task,
    widget::{button, column, container, row, text, text_input},
};
use serde::Deserialize;

const POLICIES: [(&str, &str); 4] = [
    ("ask", "Ask"),
    ("skip", "Skip"),
    ("rename", "Auto-rename"),
    ("reuse", "Use if verified identical"),
];

#[derive(Default)]
pub struct Decisions {
    rows: Vec<Row>,
    if_exists: String,
    forced: String,
    confirm: Option<u64>,
    busy: bool,
    error: Option<Error>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
struct Row {
    job: u64,
    path: String,
    size: Option<u64>,
    decision: Option<String>,
    detail: String,
}

#[derive(Deserialize)]
struct Listing {
    conflicts: Vec<Row>,
}

#[derive(Deserialize)]
struct Policy {
    if_exists: String,
    max_forced: u16,
}

#[derive(Clone)]
pub enum Msg {
    Load,
    Loaded(Result<(String, String), Error>),
    Policy(&'static str),
    Forced(String),
    SaveForced,
    Decide(u64, &'static str),
    Confirm(Option<u64>),
    Done(Result<String, Error>),
}

fn parse(conflicts: &str, policy: &str) -> Result<(Vec<Row>, Policy), Error> {
    let listing: Listing = serde_json::from_str(conflicts).map_err(|_| Error::Format)?;
    let policy: Policy = serde_json::from_str(policy).map_err(|_| Error::Format)?;
    Ok((listing.conflicts, policy))
}

fn decision_args(job: u64, choice: &str) -> Vec<String> {
    let mut args = vec!["conflicts".into(), job.to_string(), choice.into()];
    if choice == "replace" {
        args.push("--confirm".into());
    }
    args
}

fn forced(input: &str) -> Option<u16> {
    input.trim().parse().ok().filter(|n| (1..=40).contains(n))
}

impl App {
    fn engine_call(&self, args: Vec<String>) -> Task<Message> {
        let cli = self.cli.clone();
        Task::perform(
            async move {
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                cli.call(&args, None, Error::Control).await
            },
            |r| Message::Decisions(Msg::Done(r)),
        )
    }

    pub fn update_decisions(&mut self, msg: Msg) -> Task<Message> {
        let state = &mut self.decisions;
        match msg {
            Msg::Load => {
                state.busy = true;
                let cli = self.cli.clone();
                return Task::perform(
                    async move {
                        let conflicts = cli
                            .call(&["conflicts", "--json"], None, Error::Read)
                            .await?;
                        let policy = cli.call(&["policy", "--json"], None, Error::Read).await?;
                        Ok((conflicts, policy))
                    },
                    |r| Message::Decisions(Msg::Loaded(r)),
                );
            }
            Msg::Loaded(result) => {
                state.busy = false;
                match result.and_then(|(c, p)| parse(&c, &p)) {
                    Ok((rows, policy)) => {
                        state.rows = rows;
                        state.if_exists = policy.if_exists;
                        state.forced = policy.max_forced.to_string();
                        state.error = None;
                    }
                    Err(error) => state.error = Some(error),
                }
            }
            Msg::Forced(value) => state.forced = value,
            Msg::Confirm(job) => state.confirm = job,
            Msg::Policy(value) => {
                state.busy = true;
                return self.engine_call(vec!["policy".into(), "if-exists".into(), value.into()]);
            }
            Msg::SaveForced => {
                let Some(count) = forced(&state.forced) else {
                    state.error = Some(Error::Format);
                    return Task::none();
                };
                state.busy = true;
                return self.engine_call(vec!["policy".into(), "forced".into(), count.to_string()]);
            }
            Msg::Decide(job, choice) => {
                state.busy = true;
                state.confirm = None;
                return self.engine_call(decision_args(job, choice));
            }
            Msg::Done(result) => {
                state.busy = false;
                state.error = result.err();
                return Task::batch([self.update_decisions(Msg::Load), self.refresh()]);
            }
        }
        Task::none()
    }

    fn conflict_row<'a>(&self, row: &'a Row) -> Element<'a, Message> {
        let state = &self.decisions;
        let idle = !state.busy;
        let act = |label, choice| {
            button(label)
                .on_press_maybe(idle.then_some(Message::Decisions(Msg::Decide(row.job, choice))))
        };
        let size = row
            .size
            .map_or_else(|| "in use".to_owned(), |s| format!("{s} bytes"));
        let replace: Element<'a, Message> = if state.confirm == Some(row.job) {
            row![
                text("Replace the existing file? It cannot be restored."),
                act("Replace", "replace"),
                button("Keep it").on_press(Message::Decisions(Msg::Confirm(None)))
            ]
            .spacing(8)
            .into()
        } else {
            button("Replace…")
                .on_press_maybe(
                    (idle && row.size.is_some())
                        .then_some(Message::Decisions(Msg::Confirm(Some(row.job)))),
                )
                .into()
        };
        container(
            column![
                text(format!(
                    "#{} · {} · {size} · {}",
                    row.job,
                    row.detail,
                    row.decision
                        .as_deref()
                        .unwrap_or("waiting for your decision")
                )),
                text(&row.path).size(14),
                row![
                    act("Skip", "skip"),
                    act("Auto-rename", "rename"),
                    act("Use if identical", "reuse"),
                    replace
                ]
                .spacing(8)
            ]
            .spacing(6),
        )
        .style(container::rounded_box)
        .width(Fill)
        .padding(12)
        .into()
    }

    pub fn decisions(&self) -> Element<'_, Message> {
        let state = &self.decisions;
        let idle = !state.busy;
        let policies = row(POLICIES.iter().map(|&(value, label)| {
            let current = state.if_exists == value;
            button(text(if current {
                format!("● {label}")
            } else {
                label.to_owned()
            }))
            .on_press_maybe((idle && !current).then_some(Message::Decisions(Msg::Policy(value))))
            .into()
        }))
        .spacing(8);
        let forced_row = row![
            text("Extra forced downloads (1–40)"),
            text_input("5", &state.forced)
                .on_input(|v| Message::Decisions(Msg::Forced(v)))
                .width(80),
            button("Save").on_press_maybe(
                (idle && forced(&state.forced).is_some())
                    .then_some(Message::Decisions(Msg::SaveForced))
            )
        ]
        .spacing(8)
        .align_y(iced::Center);
        let mut body = column![
            text(format!("Existing files ({})", state.rows.len())).size(20),
            row![text("When a file already exists:"), policies]
                .spacing(8)
                .align_y(iced::Center),
            forced_row,
        ]
        .spacing(10);
        if let Some(error) = state.error {
            body = body.push(text(error.to_string()));
        }
        body.push(column(state.rows.iter().map(|r| self.conflict_row(r))).spacing(6))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_and_policy_parse_and_forced_input_is_bounded() {
        let conflicts = r#"{"version":1,"conflicts":[{"job":3,"path":"/d/a.bin","size":8,"modified_ms":1,"since_ms":2,"decision":null,"detail":"file exists"}]}"#;
        let policy = r#"{"if_exists":"ask","max_forced":5,"version":1}"#;
        let (rows, policy) = parse(conflicts, policy).unwrap();
        assert_eq!(rows[0].job, 3);
        assert_eq!(rows[0].size, Some(8));
        assert_eq!((policy.if_exists.as_str(), policy.max_forced), ("ask", 5));
        assert!(parse("{", policy_json()).is_err());
        assert_eq!(forced("40"), Some(40));
        assert_eq!(forced("0"), None);
        assert_eq!(forced("41"), None);
    }

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn existing_file_decisions_run_through_the_cli() {
        use crate::cli::Cli;
        let dir = tempfile::tempdir().unwrap();
        let cli = Cli::built(dir.path()).unwrap();
        std::fs::create_dir_all(&cli.state).unwrap();
        let target = dir.path().join("taken.bin");
        let (mut app, _) = crate::App::boot(cli.clone());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let call = |args: Vec<String>| {
            runtime.block_on(async {
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                cli.call(&args, None, Error::Control).await
            })
        };
        let out = target.to_string_lossy().into_owned();
        call(vec![
            "add".into(),
            "http://127.0.0.1:9/taken.bin".into(),
            "--output".into(),
            out,
        ])
        .unwrap();
        std::fs::write(&target, b"keep").unwrap();
        assert!(call(vec!["start".into()]).is_err());
        let loaded = call(vec!["conflicts".into(), "--json".into()])
            .and_then(|c| call(vec!["policy".into(), "--json".into()]).map(|p| (c, p)));
        let _ = app.update_decisions(Msg::Loaded(loaded));
        assert_eq!(app.decisions.rows.len(), 1);
        assert_eq!(app.decisions.rows[0].size, Some(4));
        assert_eq!(app.decisions.if_exists, "ask");
        let job = app.decisions.rows[0].job;
        let _ = app.update_decisions(Msg::Confirm(Some(job)));
        assert_eq!(app.decisions.confirm, Some(job));
        let _ = app.update_decisions(Msg::Decide(job, "replace"));
        assert_eq!(app.decisions.confirm, None);
        let decided = call(decision_args(job, "replace")).unwrap();
        assert_eq!(decided.trim(), format!("{job} Queued replace"));
        assert!(call(vec!["conflicts".into(), job.to_string(), "replace".into()]).is_err());
        assert!(call(vec!["policy".into(), "forced".into(), "41".into()]).is_err());
        call(vec!["policy".into(), "forced".into(), "7".into()]).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"keep");
    }

    fn policy_json() -> &'static str {
        r#"{"if_exists":"ask","max_forced":5,"version":1}"#
    }
}
