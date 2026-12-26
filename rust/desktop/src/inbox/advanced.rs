use crate::cli::{Cli, Error};
use iced::{
    Element, Fill, Task,
    widget::{button, column, row, scrollable, text, text_input},
};
use std::io::Write;

const IMPORT_FILE: &str = "collection-import.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RuleRow {
    pub(crate) kind: String,
    pub(crate) position: usize,
    pub(crate) id: String,
    pub(crate) enabled: bool,
    pub(crate) any: bool,
    pub(crate) name: String,
}

pub(crate) fn parse_rows(listing: &str) -> Vec<RuleRow> {
    listing
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(6, ' ');
            Some(RuleRow {
                kind: parts.next()?.to_owned(),
                position: parts.next()?.parse().ok()?,
                id: parts.next()?.to_owned(),
                enabled: parts.next()? == "enabled",
                any: parts.next()? == "any",
                name: parts.next().unwrap_or_default().to_owned(),
            })
        })
        .collect()
}

#[derive(Default)]
pub(crate) struct AdvancedState {
    pub(crate) rows: Vec<RuleRow>,
    pub(crate) buffer: String,
    pub(crate) link: String,
    pub(crate) output: String,
}

#[derive(Clone, Debug)]
pub(crate) enum AdvancedMsg {
    Load,
    Buffer(String),
    Link(String),
    Validate,
    Apply,
    Export,
    Rollback,
    Toggle(String, bool),
    Move(String, usize),
    Explain,
    Listed(Result<String, Error>),
    Exported(Result<String, Error>),
    Done(Result<String, Error>),
}

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_owned()).collect()
}

fn stage(cli: &Cli, json: &str) -> Result<String, &'static str> {
    let mut file = tempfile::NamedTempFile::new_in(&cli.state).map_err(|_| "Cannot stage rules")?;
    file.write_all(json.as_bytes())
        .map_err(|_| "Cannot stage rules")?;
    let path = cli.state.join(IMPORT_FILE);
    file.persist(&path).map_err(|_| "Cannot stage rules")?;
    path.to_str().map(str::to_owned).ok_or("Cannot stage rules")
}

