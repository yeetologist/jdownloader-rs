use crate::{
    App, Message,
    model::{Command, Model, Tab, Work},
    style::{self, BOLD},
};
use iced::{
    Alignment::Center,
    Element, Fill, Shrink, Theme, border, padding,
    widget::{Button, Space, button, column, container, responsive, row, text},
};

impl App {
    fn with_attention<'a>(
        &'a self,
        downloads_only: bool,
        inner: Element<'a, Message>,
    ) -> Element<'a, Message> {
        if let Some(strip) = self.attention_strip(downloads_only) {
            column![strip, inner].spacing(8).into()
        } else {
            inner
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let m = &self.model;
        let mut tabs_row = row![
            tab(m, Tab::Downloads, "Downloads", m.data.jobs.len()),
            tab(m, Tab::Links, "LinkGrabber", m.data.links.len()),
            tab(m, Tab::Packages, "Packages", m.data.packages.len()),
            button(text("Activity").size(15).font(BOLD))
                .padding([9, 14])
                .style(move |theme, status| style::tab(theme, status, m.tab == Tab::Activity))
                .on_press(Message::Select(Tab::Activity)),
            button(text("Logs").size(15).font(BOLD))
                .padding([9, 14])
                .style(move |theme, status| style::tab(theme, status, m.tab == Tab::Logs))
                .on_press(Message::Select(Tab::Logs)),
            button(text("Extraction").size(15).font(BOLD))
                .padding([9, 14])
                .style(move |theme, status| style::tab(theme, status, m.tab == Tab::Extraction))
                .on_press(Message::Select(Tab::Extraction)),
            button(text("Automation").size(15).font(BOLD))
                .padding([9, 14])
                .style(move |theme, status| style::tab(theme, status, m.tab == Tab::Automation))
                .on_press(Message::Select(Tab::Automation)),
            tab(m, Tab::Mirrors, "Mirrors", self.mirrors.groups.len()),
            button(text("Settings").size(15).font(BOLD))
                .padding([9, 14])
                .style(move |theme, status| style::tab(theme, status, m.tab == Tab::Settings))
                .on_press(Message::Select(Tab::Settings)),
        ]
        .spacing(6)
        .align_y(Center);
        if let Some(badge) = self.attention_badge() {
            tabs_row = tabs_row.push(badge);
        }
        let tabs = tabs_row.wrap();
        let body = match m.tab {
            Tab::Downloads => self.with_attention(true, panel(self.downloads())),
            Tab::Links => self.with_attention(false, crate::inbox::layer::own(self.inbox())),
            Tab::Packages => self.packages(),
            Tab::Settings => iced::widget::scrollable(
                column![
                    self.integration(),
                    self.settings(),
                    self.insights_profiles_panel(),
                    self.media_tools_panel(),
                    self.legacy_panel()
                ]
                .spacing(16),
            )
            .into(),
            Tab::Activity => column![
                container(self.activity()).height(iced::Length::FillPortion(1)),
                container(self.insights_history_panel()).height(iced::Length::FillPortion(2)),
            ]
            .spacing(12)
            .into(),
            Tab::Logs => self.insights_diagnostics_screen(),
            Tab::Extraction => panel(self.extraction()),
            Tab::Automation => panel(self.automation_tab()),
            Tab::Mirrors => panel(self.mirrors_tab()),
        };
        let mut layout = column![
            self.header(m),
            container(tabs).padding(padding::horizontal(20).top(12)),
            container(body).height(Fill).width(Fill).padding([16, 20]),
        ];
        if let Some(error) = m.error {
            layout = layout.push(
                container(text(error.to_string()).size(15).font(BOLD))
                    .style(container::danger)
                    .padding([10, 20])
                    .width(Fill),
            );
        }
        if let Some(prompt) = self.cyberfile_prompt() {
            layout = layout.push(prompt);
        }
        if let Some(notice) = self.shell_notice() {
            layout = layout.push(
                container(text(notice).size(14))
                    .style(container::bordered_box)
                    .padding([8, 20])
                    .width(Fill),
            );
        }
        let totals = metrics(m);
        layout
            .push(responsive(move |size| footer(m, &totals, size.width < 1040.)).height(Shrink))
            .into()
    }
}

