use crate::{
    App, Message,
    model::{Action, Command, Job, Model, Tab, Work},
    style::{self, BOLD},
};
use iced::{
    Alignment::Center,
    Element, Fill, Theme, border, padding,
    widget::{
        Button, Space, button, column, container, progress_bar, row, scrollable, text, text_input,
    },
};

impl App {
    pub fn view(&self) -> Element<'_, Message> {
        let m = &self.model;
        let tabs = row![
            tab(m, Tab::Downloads, "Downloads", m.data.jobs.len()),
            tab(m, Tab::Links, "LinkGrabber", m.data.links.len()),
            tab(m, Tab::Packages, "Packages", m.data.packages.len()),
        ]
        .spacing(6)
        .align_y(Center)
        .padding(padding::horizontal(20).top(16));
        let body = match m.tab {
            Tab::Downloads => downloads(m),
            Tab::Links => inbox(m),
            Tab::Packages => packages(m),
        };
        let mut layout = column![
            header(m),
            tabs,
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
        layout.push(footer(m)).into()
    }
}

fn brand() -> Element<'static, Message> {
    let bars = row(style::BARS.into_iter().map(|(top, height)| {
        container(
            container(Space::new().width(4).height(u32::from(height))).style(|theme: &Theme| {
                container::background(theme.extended_palette().primary.base.text)
            }),
        )
        .padding(padding::top(u32::from(top)))
        .into()
    }))
    .spacing(2);
    container(bars)
        .width(40)
        .height(40)
        .padding(padding::left(6))
        .style(|theme| container::background(theme.palette().primary).border(border::rounded(10)))
        .into()
}

fn header(m: &Model) -> Element<'static, Message> {
    container(
        row![
            brand(),
            text("JDownloader").size(23).font(BOLD).width(Fill),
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

fn footer(m: &Model) -> Element<'static, Message> {
    let status = match m.work {
        Work::Loading => "Refreshing",
        Work::Sending => "Working",
        Work::Idle if m.running => "Running",
        Work::Idle => "Idle",
    };
    let live = m.running;
    let totals = metrics(m);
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
    container(
        row![
            row![dot, text(status).size(14).font(BOLD)]
                .align_y(Center)
                .spacing(8),
            text(m.notice).size(14).width(Fill),
            metric(totals.active, "active"),
            metric(totals.queued, "queued"),
            metric(totals.completed, "completed"),
            text(rate(totals.speed))
                .size(14)
                .font(BOLD)
                .style(text::primary),
        ]
        .spacing(20)
        .align_y(Center),
    )
    .style(style::surface)
    .padding([12, 20])
    .into()
}

fn tab(m: &Model, tab: Tab, name: &str, count: usize) -> Button<'static, Message> {
    let selected = m.tab == tab;
    let badge = container(text(count).size(13).font(BOLD))
        .padding([2, 8])
        .style(move |theme| style::badge(theme, selected));
    button(
        row![text(name.to_owned()).size(15).font(BOLD), badge]
            .spacing(10)
            .align_y(Center),
    )
    .padding([9, 14])
    .on_press(Message::Select(tab))
    .style(move |theme, status| style::tab(theme, status, selected))
}

fn run<'a>(m: &Model, name: &'static str, command: Command) -> Button<'a, Message> {
    button(name).on_press_maybe(m.enabled(command).then_some(Message::Run(command)))
}

fn downloads(m: &Model) -> Element<'_, Message> {
    if m.data.jobs.is_empty() {
        return container(
            column![
                text("No downloads yet").size(22),
                text("Collect links, then queue the files you want."),
                button("Open LinkGrabber").on_press(Message::Select(Tab::Links))
            ]
            .spacing(12)
            .align_x(Center),
        )
        .center(Fill)
        .into();
    }
    scrollable(
        column(m.data.jobs.values().map(|job| job_card(m, job)))
            .spacing(8)
            .padding([0, 12]),
    )
    .into()
}

