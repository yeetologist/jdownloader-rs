use crate::{App, Message, cli::Cli, model::label, style::BOLD};
use iced::{
    Alignment::Center,
    Element, Fill, Task,
    widget::{button, column, container, row, scrollable, text, text_input},
};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Deserialize)]
pub struct MirrorMember {
    pub job: u64,
    pub host: String,
    pub url: String,
    pub state: String,
    pub user_priority: i32,
    pub preferred: bool,
    pub attempts: u32,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MirrorGroup {
    pub id: u64,
    pub target_output: String,
    pub origin: String,
    pub reason: String,
    pub verified_size: Option<u64>,
    pub hash: Option<String>,
    pub winner: Option<u64>,
    pub members: Vec<MirrorMember>,
}

impl MirrorGroup {
    #[must_use]
    pub fn current_source_label(&self) -> String {
        if let Some(active) = self.members.iter().find(|m| m.state == "Active") {
            return format!("Active: #{} ({})", active.job, active.host);
        }
        if let Some(win) = self.winner {
            if let Some(m) = self.members.iter().find(|m| m.job == win) {
                return format!("Completed via #{} ({})", m.job, m.host);
            }
            return format!("Completed via #{win}");
        }
        if let Some(pref) = self.members.iter().find(|m| m.preferred) {
            return format!("Selected: #{} ({})", pref.job, pref.host);
        }
        self.members
            .iter()
            .filter(|m| m.state == "Queued" || m.state == "MirrorLoading")
            .max_by_key(|m| m.user_priority)
            .map_or_else(
                || "No ready source".to_owned(),
                |m| format!("Next: #{} ({})", m.job, m.host),
            )
    }