fn panel(content: Element<'_, Message>) -> Element<'_, Message> {
    iced::widget::stack![content]
        .push_under(Space::new())
        .clip(true)
        .into()
}

fn brand() -> Element<'static, Message> {
    let bars = row(style::BARS.into_iter().map(|(top, height)| {
        container(
            container(Space::new().width(4).height(f32::from(height))).style(|theme: &Theme| {
                container::background(theme.extended_palette().primary.base.text)
            }),
        )
        .padding(padding::top(f32::from(top)))
        .into()
    }))
    .spacing(2);
    container(bars)
        .width(40)
        .height(40)
        .padding(padding::left(6))
        .style(|theme: &Theme| {
            container::background(theme.palette().primary).border(border::rounded(10))
        })
        .into()
}

impl App {
    fn header(&self, m: &Model) -> Element<'static, Message> {
        let (media_label, media_ok) = self.media.tool_summary();
        let clip_btn = button(
            text(self.inbox.clipboard_status_label())
                .size(13)
                .font(BOLD),
        )
        .padding([8, 12])
        .style(button::subtle)
        .on_press(Message::Select(Tab::Links));
        let media_btn = button(text(media_label).size(13).font(BOLD))
            .padding([8, 12])
            .style(if media_ok {
                button::subtle
            } else {
                button::danger
            })
            .on_press(Message::Select(Tab::Settings));
        container(
            row![
                brand(),
                text("JDownloader").size(23).font(BOLD).width(Fill),
                clip_btn,
                media_btn,
                button(text("Refresh").size(15).font(BOLD))
                    .padding([10, 16])
                    .style(|theme, status| style::action(theme, status, false))
                    .on_press_maybe(m.idle().then_some(Message::Refresh)),
                button(text("Start queue").size(15).font(BOLD))
                    .padding([10, 18])
                    .style(|theme, status| style::action(theme, status, true))
                    .on_press_maybe(
                        m.enabled(Command::Start)
                            .then_some(Message::Run(Command::Start))
                    ),
            ]
            .spacing(12)
            .align_y(Center),
        )
        .padding([16, 20])
        .style(style::surface)
        .into()
    }
}

#[derive(Default)]
struct Metrics {
    active: usize,
    queued: usize,
    completed: usize,
    speed: u64,
}

fn metrics(m: &Model) -> Metrics {
    let mut totals = Metrics::default();
    for job in m.data.jobs.values() {
        match job.state.as_str() {
            "Running" => {
                totals.active += 1;
                if m.running && m.error.is_none() {
                    let speed = job
                        .detail
                        .split_once(" bytes (")
                        .and_then(|(_, detail)| detail.split_once(" B/s,"))
                        .and_then(|(rate, _)| rate.parse().ok());
                    totals.speed = totals.speed.saturating_add(speed.unwrap_or_default());
                }
            }
            "Queued" => totals.queued += 1,
            "Completed" => totals.completed += 1,
            _ => (),
        }
    }
    totals
}

fn rate(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B/s");
    }
    let mut divisor = 1024;
    let mut unit = "KiB";
    for next in ["MiB", "GiB", "TiB", "PiB", "EiB"] {
        if bytes / divisor < 1024 {
            break;
        }
        divisor *= 1024;
        unit = next;
    }
    format!(
        "{}.{} {unit}/s",
        bytes / divisor,
        (bytes % divisor) * 10 / divisor
    )
}

#[test]
fn rates_scale_at_binary_boundaries() {
    for (bytes, expected) in [
        (0, "0 B/s"),
        (1023, "1023 B/s"),
        (1024, "1.0 KiB/s"),
        (1536, "1.5 KiB/s"),
        (1 << 20, "1.0 MiB/s"),
        (1 << 30, "1.0 GiB/s"),
        (u64::MAX, "15.9 EiB/s"),
    ] {
        assert_eq!(rate(bytes), expected);
    }
}

