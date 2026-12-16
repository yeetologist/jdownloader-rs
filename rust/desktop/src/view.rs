use crate::{
    App, Message,
    model::{Action, Command, Job, Model, Tab, Work},
};
use iced::{
    Alignment::Center,
    Element, Fill,
    widget::{Button, button, column, container, progress_bar, row, scrollable, text, text_input},
};

impl App {
    pub fn view(&self) -> Element<'_, Message> {
        let m = &self.model;
        let tabs = row![
            tab(m, Tab::Downloads, "Downloads", m.data.jobs.len()),
            tab(m, Tab::Links, "LinkGrabber", m.data.links.len()),
            tab(m, Tab::Packages, "Packages", m.data.packages.len()),
        ]
        .spacing(6);
        let title = row![
            text("JDownloader").size(26).width(Fill),
            button("Refresh")
                .style(button::secondary)
                .on_press_maybe(m.idle().then_some(Message::Refresh)),
            run(m, "Start queue", Command::Start).style(button::success),
        ]
        .spacing(8)
        .align_y(Center);
        let body = match m.tab {
            Tab::Downloads => downloads(m),
            Tab::Links => inbox(m),
            Tab::Packages => packages(m),
        };
        let status = if m.work != Work::Idle {
            "Working..."
        } else if m.running {
            "Running  /  Live status"
        } else {
            "Idle"
        };
        let mut layout = column![title, tabs, container(body).height(Fill).width(Fill)].spacing(14);
        if let Some(error) = m.error {
            layout = layout.push(
                container(text(error.to_string()))
                    .style(container::danger)
                    .padding(10)
                    .width(Fill),
            );
        }
        layout
            .push(
                row![text(status), text(m.notice).size(14)]
                    .spacing(18)
                    .align_y(Center),
            )
            .padding(20)
            .into()
    }
}

fn tab(m: &Model, tab: Tab, name: &str, count: usize) -> Button<'static, Message> {
    button(text(format!("{name}   {count}")))
        .padding([9, 16])
        .on_press(Message::Select(tab))
        .style(if m.tab == tab {
            button::primary
        } else {
            button::secondary
        })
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
