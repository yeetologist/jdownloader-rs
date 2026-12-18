use iced::{
    Alignment::Center,
    Element, Fill,
    widget::{button, checkbox, column, container, row, text},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const FILE: &str = "collection-prefs.json";
const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", content = "until_epoch_ms", rename_all = "snake_case")]
pub(crate) enum SuspendMode {
    #[default]
    Active,
    UntilEpochMs(u64),
    UntilRestart,
    Permanent,
}

impl SuspendMode {
    pub(crate) const fn minutes(now_ms: u64, mins: u64) -> Self {
        Self::UntilEpochMs(now_ms.saturating_add(mins.saturating_mul(60_000)))
    }

    pub(crate) const fn is_active(self, now_ms: u64) -> bool {
        match self {
            Self::Active => true,
            Self::UntilEpochMs(until) => now_ms >= until,
            Self::UntilRestart | Self::Permanent => false,
        }
    }

    pub(crate) const fn on_restart(self) -> Self {
        match self {
            Self::UntilRestart => Self::Active,
            other => other,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NetworkMode {
    #[default]
    Online,
    Offline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Prefs {
    version: u32,
    pub(crate) clipboard_enabled: bool,
    pub(crate) suspend: SuspendMode,
    pub(crate) network_mode: NetworkMode,
    pub(crate) notifications: bool,
    pub(crate) auto_confirm: bool,
    pub(crate) auto_confirm_secs: u16,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            version: VERSION,
            clipboard_enabled: false,
            suspend: SuspendMode::Active,
            network_mode: NetworkMode::Online,
            notifications: true,
            auto_confirm: false,
            auto_confirm_secs: 10,
        }
    }
}

impl Prefs {
    pub(crate) fn load(state_dir: &Path) -> Self {
        let Ok(bytes) = fs::read(state_dir.join(FILE)) else {
            return Self::default();
        };
        let Ok(mut prefs) = serde_json::from_slice::<Self>(&bytes) else {
            return Self::default();
        };
        if prefs.version != VERSION {
            return Self::default();
        }
        prefs.suspend = prefs.suspend.on_restart();
        prefs
    }

    pub(crate) fn save(&self, state_dir: &Path) -> Result<(), &'static str> {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .recursive(true)
            .create(state_dir)
            .map_err(|_| "Cannot create state directory")?;
        let bytes = serde_json::to_vec(&Self {
            version: VERSION,
            ..*self
        })
        .map_err(|_| "Cannot encode collection preferences")?;
        let mut file =
            tempfile::NamedTempFile::new_in(state_dir).map_err(|_| "Cannot write preferences")?;
        file.write_all(&bytes)
            .map_err(|_| "Cannot write preferences")?;
        file.as_file()
            .sync_all()
            .map_err(|_| "Cannot sync preferences")?;
        file.persist(state_dir.join(FILE))
            .map_err(|_| "Cannot persist preferences")?;
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Countdown {
    #[default]
    Idle,
    Counting {
        remaining_secs: u16,
        eligible_ids: Vec<u64>,
    },
    Cancelled,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ClipboardState {
    pub(crate) prefs: Prefs,
    pub(crate) restricted_fallback: bool,
    pub(crate) status_note: Option<String>,
    pub(crate) countdown: Countdown,
    pub(crate) seen: Option<u64>,
    pub(crate) primed: bool,
}

const MAX_CLIPBOARD_BYTES: usize = 1 << 20;

#[derive(Clone, Copy, Debug)]
pub(crate) enum ClipboardMsg {
    ToggleEnabled(bool),
    Suspend5m,
    Suspend30m,
    SuspendUntilRestart,
    SuspendPermanent,
    Resume,
    ToggleOffline(bool),
    ToggleNotifications(bool),
    ToggleAutoConfirm(bool),
    CountdownCancel,
    CountdownReview,
    CountdownAddNow,
}

impl ClipboardState {
    pub(crate) fn status_label(&self, now_ms: u64) -> &'static str {
        if self.restricted_fallback {
            return "Clipboard: Restricted (use manual Paste)";
        }
        if !self.prefs.clipboard_enabled {
            return "Clipboard: Off";
        }
        match self.prefs.suspend {
            SuspendMode::UntilEpochMs(until) if now_ms < until => "Clipboard: Suspended (timed)",
            SuspendMode::Active | SuspendMode::UntilEpochMs(_) => "Clipboard: Listening",
            SuspendMode::UntilRestart => "Clipboard: Suspended until restart",
            SuspendMode::Permanent => "Clipboard: Suspended permanently",
        }
    }

    pub(crate) fn tray_badge(&self, now_ms: u64) -> &'static str {
        if self.prefs.clipboard_enabled
            && self.prefs.suspend.is_active(now_ms)
            && !self.restricted_fallback
        {
            "CLIP:ON"
        } else {
            "CLIP:OFF"
        }
    }

    pub(crate) fn listening(&self, now_ms: u64) -> bool {
        self.prefs.clipboard_enabled
            && self.prefs.suspend.is_active(now_ms)
            && !self.restricted_fallback
    }

    pub(crate) fn counting(&self) -> bool {
        matches!(self.countdown, Countdown::Counting { .. })
    }

    pub(crate) fn accept(&mut self, text: &str, now_ms: u64) -> bool {
        use std::hash::{Hash, Hasher};
        if !self.listening(now_ms) || text.len() > MAX_CLIPBOARD_BYTES {
            return false;
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut hasher);
        let fingerprint = hasher.finish();
        if self.seen == Some(fingerprint) {
            return false;
        }
        self.seen = Some(fingerprint);
        if !self.primed {
            self.primed = true;
            return false;
        }
        text.contains("://")
    }

    pub(crate) fn tick(&mut self) -> Option<Vec<u64>> {
        let Countdown::Counting {
            remaining_secs,
            eligible_ids,
        } = &mut self.countdown
        else {
            return None;
        };
        *remaining_secs = remaining_secs.saturating_sub(1);
        if *remaining_secs > 0 {
            return None;
        }
        let ids = std::mem::take(eligible_ids);
        self.countdown = Countdown::Idle;
        Some(ids)
    }

    pub(crate) fn arm_countdown(&mut self, eligible_ids: Vec<u64>) {
        if !self.prefs.auto_confirm || eligible_ids.is_empty() {
            self.countdown = Countdown::Idle;
            return;
        }
        self.countdown = Countdown::Counting {
            remaining_secs: self.prefs.auto_confirm_secs.max(1),
            eligible_ids,
        };
    }

    pub(crate) fn handle(
        &mut self,
        msg: ClipboardMsg,
        state_dir: Option<&Path>,
        now_ms: u64,
    ) -> Option<Vec<u64>> {
        let mut persist = true;
        let mut promote_now = None;
        match msg {
            ClipboardMsg::ToggleEnabled(on) => {
                self.prefs.clipboard_enabled = on;
                if on {
                    self.prefs.suspend = SuspendMode::Active;
                }
            }
            ClipboardMsg::Suspend5m => self.prefs.suspend = SuspendMode::minutes(now_ms, 5),
            ClipboardMsg::Suspend30m => self.prefs.suspend = SuspendMode::minutes(now_ms, 30),
            ClipboardMsg::SuspendUntilRestart => self.prefs.suspend = SuspendMode::UntilRestart,
            ClipboardMsg::SuspendPermanent => self.prefs.suspend = SuspendMode::Permanent,
            ClipboardMsg::Resume => self.prefs.suspend = SuspendMode::Active,
            ClipboardMsg::ToggleOffline(off) => {
                self.prefs.network_mode = if off {
                    NetworkMode::Offline
                } else {
                    NetworkMode::Online
                };
            }
            ClipboardMsg::ToggleNotifications(on) => self.prefs.notifications = on,
            ClipboardMsg::ToggleAutoConfirm(on) => {
                self.prefs.auto_confirm = on;
                if !on {
                    self.countdown = Countdown::Idle;
                }
            }
            ClipboardMsg::CountdownCancel => {
                self.countdown = Countdown::Cancelled;
                persist = false;
            }
            ClipboardMsg::CountdownReview => {
                self.countdown = Countdown::Idle;
                persist = false;
            }
            ClipboardMsg::CountdownAddNow => {
                if let Countdown::Counting { eligible_ids, .. } =
                    std::mem::replace(&mut self.countdown, Countdown::Idle)
                {
                    promote_now = Some(eligible_ids);
                }
                persist = false;
            }
        }
        if persist && let Some(dir) = state_dir {
            self.status_note = self.prefs.save(dir).err().map(str::to_owned);
        }
        promote_now
    }

    pub(crate) fn notify_collected(&self, count: usize) -> bool {
        if !self.prefs.notifications || count == 0 {
            return false;
        }
        notify_rust::Notification::new()
            .summary("JDownloader LinkGrabber")
            .body(&format!("Collected {count} link(s) into LinkGrabber."))
            .show()
            .is_ok()
    }

    pub(crate) fn view<M: Clone + 'static>(
        &self,
        map: impl Fn(ClipboardMsg) -> M + Copy + 'static,
    ) -> Element<'_, M> {
        let now = now_epoch_ms();
        let mut panel = column![
            row![
                text(self.status_label(now)).size(15).width(Fill),
                text(self.tray_badge(now)).size(13)
            ]
            .align_y(Center),
            row![
                checkbox(self.prefs.clipboard_enabled)
                    .label("Monitor clipboard (opt-in)")
                    .on_toggle(move |v| map(ClipboardMsg::ToggleEnabled(v))),
                checkbox(self.prefs.network_mode == NetworkMode::Offline)
                    .label("Offline mode (no checks)")
                    .on_toggle(move |v| map(ClipboardMsg::ToggleOffline(v))),
                checkbox(self.prefs.notifications)
                    .label("Notifications")
                    .on_toggle(move |v| map(ClipboardMsg::ToggleNotifications(v))),
                checkbox(self.prefs.auto_confirm)
                    .label("Auto-confirm trusted items")
                    .on_toggle(move |v| map(ClipboardMsg::ToggleAutoConfirm(v))),
            ]
            .spacing(12)
            .align_y(Center),
            row![
                button("Suspend 5m")
                    .style(button::secondary)
                    .on_press(map(ClipboardMsg::Suspend5m)),
                button("Suspend 30m")
                    .style(button::secondary)
                    .on_press(map(ClipboardMsg::Suspend30m)),
                button("Until restart")
                    .style(button::secondary)
                    .on_press(map(ClipboardMsg::SuspendUntilRestart)),
                button("Permanent")
                    .style(button::secondary)
                    .on_press(map(ClipboardMsg::SuspendPermanent)),
                button("Resume")
                    .style(button::secondary)
                    .on_press(map(ClipboardMsg::Resume)),
            ]
            .spacing(8)
        ]
        .spacing(8);

        if let Countdown::Counting {
            remaining_secs,
            eligible_ids,
        } = &self.countdown
        {
            panel = panel.push(
                container(
                    row![
                        text(format!(
                            "Auto-confirming {} trusted item(s) in {remaining_secs}s",
                            eligible_ids.len()
                        ))
                        .width(Fill),
                        button("Add now")
                            .style(button::primary)
                            .on_press(map(ClipboardMsg::CountdownAddNow)),
                        button("Review")
                            .style(button::secondary)
                            .on_press(map(ClipboardMsg::CountdownReview)),
                        button("Cancel")
                            .style(button::danger)
                            .on_press(map(ClipboardMsg::CountdownCancel)),
                    ]
                    .spacing(8)
                    .align_y(Center),
                )
                .padding(8)
                .style(container::bordered_box),
            );
        }
        if let Some(note) = &self.status_note {
            panel = panel.push(text(note.as_str()).size(13));
        }
        container(panel)
            .width(Fill)
            .padding(10)
            .style(container::rounded_box)
            .into()
    }
}

pub(crate) fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn synthetic_clipboard_skips_startup_content_dedupes_and_counts_down() {
        let mut state = ClipboardState::default();
        assert!(!state.accept("https://example.test/a.bin", 1));
        state.prefs.clipboard_enabled = true;
        assert!(!state.accept("https://example.test/a.bin", 1));
        assert!(!state.accept("https://example.test/a.bin", 2));
        assert!(state.accept("https://example.test/b.bin https://example.test/c.bin", 3));
        assert!(!state.accept("https://example.test/b.bin https://example.test/c.bin", 4));
        assert!(!state.accept("plain words only", 5));
        state.prefs.suspend = SuspendMode::Permanent;
        assert!(!state.accept("https://example.test/d.bin", 6));
        state.prefs.suspend = SuspendMode::Active;
        state.restricted_fallback = true;
        assert!(!state.listening(7));
        state.restricted_fallback = false;
        assert!(!state.accept(&"x".repeat(MAX_CLIPBOARD_BYTES + 1), 8));

        state.prefs.auto_confirm = true;
        state.prefs.auto_confirm_secs = 2;
        state.arm_countdown(vec![4, 5]);
        assert!(state.counting());
        assert_eq!(state.tick(), None);
        assert_eq!(state.tick(), Some(vec![4, 5]));
        assert!(!state.counting());
        assert_eq!(state.tick(), None);
    }

    #[test]
    fn defaults_off_and_persists_suspend_across_restart() {
        let dir = tempdir().unwrap();
        let mut state = ClipboardState::default();
        assert!(!state.prefs.clipboard_enabled);
        assert!(!state.prefs.auto_confirm);
        assert_eq!(state.tray_badge(1000), "CLIP:OFF");

        state.handle(ClipboardMsg::ToggleEnabled(true), Some(dir.path()), 1000);
        assert_eq!(state.tray_badge(1000), "CLIP:ON");

        state.handle(ClipboardMsg::SuspendUntilRestart, Some(dir.path()), 2000);
        assert_eq!(state.tray_badge(2000), "CLIP:OFF");

        let reloaded = Prefs::load(dir.path());
        assert!(reloaded.clipboard_enabled);
        assert_eq!(reloaded.suspend, SuspendMode::Active);

        state.handle(ClipboardMsg::SuspendPermanent, Some(dir.path()), 3000);
        let reloaded_perm = Prefs::load(dir.path());
        assert_eq!(reloaded_perm.suspend, SuspendMode::Permanent);
    }

    #[test]
    fn auto_confirm_countdown_supports_add_now_review_and_cancel() {
        let mut state = ClipboardState::default();
        state.arm_countdown(vec![1, 2]);
        assert_eq!(state.countdown, Countdown::Idle);

        state.handle(ClipboardMsg::ToggleAutoConfirm(true), None, 0);
        state.arm_countdown(vec![1, 2]);
        assert_eq!(
            state.handle(ClipboardMsg::CountdownAddNow, None, 0),
            Some(vec![1, 2])
        );

        state.arm_countdown(vec![3]);
        state.handle(ClipboardMsg::CountdownCancel, None, 0);
        assert_eq!(state.countdown, Countdown::Cancelled);
    }
}
