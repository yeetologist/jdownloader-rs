use crate::{App, Message, cli::Error};
use iced::{
    Element, Fill, Task,
    widget::{button, column, container, pick_list, row, scrollable, text, text_input},
};
use std::collections::BTreeMap;

const CONCURRENCY: [usize; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
const CLEANUP: [&str; 3] = ["keep", "trash", "delete"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: u64,
    pub status: String,
    pub detail: String,
    pub source: String,
    pub dest: String,
    pub package: String,
    pub processed: u64,
    pub total: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    File,
    Package,
    Session,
}

impl std::fmt::Display for Scope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::File => "This archive",
            Self::Package => "This package",
            Self::Session => "This session",
        })
    }
}

#[derive(Default)]
pub struct State {
    rows: Vec<Row>,
    loading: bool,
    error: Option<Error>,
    notice: String,
    prompt: Option<(u64, String, Scope)>,
    files: BTreeMap<String, Vec<String>>,
    packages: BTreeMap<String, Vec<String>>,
    session: Vec<String>,
    concurrency: usize,
    cleanup: String,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Load,
    Loaded(Result<(String, String), Error>),
    Retry(u64),
    Cancel(u64),
    Remove(u64),
    RunNow,
    Done(Result<String, Error>),
    Prompt(u64),
    Typed(String),
    Scoped(Scope),
    Submit,
    Dismiss,
    Concurrency(usize),
    Cleanup(&'static str),
}

pub fn parse(json: &str) -> Result<Vec<Row>, Error> {
    let values: Vec<serde_json::Value> = serde_json::from_str(json).map_err(|_| Error::Format)?;
    values
        .iter()
        .map(|value| {
            let field = |name: &str| value[name].as_str().unwrap_or_default().to_owned();
            Ok(Row {
                id: value["id"].as_u64().ok_or(Error::Format)?,
                status: field("status"),
                detail: field("detail"),
                source: field("source"),
                dest: field("dest"),
                package: field("package"),
                processed: value["processed"].as_u64().unwrap_or_default(),
                total: value["total"].as_u64().unwrap_or_default(),
            })
        })
        .collect()
}

fn remember(list: &mut Vec<String>, password: &str) {
    list.retain(|known| known != password);
    list.insert(0, password.to_owned());
}

impl State {
    pub fn secrets(&self) -> String {
        let mut lines = String::new();
        let mut push = |scope: &str, key: &str, password: &str| {
            let line = if key.is_empty() {
                serde_json::json!({"scope": scope, "password": password})
            } else {
                serde_json::json!({"scope": scope, "key": key, "password": password})
            };
            lines.push_str(&line.to_string());
            lines.push('\n');
        };
        for (key, list) in &self.files {
            list.iter().rev().for_each(|p| push("file", key, p));
        }
        for (key, list) in &self.packages {
            list.iter().rev().for_each(|p| push("package", key, p));
        }
        self.session
            .iter()
            .rev()
            .for_each(|p| push("session", "", p));
        lines
    }

    fn store(&mut self, id: u64, password: &str, scope: Scope) {
        let Some(row) = self.rows.iter().find(|row| row.id == id) else {
            return;
        };
        let (source, package) = (row.source.clone(), row.package.clone());
        match scope {
            Scope::File => remember(self.files.entry(source).or_default(), password),
            Scope::Package if !package.is_empty() => {
                remember(self.packages.entry(package).or_default(), password);
            }
            _ => remember(&mut self.session, password),
        }
    }

    pub fn row(&self, id: u64) -> Option<&Row> {
        self.rows.iter().find(|row| row.id == id)
    }
}

fn command(msg: &Msg) -> Option<Vec<String>> {
    let (verb, value) = match msg {
        Msg::Retry(id) => ("retry", id.to_string()),
        Msg::Cancel(id) => ("cancel", id.to_string()),
        Msg::Remove(id) => ("remove", id.to_string()),
        Msg::Concurrency(value) => ("--concurrency", value.to_string()),
        Msg::Cleanup(value) => ("--cleanup", (*value).to_owned()),
        _ => return None,
    };
    let mut args = vec!["extraction".to_owned()];
    if verb.starts_with("--") {
        args.push("settings".to_owned());
    }
    args.extend([verb.to_owned(), value]);
    Some(args)
}

fn progress(row: &Row) -> String {
    if row.total == 0 {
        return String::new();
    }
    format!("{}%", row.processed.saturating_mul(100) / row.total.max(1))
}

impl App {
    fn extraction_call(&self, args: Vec<String>, input: Option<String>) -> Task<Message> {
        let cli = self.cli.clone();
        Task::perform(
            async move {
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                cli.call(&args, input.as_deref(), Error::Control).await
            },
            |result| Message::Extraction(Msg::Done(result)),
        )
    }

    fn extraction_run(&self) -> Task<Message> {
        let input = self.extraction.secrets();
        self.extraction_call(
            vec![
                "extraction".into(),
                "run".into(),
                "--passwords-stdin".into(),
            ],
            Some(input),
        )
    }