    #[must_use]
    pub fn proof_label(&self) -> String {
        let basis = match self.reason.as_str() {
            "verified_digest" => "Verified digest",
            "provider_mirror_id" => "Provider mirror ID",
            "manual" => "Explicit manual group",
            other => other,
        };
        let mut parts = vec![format!("{basis} ({})", self.origin)];
        if let Some(size) = self.verified_size {
            parts.push(format!("{size} B"));
        }
        if let Some(hash) = &self.hash {
            let short: String = hash.chars().take(20).collect();
            parts.push(format!("{short}..."));
        }
        parts.join(" | ")
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct MirrorHistoryItem {
    pub sequence: u64,
    pub group_id: u64,
    pub job_id: u64,
    pub event: String,
    pub detail: Option<String>,
    pub recorded_at: u64,
}

#[derive(Clone, Debug, Default)]
pub struct MirrorSnapshot {
    pub groups: Vec<MirrorGroup>,
    pub history: Vec<MirrorHistoryItem>,
}

#[derive(Clone, Debug, Default)]
pub struct AddDraft {
    pub url: String,
    pub output: String,
    pub sha256: String,
    pub mirror_id: String,
    pub size: String,
    pub priority: String,
    pub manual_group: String,
}

impl AddDraft {
    pub fn to_cli_args(&self) -> Result<Vec<String>, String> {
        let url = self.url.trim();
        let output = self.output.trim();
        if url.is_empty() || output.is_empty() {
            return Err("Source URL and target output path are required".to_owned());
        }
        let sha = self.sha256.trim();
        let mid = self.mirror_id.trim();
        let mgrp = self.manual_group.trim();
        if sha.is_empty() && mid.is_empty() && mgrp.is_empty() {
            return Err(
                "Provide a verified SHA-256 digest, authoritative mirror ID, or explicit manual group ID"
                    .to_owned(),
            );
        }
        let mut args = vec![
            "mirror".to_owned(),
            "add".to_owned(),
            url.to_owned(),
            "--output".to_owned(),
            output.to_owned(),
        ];
        if !sha.is_empty() {
            args.push("--sha256".to_owned());
            args.push(sha.to_owned());
        }
        if !mid.is_empty() {
            args.push("--mirror-id".to_owned());
            args.push(mid.to_owned());
        }
        let size = self.size.trim();
        if !size.is_empty() {
            args.push("--size".to_owned());
            args.push(size.to_owned());
        }
        let prio = self.priority.trim();
        if !prio.is_empty() {
            args.push("--priority".to_owned());
            args.push(prio.to_owned());
        }
        if !mgrp.is_empty() {
            args.push("--manual-group".to_owned());
            args.push(mgrp.to_owned());
        }
        Ok(args)
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    Refresh,
    Loaded(Result<MirrorSnapshot, String>),
    CommandDone(Result<String, String>),
    UrlChanged(String),
    OutputChanged(String),
    Sha256Changed(String),
    MirrorIdChanged(String),
    SizeChanged(String),
    PriorityChanged(String),
    ManualGroupChanged(String),
    AddSubmit,
    Prefer(u64, u64),
    SetPriority(u64, i32),
    Control(u64, &'static str),
    GroupJobDraft(u64, String),
    GroupJobSubmit(u64),
    UngroupOutputDraft(u64, String),
    UngroupSubmit(u64),
}

#[derive(Default)]
pub struct MirrorsState {
    pub groups: Vec<MirrorGroup>,
    pub history: Vec<MirrorHistoryItem>,
    pub draft: AddDraft,
    pub group_job_inputs: BTreeMap<u64, String>,
    pub ungroup_outputs: BTreeMap<u64, String>,
    pub status: Option<String>,
    pub error: Option<String>,
}

async fn load_mirrors(cli: Cli) -> Result<MirrorSnapshot, String> {
    let list_raw = cli
        .run_raw(&["mirror".to_owned(), "list".to_owned(), "--json".to_owned()])
        .await?;
    let hist_raw = cli
        .run_raw(&[
            "mirror".to_owned(),
            "history".to_owned(),
            "--json".to_owned(),
        ])
        .await?;
    Ok(MirrorSnapshot {
        groups: serde_json::from_str(&list_raw).map_err(|e| e.to_string())?,
        history: serde_json::from_str(&hist_raw).map_err(|e| e.to_string())?,
    })
}

impl App {
    pub fn load_mirrors(&self) -> Task<Message> {
        let cli = self.cli.clone();
        Task::perform(load_mirrors(cli), |res| Message::Mirrors(Msg::Loaded(res)))
    }

    fn run_mirror_cmd(&self, args: Vec<String>) -> Task<Message> {
        let cli = self.cli.clone();
        Task::perform(async move { cli.run_raw(&args).await }, |res| {
            Message::Mirrors(Msg::CommandDone(res))
        })
    }

    pub fn update_mirrors(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::Refresh => self.load_mirrors(),
            Msg::Loaded(Ok(snap)) => {
                self.mirrors.groups = snap.groups;
                self.mirrors.history = snap.history;
                self.mirrors.error = None;
                Task::none()
            }
            Msg::Loaded(Err(err)) => {
                self.mirrors.error = Some(err);
                Task::none()
            }
            Msg::CommandDone(result) => {
                match result {
                    Ok(out) => {
                        self.mirrors.error = None;
                        self.mirrors.status = Some(out.trim().to_owned());
                    }
                    Err(err) => self.mirrors.error = Some(err),
                }
                Task::batch([self.load_mirrors(), self.refresh()])
            }
            other => self.update_mirror_actions(other),
        }
    }

    fn update_mirror_actions(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::UrlChanged(v) => self.mirrors.draft.url = v,
            Msg::OutputChanged(v) => self.mirrors.draft.output = v,
            Msg::Sha256Changed(v) => self.mirrors.draft.sha256 = v,
            Msg::MirrorIdChanged(v) => self.mirrors.draft.mirror_id = v,
            Msg::SizeChanged(v) => self.mirrors.draft.size = v,
            Msg::PriorityChanged(v) => self.mirrors.draft.priority = v,
            Msg::ManualGroupChanged(v) => self.mirrors.draft.manual_group = v,
            Msg::AddSubmit => match self.mirrors.draft.to_cli_args() {
                Ok(args) => {
                    self.mirrors.draft.url.clear();
                    return self.run_mirror_cmd(args);
                }
                Err(err) => self.mirrors.error = Some(err),
            },
            Msg::Prefer(group_id, job_id) => {
                return self.run_mirror_cmd(vec![
                    "mirror".to_owned(),
                    "prefer".to_owned(),
                    group_id.to_string(),
                    job_id.to_string(),
                ]);
            }
            Msg::SetPriority(job_id, prio) => {
                return self.run_mirror_cmd(vec![
                    "mirror".to_owned(),
                    "priority".to_owned(),
                    job_id.to_string(),
                    prio.to_string(),
                ]);
            }
            Msg::Control(job_id, verb) => {
                return self.run_mirror_cmd(vec![
                    "mirror".to_owned(),
                    verb.to_owned(),
                    job_id.to_string(),
                ]);
            }
            Msg::GroupJobDraft(group_id, val) => {
                self.mirrors.group_job_inputs.insert(group_id, val);
            }
            Msg::GroupJobSubmit(group_id) => {
                let job = self
                    .mirrors
                    .group_job_inputs
                    .remove(&group_id)
                    .map(|s| s.trim().to_owned())
                    .unwrap_or_default();
                if job.is_empty() {
                    self.mirrors.error = Some("Enter a job ID to group".to_owned());
                } else {
                    return self.run_mirror_cmd(vec![
                        "mirror".to_owned(),
                        "group".to_owned(),
                        group_id.to_string(),
                        job,
                    ]);
                }
            }
            Msg::UngroupOutputDraft(job_id, val) => {
                self.mirrors.ungroup_outputs.insert(job_id, val);
            }
            Msg::UngroupSubmit(job_id) => {
                let out = self
                    .mirrors
                    .ungroup_outputs
                    .remove(&job_id)
                    .map(|s| s.trim().to_owned())
                    .unwrap_or_default();
                if out.is_empty() {
                    self.mirrors.error =
                        Some("Enter a dedicated output path before ungrouping".to_owned());
                } else {
                    return self.run_mirror_cmd(vec![
                        "mirror".to_owned(),
                        "ungroup".to_owned(),
                        job_id.to_string(),
                        "--output".to_owned(),
                        out,
                    ]);
                }
            }
            _ => {}
        }
        Task::none()
    }

    pub fn mirrors_tab(&self) -> Element<'_, Message> {
        let mut content = column![
            row![
                text("Mirrors").size(18).font(BOLD),
                text("Equivalent sources grouped as one logical download. Fallback requires verified digest, authoritative mirror ID, or explicit manual group; unverified partials are never reused.")
                    .size(12)
                    .style(text::secondary),
                button(text("Refresh").size(12).font(BOLD))
                    .padding([6, 12])
                    .style(button::secondary)
                    .on_press(Message::Mirrors(Msg::Refresh)),
            ]
            .spacing(12)
            .align_y(Center),
        ]
        .spacing(10);

        if let Some(err) = &self.mirrors.error {
            content = content.push(
                container(text(err.as_str()).size(13).font(BOLD))
                    .style(container::danger)
                    .padding([6, 10])
                    .width(Fill),
            );
        }
        if let Some(status) = &self.mirrors.status {
            content = content.push(
                container(text(status.as_str()).size(12))
                    .style(container::bordered_box)
                    .padding([6, 10])
                    .width(Fill),
            );
        }

        content = content.push(add_form(&self.mirrors.draft).map(Message::Mirrors));

        if self.mirrors.groups.is_empty() {
            content = content.push(
                text("No mirror groups yet. Add equivalent sources with a verified SHA-256 digest, mirror ID, or manual group ID.")
                    .size(13)
                    .style(text::secondary),
            );
        }
        for group in &self.mirrors.groups {
            content = content.push(
                group_card(
                    group,
                    self.mirrors
                        .group_job_inputs
                        .get(&group.id)
                        .map_or("", String::as_str),
                    &self.mirrors.ungroup_outputs,
                )
                .map(Message::Mirrors),
            );
        }

        content = content.push(history_section(&self.mirrors.history));

        scrollable(content).height(Fill).width(Fill).into()
    }
}

fn add_form(draft: &AddDraft) -> Element<'_, Msg> {
    container(
        column![
            text("Add verified mirror source").size(15).font(BOLD),
            row![
                text_input("Source URL", &draft.url)
                    .on_input(Msg::UrlChanged)
                    .width(300),
                text_input("Target output path", &draft.output)
                    .on_input(Msg::OutputChanged)
                    .width(260),
                button(text("Add mirror source").size(13).font(BOLD))
                    .padding([6, 12])
                    .on_press(Msg::AddSubmit),
            ]
            .spacing(8)
            .align_y(Center),
            row![
                text_input("SHA-256 hex (proof)", &draft.sha256)
                    .on_input(Msg::Sha256Changed)
                    .width(260),
                text_input("Mirror ID (optional)", &draft.mirror_id)
                    .on_input(Msg::MirrorIdChanged)
                    .width(160),
                text_input("Size bytes", &draft.size)
                    .on_input(Msg::SizeChanged)
                    .width(110),
                text_input("Priority", &draft.priority)
                    .on_input(Msg::PriorityChanged)
                    .width(80),
                text_input("Manual group ID", &draft.manual_group)
                    .on_input(Msg::ManualGroupChanged)
                    .width(130),
            ]
            .spacing(8)
            .align_y(Center),
        ]
        .spacing(8),
    )
    .style(container::bordered_box)
    .padding(12)
    .width(Fill)
    .into()
}

fn group_card<'a>(
    group: &'a MirrorGroup,
    join_input: &'a str,
    ungroup_outputs: &'a BTreeMap<u64, String>,
) -> Element<'a, Msg> {
    let gid = group.id;
    let mut body = column![
        row![
            text(format!("Group #{} — {}", group.id, group.target_output))
                .size(14)
                .font(BOLD),
            text(group.current_source_label()).size(12).font(BOLD),
        ]
        .spacing(12)
        .align_y(Center),
        text(format!(
            "Equivalence: {} | Sources: {}",
            group.proof_label(),
            group.members.len()
        ))
        .size(12)
        .style(text::secondary),
    ]
    .spacing(6);

    for member in &group.members {
        let ungroup_val = ungroup_outputs.get(&member.job).map_or("", String::as_str);
        body = body.push(member_row(gid, member, ungroup_val));
    }

    body = body.push(
        row![
            text_input("Manual group existing job ID", join_input)
                .on_input(move |v| Msg::GroupJobDraft(gid, v))
                .width(200),
            button(text("Add job to group").size(12))
                .padding([4, 10])
                .style(button::subtle)
                .on_press(Msg::GroupJobSubmit(gid)),
        ]
        .spacing(8)
        .align_y(Center),
    );

    container(body)
        .style(container::bordered_box)
        .padding(10)
        .width(Fill)
        .into()
}