fn job_card<'a>(m: &Model, job: &'a Job) -> Element<'a, Message> {
    let mut card = column![
        row![
            text(format!("#{}   {}", job.id, job.state)).size(18),
            text(&job.name).width(Fill)
        ]
        .spacing(18)
    ]
    .spacing(8);
    if let Some(value) = job.progress {
        card = card.push(progress_bar(0.0..=1000.0, f32::from(value)).girth(6));
    }
    let mut controls = row![text(&job.detail).size(14).width(Fill)]
        .spacing(6)
        .align_y(Center);
    for (action, name) in [
        (Action::Pause, "Pause"),
        (Action::Resume, "Resume"),
        (Action::Cancel, "Cancel"),
    ] {
        if job.allows(action) {
            controls = controls.push(run(m, name, Command::Control(job.id, action)).style(
                if action == Action::Cancel {
                    button::danger
                } else {
                    button::secondary
                },
            ));
        }
    }
    container(card.push(controls))
        .padding(14)
        .width(Fill)
        .style(container::rounded_box)
        .into()
}

fn inbox(m: &Model) -> Element<'_, Message> {
    let entry: Element<'_, Message> = if m.input.len() > 1024 || m.input.contains(['\r', '\n']) {
        row![
            text(format!("{} bytes of masked input", m.input.len())).width(Fill),
            button("Reset")
                .style(button::secondary)
                .on_press_maybe(m.idle().then(|| Message::Input(String::new())))
        ]
        .align_y(Center)
        .width(Fill)
        .into()
    } else {
        text_input("Type a URL or use Paste for multiple lines", &m.input)
            .secure(true)
            .on_input_maybe(m.idle().then_some(Message::Input))
            .on_submit_maybe(
                m.enabled(Command::Grab)
                    .then_some(Message::Run(Command::Grab)),
            )
            .on_paste(|_| Message::Paste)
            .padding(9)
            .into()
    };
    let actions = row![
        entry,
        button("Paste")
            .style(button::secondary)
            .on_press_maybe(m.idle().then_some(Message::Paste)),
        run(m, "Collect", Command::Grab),
        run(m, "Fetch Bunkr", Command::Bunkr)
    ]
    .spacing(8)
    .align_y(Center);
    let toolbar = row![
        text("Inbox").size(20).width(Fill),
        run(m, "Queue all", Command::PromoteAll),
        run(
            m,
            if m.confirm_clear {
                "Confirm clear"
            } else {
                "Clear inbox"
            },
            Command::Clear
        )
        .style(button::danger)
    ]
    .align_y(Center)
    .spacing(8);
    let links = column(m.data.links.iter().map(|link| {
        container(
            row![
                text(format!("#{}", link.id)),
                text(&link.name).width(Fill),
                run(m, "Queue", Command::Promote(link.id))
            ]
            .spacing(12)
            .align_y(Center),
        )
        .padding(10)
        .style(container::rounded_box)
        .into()
    }))
    .spacing(6)
    .padding([0, 12]);
    let help = "Input is masked. Collect scans locally. Fetch Bunkr and queueing file pages can contact the site.";
    column![actions, text(help).size(14), toolbar, scrollable(links)]
        .spacing(12)
        .into()
}

fn packages(m: &Model) -> Element<'_, Message> {
    if m.data.packages.is_empty() {
        return container(text("No packages. Use jd-cli add-package to create one."))
            .center(Fill)
            .into();
    }
    let items = column(m.data.packages.iter().map(|(priority, name)| {
        container(row![text(priority).width(110), text(name).width(Fill)])
            .style(container::rounded_box)
            .padding(12)
            .into()
    }))
    .spacing(6);
    column![
        row![text("Priority").width(110), text("Package and folder")].padding([0, 12]),
        scrollable(items)
    ]
    .spacing(10)
    .into()
}