    pub fn update_extraction(&mut self, msg: Msg) -> Task<Message> {
        let state = &mut self.extraction;
        match msg {
            Msg::Load if !state.loading => {
                state.loading = true;
                let cli = self.cli.clone();
                return Task::perform(
                    async move {
                        let list = cli
                            .call(&["extraction", "list", "--json"], None, Error::Read)
                            .await?;
                        let settings = cli
                            .call(&["extraction", "settings"], None, Error::Read)
                            .await?;
                        Ok((list, settings))
                    },
                    |result| Message::Extraction(Msg::Loaded(result)),
                );
            }
            Msg::Load => (),
            Msg::Loaded(result) => {
                state.loading = false;
                match result.and_then(|(list, settings)| Ok((parse(&list)?, settings))) {
                    Ok((rows, settings)) => {
                        state.rows = rows;
                        state.error = None;
                        for pair in settings.split_whitespace() {
                            match pair.split_once('=') {
                                Some(("concurrency", v)) => {
                                    state.concurrency = v.parse().unwrap_or(1);
                                }
                                Some(("cleanup", v)) => v.clone_into(&mut state.cleanup),
                                _ => (),
                            }
                        }
                    }
                    Err(error) => state.error = Some(error),
                }
            }
            Msg::RunNow => return self.extraction_run(),
            Msg::Done(result) => {
                state.notice = match result {
                    Ok(output) => output.lines().last().unwrap_or_default().to_owned(),
                    Err(error) => error.to_string(),
                };
                return self.update_extraction(Msg::Load);
            }
            Msg::Prompt(id) => state.prompt = Some((id, String::new(), Scope::File)),
            Msg::Typed(value) => {
                if let Some(prompt) = &mut state.prompt {
                    prompt.1 = value;
                }
            }
            Msg::Scoped(scope) => {
                if let Some(prompt) = &mut state.prompt {
                    prompt.2 = scope;
                }
            }
            Msg::Dismiss => state.prompt = None,
            Msg::Submit => {
                let Some((id, password, scope)) = state.prompt.take() else {
                    return Task::none();
                };
                if !password.is_empty() {
                    state.store(id, &password, scope);
                }
                let retry = self.extraction_call(
                    vec!["extraction".into(), "retry".into(), id.to_string()],
                    None,
                );
                return retry.chain(self.extraction_run());
            }
            Msg::Retry(_)
            | Msg::Cancel(_)
            | Msg::Remove(_)
            | Msg::Concurrency(_)
            | Msg::Cleanup(_) => {
                if let Some(args) = command(&msg) {
                    return self.extraction_call(args, None);
                }
            }
        }
        Task::none()
    }

    fn extraction_row(row: &Row) -> Element<'_, Message> {
        let id = row.id;
        let mut actions = row![].spacing(6);
        if row.status == "password" {
            actions = actions
                .push(button("Enter password").on_press(Message::Extraction(Msg::Prompt(id))));
        }
        if matches!(row.status.as_str(), "failed" | "cancelled" | "password") {
            actions = actions.push(button("Retry").on_press(Message::Extraction(Msg::Retry(id))));
        }
        if matches!(
            row.status.as_str(),
            "running" | "queued" | "waiting" | "password"
        ) {
            actions = actions.push(button("Cancel").on_press(Message::Extraction(Msg::Cancel(id))));
        }
        if !matches!(row.status.as_str(), "running" | "staged") {
            actions = actions.push(button("Remove").on_press(Message::Extraction(Msg::Remove(id))));
        }
        let name = std::path::Path::new(&row.source)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        row![
            text(format!("#{id}")).width(48),
            text(name).width(Fill),
            text(row.status.clone()).width(90),
            text(progress(row)).width(54),
            text(row.detail.clone()).width(Fill),
            actions,
        ]
        .spacing(10)
        .into()
    }