fn member_row<'a>(gid: u64, member: &'a MirrorMember, ungroup_val: &'a str) -> Element<'a, Msg> {
    let jid = member.job;
    let pref_tag = if member.preferred { " [Preferred]" } else { "" };
    let err_tag = member
        .last_error
        .as_deref()
        .map_or_else(String::new, |e| format!(" | {e}"));
    let (pause_verb, pause_label) = if member.state == "Paused" {
        ("resume", "Resume")
    } else {
        ("pause", "Pause")
    };
    container(
        column![
            text(format!(
                "#{} {} [{}]{pref_tag} prio={} attempts={}{err_tag}",
                member.job, member.host, member.state, member.user_priority, member.attempts
            ))
            .size(12)
            .font(BOLD),
            text(label(&member.url)).size(11).style(text::secondary),
            row![
                button(text("Prefer").size(11))
                    .padding([3, 8])
                    .style(button::primary)
                    .on_press(Msg::Prefer(gid, jid)),
                button(text("Prio −").size(11))
                    .padding([3, 8])
                    .style(button::subtle)
                    .on_press(Msg::SetPriority(
                        jid,
                        member.user_priority.saturating_sub(1)
                    )),
                button(text("Prio +").size(11))
                    .padding([3, 8])
                    .style(button::subtle)
                    .on_press(Msg::SetPriority(
                        jid,
                        member.user_priority.saturating_add(1)
                    )),
                button(text(pause_label).size(11))
                    .padding([3, 8])
                    .style(button::secondary)
                    .on_press(Msg::Control(jid, pause_verb)),
                button(text("Cancel").size(11))
                    .padding([3, 8])
                    .style(button::danger)
                    .on_press(Msg::Control(jid, "cancel")),
                text_input("Ungroup output path", ungroup_val)
                    .on_input(move |v| Msg::UngroupOutputDraft(jid, v))
                    .width(180),
                button(text("Ungroup").size(11))
                    .padding([3, 8])
                    .style(button::subtle)
                    .on_press(Msg::UngroupSubmit(jid)),
            ]
            .spacing(6)
            .align_y(Center),
        ]
        .spacing(4),
    )
    .style(container::bordered_box)
    .padding(8)
    .width(Fill)
    .into()
}