impl AdvancedState {
    pub(crate) fn update<M: Send + 'static>(
        &mut self,
        msg: AdvancedMsg,
        cli: &Cli,
        map: fn(AdvancedMsg) -> M,
    ) -> Task<M> {
        let args = match msg {
            AdvancedMsg::Load => {
                let cli = cli.clone();
                let listing = owned(&["collection", "rules"]);
                return Task::perform(async move { cli.rules(&listing).await }, move |r| {
                    map(AdvancedMsg::Listed(r))
                });
            }
            AdvancedMsg::Export => {
                let cli = cli.clone();
                let export = owned(&["collection", "export"]);
                return Task::perform(async move { cli.rules(&export).await }, move |r| {
                    map(AdvancedMsg::Exported(r))
                });
            }
            AdvancedMsg::Buffer(value) => {
                self.buffer = value;
                return Task::none();
            }
            AdvancedMsg::Link(value) => {
                self.link = value;
                return Task::none();
            }
            AdvancedMsg::Listed(result) => {
                match result {
                    Ok(listing) => self.rows = parse_rows(&listing),
                    Err(error) => self.output = error.to_string(),
                }
                return Task::none();
            }
            AdvancedMsg::Exported(result) => {
                match result {
                    Ok(json) => json.trim().clone_into(&mut self.buffer),
                    Err(error) => self.output = error.to_string(),
                }
                return Task::none();
            }
            AdvancedMsg::Done(result) => {
                self.output = match result {
                    Ok(out) => out.trim().to_owned(),
                    Err(error) => format!("Rejected: {error}"),
                };
                return self.update(AdvancedMsg::Load, cli, map);
            }
            AdvancedMsg::Validate | AdvancedMsg::Apply => {
                let path = match stage(cli, &self.buffer) {
                    Ok(path) => path,
                    Err(error) => {
                        self.output = error.to_owned();
                        return Task::none();
                    }
                };
                let mut args = owned(&["collection", "import", &path]);
                if matches!(msg, AdvancedMsg::Validate) {
                    args.push("--dry-run".into());
                }
                args
            }
            AdvancedMsg::Rollback => owned(&["collection", "rollback"]),
            AdvancedMsg::Toggle(id, on) => {
                owned(&["collection", if on { "enable" } else { "disable" }, &id])
            }
            AdvancedMsg::Move(id, position) => {
                owned(&["collection", "move", &id, &position.to_string()])
            }
            AdvancedMsg::Explain => owned(&["collection", "explain", self.link.trim()]),
        };
        let cli = cli.clone();
        Task::perform(async move { cli.rules(&args).await }, move |r| {
            map(AdvancedMsg::Done(r))
        })
    }

    pub(crate) fn view<M: Clone + 'static>(
        &self,
        map: impl Fn(AdvancedMsg) -> M + Copy + 'static,
    ) -> Element<'_, M> {
        let mut list = column![].spacing(4);
        for rule in &self.rows {
            let id = rule.id.clone();
            let up = rule.position.saturating_sub(1).max(1);
            list = list.push(
                row![
                    text(format!(
                        "{} #{} {} [{}] {}",
                        rule.kind,
                        rule.position,
                        rule.name,
                        if rule.any { "any" } else { "all" },
                        if rule.enabled { "" } else { "(disabled)" }
                    ))
                    .width(Fill),
                    button(if rule.enabled { "Disable" } else { "Enable" })
                        .on_press(map(AdvancedMsg::Toggle(id.clone(), !rule.enabled))),
                    button("Up").on_press(map(AdvancedMsg::Move(id.clone(), up))),
                    button("Down").on_press(map(AdvancedMsg::Move(id, rule.position + 1))),
                ]
                .spacing(6),
            );
        }
        column![
            row![
                button("Reload").on_press(map(AdvancedMsg::Load)),
                button("Export to editor").on_press(map(AdvancedMsg::Export)),
                button("Undo last change").on_press(map(AdvancedMsg::Rollback)),
            ]
            .spacing(6),
            text_input("Ordered rule document (schema 2 JSON)", &self.buffer)
                .on_input(move |v| map(AdvancedMsg::Buffer(v))),
            row![
                button("Validate and preview").on_press(map(AdvancedMsg::Validate)),
                button("Apply").on_press(map(AdvancedMsg::Apply)),
                text_input("Link ID", &self.link).on_input(move |v| map(AdvancedMsg::Link(v))),
                button("Explain").on_press(map(AdvancedMsg::Explain)),
            ]
            .spacing(6),
            scrollable(list).height(Fill),
            scrollable(text(self.output.as_str()).size(13)).height(160),
        ]
        .spacing(8)
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_rows_keep_order_state_and_mode() {
        let rows = parse_rows("Deny 1 b enabled all Second rule\nPackagizer 1 p disabled any P\n");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "Second rule");
        assert!(rows[0].enabled && !rows[0].any);
        assert!(!rows[1].enabled && rows[1].any);
    }

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn advanced_panel_validates_applies_toggles_and_rolls_back_via_cli() {
        let dir = tempfile::tempdir().unwrap();
        let cli = Cli::for_test(dir.path());
        std::fs::create_dir_all(&cli.state).unwrap();
        let doc = r#"{"schema_version":2,"deny_filters":[{"id":"t","name":"Thumbs","enabled":true,
            "conditions":{"match_any":true,"filename":{"op":"contains","pattern":"thumb"}}}]}"#;
        let staged = stage(&cli, doc).unwrap();
        let run = |args: Vec<String>| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(cli.rules(&args))
        };
        let dry = run(owned(&["collection", "import", &staged, "--dry-run"])).unwrap();
        assert!(dry.contains("+ Deny t Thumbs"), "{dry}");
        run(owned(&["collection", "import", &staged])).unwrap();
        run(owned(&["collection", "disable", "t"])).unwrap();
        let rows = parse_rows(&run(owned(&["collection", "rules"])).unwrap());
        assert!(!rows[0].enabled && rows[0].any);
        run(owned(&["collection", "rollback"])).unwrap();
        let rows = parse_rows(&run(owned(&["collection", "rules"])).unwrap());
        assert!(rows[0].enabled);
        assert!(run(owned(&["collection", "import", "/nonexistent.json"])).is_err());
    }
}