    pub fn extraction(&self) -> Element<'_, Message> {
        let state = &self.extraction;
        let controls = row![
            text(format!("Extraction queue ({})", state.rows.len()))
                .size(20)
                .width(Fill),
            text("Parallel"),
            pick_list(CONCURRENCY, Some(state.concurrency.max(1)), |v| {
                Message::Extraction(Msg::Concurrency(v))
            }),
            text("After success"),
            pick_list(
                CLEANUP,
                CLEANUP.iter().copied().find(|c| *c == state.cleanup),
                |v| { Message::Extraction(Msg::Cleanup(v)) }
            ),
            button("Run now").on_press(Message::Extraction(Msg::RunNow)),
            button("Reload")
                .on_press_maybe((!state.loading).then_some(Message::Extraction(Msg::Load))),
        ]
        .spacing(12);
        let mut body = column![controls].spacing(12);
        if let Some((id, value, scope)) = &state.prompt {
            let name = state
                .row(*id)
                .map(|row| row.source.clone())
                .unwrap_or_default();
            body = body.push(
                container(
                    column![
                        text(format!("Password for {name}")),
                        text_input("Archive password", value)
                            .secure(true)
                            .on_input(|v| Message::Extraction(Msg::Typed(v)))
                            .on_submit(Message::Extraction(Msg::Submit)),
                        row![
                            text("Remember for"),
                            pick_list(
                                [Scope::File, Scope::Package, Scope::Session],
                                Some(*scope),
                                |s| { Message::Extraction(Msg::Scoped(s)) }
                            ),
                            text("Kept in memory only; never saved."),
                            button("Try").on_press(Message::Extraction(Msg::Submit)),
                            button("Dismiss").on_press(Message::Extraction(Msg::Dismiss)),
                        ]
                        .spacing(10),
                    ]
                    .spacing(8),
                )
                .padding(10),
            );
        }
        if !state.notice.is_empty() {
            body = body.push(text(state.notice.clone()));
        }
        if let Some(error) = &state.error {
            body = body.push(text(error.to_string()));
        }
        let rows = column(state.rows.iter().map(Self::extraction_row)).spacing(6);
        body.push(scrollable(rows).height(Fill)).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_queue_and_keeps_passwords_in_scoped_memory() {
        let rows = parse(
            r#"[{"id":3,"status":"password","detail":"wrong_password","source":"/d/a.7z","dest":null,"package":"P","attempts":1,"processed":5,"total":10,"volumes":1}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].id, 3);
        assert_eq!(progress(&rows[0]), "50%");
        assert!(parse("{}").is_err());
        let mut state = State {
            rows,
            ..State::default()
        };
        state.store(3, "one", Scope::File);
        state.store(3, "two", Scope::Package);
        state.store(3, "three", Scope::Session);
        state.store(3, "four", Scope::Session);
        let lines: Vec<serde_json::Value> = state
            .secrets()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0]["scope"], "file");
        assert_eq!(lines[0]["key"], "/d/a.7z");
        assert_eq!(lines[1]["key"], "P");
        assert_eq!(lines[2]["password"], "three");
        assert_eq!(lines[3]["password"], "four");
        assert_eq!(
            command(&Msg::Concurrency(2)).unwrap(),
            ["extraction", "settings", "--concurrency", "2"]
        );
        assert_eq!(
            command(&Msg::Retry(4)).unwrap(),
            ["extraction", "retry", "4"]
        );
        assert!(command(&Msg::Load).is_none());
    }

    fn tar(name: &str, data: &[u8]) -> Vec<u8> {
        let mut header = [0u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[100..108].copy_from_slice(b"0000644\0");
        header[108..116].copy_from_slice(b"0000000\0");
        header[116..124].copy_from_slice(b"0000000\0");
        header[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
        header[136..148].copy_from_slice(b"00000000000\0");
        header[156] = b'0';
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");
        header[148..156].copy_from_slice(b"        ");
        let sum: u32 = header.iter().map(|&b| u32::from(b)).sum();
        header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        let mut out = header.to_vec();
        out.extend_from_slice(data);
        out.resize(out.len().div_ceil(512) * 512 + 1024, 0);
        out
    }

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn extraction_tab_drives_queue_through_cli() {
        let dir = tempfile::tempdir().unwrap();
        let cli = crate::cli::Cli::built(dir.path()).unwrap();
        std::fs::create_dir_all(&cli.state).unwrap();
        let archive = dir.path().join("bundle.tar");
        std::fs::write(&archive, tar("note.txt", b"desktop")).unwrap();
        let (mut app, _) = crate::App::boot(cli.clone());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let load = |app: &mut App| {
            let loaded = runtime.block_on(async {
                let list = cli
                    .call(&["extraction", "list", "--json"], None, Error::Read)
                    .await?;
                let settings = cli
                    .call(&["extraction", "settings"], None, Error::Read)
                    .await?;
                Ok((list, settings))
            });
            let _ = app.update_extraction(Msg::Loaded(loaded));
        };
        let path = archive.to_str().unwrap();
        runtime
            .block_on(cli.call(&["extraction", "enqueue", path], None, Error::Control))
            .unwrap();
        let args = command(&Msg::Concurrency(2)).unwrap();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        runtime
            .block_on(cli.call(&args, None, Error::Control))
            .unwrap();
        load(&mut app);
        assert_eq!(app.extraction.rows.len(), 1);
        assert_eq!(app.extraction.rows[0].status, "waiting");
        assert_eq!(app.extraction.concurrency, 2);
        let input = app.extraction.secrets();
        runtime
            .block_on(cli.call(
                &["extraction", "run", "--passwords-stdin"],
                Some(&input),
                Error::Control,
            ))
            .unwrap();
        load(&mut app);
        assert_eq!(app.extraction.rows[0].status, "done");
        assert_eq!(
            std::fs::read(dir.path().join("bundle/note.txt")).unwrap(),
            b"desktop"
        );
        let _ = app.extraction();
    }
}