fn history_section(history: &[MirrorHistoryItem]) -> Element<'_, Message> {
    let mut col = column![
        text("Mirror fallback & selection history")
            .size(14)
            .font(BOLD)
    ]
    .spacing(6);
    if history.is_empty() {
        col = col.push(
            text("No mirror fallback events recorded yet.")
                .size(12)
                .style(text::secondary),
        );
    }
    for entry in history.iter().rev().take(40) {
        let detail = entry.detail.as_deref().unwrap_or("-");
        col = col.push(
            container(
                text(format!(
                    "#{} group={} job={} [{}] {detail} (ts={})",
                    entry.sequence, entry.group_id, entry.job_id, entry.event, entry.recorded_at
                ))
                .size(12),
            )
            .style(container::bordered_box)
            .padding(6)
            .width(Fill),
        );
    }
    col.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_draft_requires_proof_or_manual_group() {
        let mut draft = AddDraft {
            url: "http://127.0.0.1:9/a.bin".to_owned(),
            output: "/tmp/a.bin".to_owned(),
            ..AddDraft::default()
        };
        assert!(draft.to_cli_args().is_err());

        draft.sha256 = "a".repeat(64);
        let args = draft.to_cli_args().unwrap();
        assert!(args.contains(&"--sha256".to_owned()));
        assert!(args.contains(&"--output".to_owned()));
    }

    #[test]
    fn group_current_source_prefers_active_then_winner_then_preferred() {
        let group = MirrorGroup {
            id: 1,
            target_output: "/tmp/file.bin".to_owned(),
            origin: "automatic".to_owned(),
            reason: "verified_digest".to_owned(),
            verified_size: Some(1024),
            hash: Some("sha256:abcd".to_owned()),
            winner: None,
            members: vec![
                MirrorMember {
                    job: 1,
                    host: "a.example".to_owned(),
                    url: "http://a.example/file.bin".to_owned(),
                    state: "Queued".to_owned(),
                    user_priority: 1,
                    preferred: false,
                    attempts: 0,
                    last_error: None,
                },
                MirrorMember {
                    job: 2,
                    host: "b.example".to_owned(),
                    url: "http://b.example/file.bin".to_owned(),
                    state: "Active".to_owned(),
                    user_priority: 0,
                    preferred: true,
                    attempts: 1,
                    last_error: None,
                },
            ],
        };
        assert_eq!(group.current_source_label(), "Active: #2 (b.example)");
        assert!(group.proof_label().contains("Verified digest"));
    }

    fn spawn_outage_server(
        payload: &'static [u8],
    ) -> (
        u16,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        std::thread::JoinHandle<()>,
    ) {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            sync::{
                Arc,
                atomic::{AtomicBool, Ordering},
            },
            thread,
            time::Duration,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let mut buf = [0_u8; 2048];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let resp = if req.contains("GET /outage.bin") {
                            b"HTTP/1.1 503 Service Unavailable
Content-Length: 0
Connection: close

"
                            .to_vec()
                        } else {
                            let mut r = format!(
                                "HTTP/1.1 200 OK
Content-Length: {}
Connection: close

",
                                payload.len()
                            )
                            .into_bytes();
                            r.extend_from_slice(payload);
                            r
                        };
                        let _ = stream.write_all(&resp);
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        (port, stop, handle)
    }

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn desktop_mirrors_group_priority_fallback_outage_and_active_controls_end_to_end() {
        use std::{fs, sync::atomic::Ordering};

        const PAYLOAD: &[u8] = b"verified-mirror-payload-desktop-e2e-0123456789";
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let out_file = dir.path().join("published.bin");
        fs::create_dir_all(&state).unwrap();

        let (port, stop, server) = spawn_outage_server(PAYLOAD);
        let cli = Cli::with_program(
            std::path::PathBuf::from(std::env::var_os("JD_DESKTOP_TEST_CLI").unwrap())
                .canonicalize()
                .unwrap(),
            state,
        );
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        runtime.block_on(async {
            for (leaf, prio) in [("outage.bin", "10"), ("healthy.bin", "5")] {
                let args = AddDraft {
                    url: format!("http://127.0.0.1:{port}/{leaf}"),
                    output: out_file.display().to_string(),
                    mirror_id: "mirror-e2e-1".to_owned(),
                    size: PAYLOAD.len().to_string(),
                    priority: prio.to_owned(),
                    ..AddDraft::default()
                }
                .to_cli_args()
                .unwrap();
                cli.run_raw(&args).await.unwrap();
            }

            let snap = load_mirrors(cli.clone()).await.unwrap();
            assert_eq!(snap.groups.len(), 1);
            assert_eq!(snap.groups[0].members.len(), 2);
            assert_eq!(snap.groups[0].reason, "provider_mirror_id");

            cli.run_raw(&[
                "mirror".to_owned(),
                "prefer".to_owned(),
                "1".to_owned(),
                "1".to_owned(),
            ])
            .await
            .unwrap();

            let (mut app, _) = App::boot(cli.clone());
            app.model.running = true;
            let _ = app.update_mirrors(Msg::SetPriority(2, 7));

            cli.run_raw(&["start".to_owned()]).await.unwrap();
            assert_eq!(fs::read(&out_file).unwrap(), PAYLOAD);

            let done = load_mirrors(cli.clone()).await.unwrap();
            assert_eq!(done.groups[0].winner, Some(2));
            assert!(done.groups[0].current_source_label().contains("#2"));
            assert!(!done.history.is_empty());
        });

        stop.store(true, Ordering::Relaxed);
        let _ = server.join();
    }
}