#[test]
fn footer_counts_states_and_only_sums_current_running_rates() -> Result<(), crate::Error> {
    let mut model = Model {
        running: true,
        ..Model::default()
    };
    for line in [
        "1 Running 4/10 bytes (512 B/s, ETA 1s)",
        "2 Running 2/-- bytes (1024 B/s, ETA --)",
        "3 Completed 3/3 bytes (20 B/s, ETA 0s)",
        "4 Paused 1/2 bytes (50 B/s, ETA --)",
        "5 Queued 0/-- bytes (0 B/s, ETA --)",
        "6 Running 0/-- bytes (-- B/s, ETA --)",
    ] {
        let job = crate::Job::parse(line, true)?;
        model.data.jobs.insert(job.id, job);
    }
    let totals = metrics(&model);
    assert_eq!((totals.active, totals.queued, totals.completed), (3, 1, 1));
    assert_eq!(totals.speed, 1536);
    model.snapshot(Err(crate::Error::Snapshot));
    assert_eq!(metrics(&model).speed, 0);
    model.snapshot(Ok(vec![crate::Job::parse(
        "1 Running 5/10 bytes (18446744073709551615 B/s, ETA 1s)",
        true,
    )?]));
    assert_eq!(metrics(&model).speed, u64::MAX);
    model.running = false;
    assert_eq!(metrics(&model).speed, 0);
    Ok(())
}

fn footer(m: &Model, totals: &Metrics, compact: bool) -> Element<'static, Message> {
    let status = match m.work {
        Work::Loading => "Refreshing",
        Work::Sending => "Working",
        Work::Idle if m.running => "Running",
        Work::Idle => "Idle",
    };
    let live = m.running;
    let dot = container(Space::new().width(9).height(9)).style(move |theme: &Theme| {
        let colors = theme.extended_palette();
        container::background(if live {
            colors.success.base.color
        } else {
            colors.secondary.base.color
        })
        .border(border::rounded(5))
    });
    let metric = |count, label: &'static str| {
        row![
            text(count).size(14).font(BOLD),
            text(label).size(14).style(text::secondary),
        ]
        .align_y(Center)
        .spacing(5)
    };
    let summary = row![
        row![dot, text(status).size(14).font(BOLD)]
            .align_y(Center)
            .spacing(8),
        text(if compact { "" } else { m.notice })
            .size(14)
            .width(Fill),
        metric(totals.active, "active"),
        metric(totals.queued, "queued"),
        metric(totals.completed, "completed"),
        text(rate(totals.speed))
            .size(14)
            .font(BOLD)
            .style(text::primary),
    ]
    .spacing(if compact { 12 } else { 20 })
    .align_y(Center);
    let mut content = column![summary].spacing(6);
    if compact && !m.notice.is_empty() {
        content = content.push(text(m.notice).size(14));
    }
    container(content)
        .style(style::surface)
        .padding([12, 20])
        .into()
}

fn tab(m: &Model, tab: Tab, name: &'static str, count: usize) -> Button<'static, Message> {
    let selected = m.tab == tab;
    let count = if count > 999 {
        String::from("999+")
    } else {
        count.to_string()
    };
    let badge = container(text(count).size(13).font(BOLD))
        .padding([2, 8])
        .style(move |theme: &Theme| style::badge(theme, selected));
    button(
        row![text(name).size(15).font(BOLD), badge]
            .spacing(8)
            .align_y(Center),
    )
    .padding([9, 10])
    .on_press(Message::Select(tab))
    .style(move |theme, status| style::tab(theme, status, selected))
}

#[cfg(test)]
mod tests {
    use crate::{App, cli::Cli, insights::diagnostics::SubView, model::Tab};

    #[test]
    fn every_tab_and_diagnostics_view_builds_in_the_merged_app() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, _) = App::boot(Cli::isolated(dir.path()));
        for tab in [
            Tab::Downloads,
            Tab::Links,
            Tab::Packages,
            Tab::Settings,
            Tab::Activity,
            Tab::Logs,
            Tab::Extraction,
            Tab::Automation,
            Tab::Mirrors,
        ] {
            app.model.tab = tab;
            let _ = app.view();
        }
        app.model.tab = Tab::Logs;
        for view in [
            SubView::Troubleshoot,
            SubView::Disk,
            SubView::Conflicts,
            SubView::RawLog,
        ] {
            app.insights.diagnostics.subview = view;
            let _ = app.view();
        }
    }
}
