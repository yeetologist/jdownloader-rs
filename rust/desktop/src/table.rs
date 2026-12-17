use crate::{
    App, Message,
    cli::Error,
    model::{Action, Command, Job, Model, Tab},
};
use iced::{
    Alignment::Center,
    Element, Fill, Task,
    widget::{
        button, checkbox, column, container, mouse_area, operation, progress_bar, row, scrollable,
        text, text_input, tooltip,
    },
};
use std::collections::{BTreeSet, VecDeque};

const PAGE: usize = 25;
const LIST: &str = "download-rows";
const ACTIONS: [(Action, &str); 3] = [
    (Action::Pause, "Pause"),
    (Action::Resume, "Resume"),
    (Action::Cancel, "Cancel"),
];

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum Key {
    #[default]
    Id,
    File,
    State,
    Progress,
}

#[derive(Clone)]
pub enum Msg {
    Filter(String),
    Sort(Key),
    Page(usize),
    Check(u64, bool),
    CheckPage(bool),
    Clear,
    Menu(u64),
    Copy(u64),
    Bulk(Action),
    Sent(u64, Action, Result<(), Error>),
}

#[derive(Default)]
pub struct Table {
    filter: String,
    key: Key,
    descending: bool,
    page: usize,
    selected: BTreeSet<u64>,
    menu: Option<u64>,
    pending: VecDeque<u64>,
}

struct Page<'a> {
    jobs: Vec<&'a Job>,
    index: usize,
    count: usize,
    total: usize,
}

fn matches_filter(job: &Job, query: &str) -> bool {
    if let Some(id) = query.strip_prefix('#') {
        return id.parse() == Ok(job.id);
    }
    query.is_empty()
        || job.name.to_lowercase().contains(query)
        || job.state.to_lowercase().contains(query)
}

fn permille(job: &Job) -> Option<u16> {
    if job.state == "Completed" {
        Some(1000)
    } else {
        job.progress
    }
}

impl Table {
    fn rows<'a>(&self, model: &'a Model) -> Page<'a> {
        let query = self.filter.trim().to_lowercase();
        let mut jobs: Vec<_> = model
            .data
            .jobs
            .values()
            .filter(|job| matches_filter(job, &query))
            .collect();
        match self.key {
            Key::Id => (),
            Key::File => jobs.sort_by_cached_key(|j| j.name.to_lowercase()),
            Key::State => jobs.sort_by_key(|j| &j.state),
            Key::Progress => jobs.sort_by_key(|j| permille(j)),
        }
        if self.descending {
            jobs.reverse();
        }
        let total = jobs.len();
        let count = total.div_ceil(PAGE).max(1);
        let index = self.page.min(count - 1);
        Page {
            jobs: jobs.into_iter().skip(index * PAGE).take(PAGE).collect(),
            index,
            count,
            total,
        }
    }

    pub fn reconcile(&mut self, model: &Model) {
        let query = self.filter.trim().to_lowercase();
        self.selected.retain(|id| {
            model
                .data
                .jobs
                .get(id)
                .is_some_and(|j| matches_filter(j, &query))
        });
        if self.page > 0 || self.menu.is_some() {
            let page = self.rows(model);
            self.page = page.index;
            self.menu = self.menu.filter(|id| page.jobs.iter().any(|j| j.id == *id));
        }
    }

    fn filter(&mut self, query: String) {
        self.filter = query;
        self.selected.clear();
        self.page = 0;
    }

    fn sort(&mut self, key: Key) {
        self.descending = self.key == key && !self.descending;
        self.key = key;
        self.page = 0;
    }

    fn check_page(&mut self, model: &Model, checked: bool) {
        for job in self.rows(model).jobs {
            self.check(job.id, checked);
        }
    }

    fn check(&mut self, id: u64, checked: bool) {
        if checked {
            self.selected.insert(id);
        } else {
            self.selected.remove(&id);
        }
    }

    fn eligible<'a>(&'a self, model: &'a Model, action: Action) -> impl Iterator<Item = u64> + 'a {
        self.selected
            .iter()
            .copied()
            .filter(move |&id| model.enabled(Command::Control(id, action)))
    }

    fn start(&mut self, model: &Model, action: Action) -> bool {
        let ids: VecDeque<_> = self.eligible(model, action).collect();
        if ids.is_empty() {
            return false;
        }
        self.pending = ids;
        self.menu = None;
        true
    }

    fn next(&mut self, model: &mut Model, action: Action) -> Option<u64> {
        while let Some(&id) = self.pending.front() {
            if model.begin(Command::Control(id, action)) {
                return Some(id);
            }
            self.pending.pop_front();
        }
        None
    }

    fn finish(&mut self, model: &mut Model, id: u64, action: Action, result: Result<(), Error>) {
        model.finish(Command::Control(id, action), result);
        if result.is_ok() {
            self.pending.pop_front();
            self.selected.remove(&id);
        } else {
            self.pending.clear();
        }
    }
}

impl App {
    pub fn update_table(&mut self, msg: Msg) -> Task<Message> {
        let table = &mut self.table;
        let model = &mut self.model;
        match msg {
            Msg::Filter(query) => table.filter(query),
            Msg::Sort(key) => table.sort(key),
            Msg::Page(page) => table.page = page,
            Msg::Copy(id) => {
                table.menu = None;
                return model
                    .data
                    .jobs
                    .get(&id)
                    .map_or_else(Task::none, |job| iced::clipboard::write(job.name.clone()));
            }
            Msg::Menu(id) => {
                table.menu = (table.menu != Some(id)).then_some(id);
                return Task::none();
            }
            Msg::Check(id, checked) => {
                if model.data.jobs.contains_key(&id) {
                    table.check(id, checked);
                    table.menu = None;
                }
                return Task::none();
            }
            Msg::CheckPage(checked) => {
                table.check_page(model, checked);
                return Task::none();
            }
            Msg::Clear => {
                table.selected.clear();
                return Task::none();
            }
            Msg::Bulk(action) => {
                if table.start(model, action) {
                    return self.send_next(action);
                }
                return Task::none();
            }
            Msg::Sent(id, action, result) => {
                table.finish(model, id, action, result);
                return self.send_next(action);
            }
        }
        table.menu = None;
        operation::snap_to(LIST, scrollable::RelativeOffset::START)
    }

    fn send_next(&mut self, action: Action) -> Task<Message> {
        let Some(id) = self.table.next(&mut self.model, action) else {
            return self.refresh();
        };
        let cli = self.cli.clone();
        Task::perform(
            async move { cli.run(Command::Control(id, action), String::new()).await },
            move |result| Message::Table(Msg::Sent(id, action, result)),
        )
    }

    pub fn downloads(&self) -> Element<'_, Message> {
        if self.model.data.jobs.is_empty() {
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
        let page = self.table.rows(&self.model);
        let body: Element<'_, Message> = if page.jobs.is_empty() {
            container(text("No matching downloads")).center(Fill).into()
        } else {
            scrollable(
                column(
                    page.jobs
                        .iter()
                        .enumerate()
                        .map(|(i, job)| self.job_row(job, i)),
                )
                .spacing(2)
                .padding(iced::Padding::ZERO.right(14)),
            )
            .id(LIST)
            .height(Fill)
            .into()
        };
        column![
            self.toolbar(),
            self.table.header(&page),
            body,
            footer(&page)
        ]
        .spacing(7)
        .into()
    }

    fn toolbar(&self) -> Element<'_, Message> {
        let table = &self.table;
        let count = table.selected.len();
        let status = if table.pending.is_empty() {
            format!("{count} selected")
        } else {
            format!("{} requests left", table.pending.len())
        };
        let mut bar = row![
            text_input("Filter by file, state or #ID", &table.filter)
                .size(14)
                .padding(7)
                .on_input(|s| Message::Table(Msg::Filter(s))),
            button(text("Reset").size(13))
                .style(button::subtle)
                .on_press_maybe(
                    (!table.filter.is_empty()).then(|| Message::Table(Msg::Filter(String::new())))
                ),
            text(status).size(13),
            button(text("Clear").size(13))
                .style(button::subtle)
                .on_press_maybe((count > 0).then_some(Message::Table(Msg::Clear)))
        ]
        .spacing(6)
        .align_y(Center);
        for (action, label) in ACTIONS {
            let n = table.eligible(&self.model, action).count();
            bar = bar.push(
                button(text(format!("{label} ({n})")).size(13))
                    .style(if action == Action::Cancel {
                        button::danger
                    } else {
                        button::secondary
                    })
                    .on_press_maybe((n > 0).then_some(Message::Table(Msg::Bulk(action)))),
            );
        }
        bar.into()
    }
}

const ID: u32 = 64;
const STATE: u32 = 102;
const PROGRESS: u32 = 150;
const CONTROLS: u32 = 192;

impl Table {
    fn header(&self, page: &Page<'_>) -> Element<'static, Message> {
        let sort = |key, label: &str, width| {
            let suffix = if key != self.key {
                ""
            } else if self.descending {
                " ↓"
            } else {
                " ↑"
            };
            button(text(format!("{label}{suffix}")).size(13))
                .padding([5, 0])
                .width(width)
                .style(if key == self.key {
                    button::text
                } else {
                    button::subtle
                })
                .on_press(Message::Table(Msg::Sort(key)))
        };
        let all =
            !page.jobs.is_empty() && page.jobs.iter().all(|job| self.selected.contains(&job.id));
        let select = checkbox(all).size(16).on_toggle_maybe(
            (!page.jobs.is_empty()).then_some(|checked| Message::Table(Msg::CheckPage(checked))),
        );
        container(
            row![
                tooltip(select, "Select page", tooltip::Position::Top)
                    .style(container::bordered_box),
                sort(Key::Id, "ID", ID.into()),
                sort(Key::File, "File", Fill),
                sort(Key::State, "State", STATE.into()),
                sort(Key::Progress, "Progress", PROGRESS.into()),
                text("Actions").size(13).width(CONTROLS)
            ]
            .spacing(9)
            .align_y(Center),
        )
        .padding(iced::Padding::from([2, 8]).right(22))
        .style(container::bordered_box)
        .into()
    }
}

fn footer(page: &Page<'_>) -> Element<'static, Message> {
    let first = page.index * PAGE;
    let index = page.index;
    let count = page.count;
    row![
        text(format!(
            "{}–{} of {} downloads",
            first + usize::from(page.total > 0),
            first + page.jobs.len(),
            page.total
        ))
        .size(13)
        .width(Fill),
        button(text("Previous").size(13))
            .style(button::secondary)
            .on_press_maybe((index > 0).then(|| Message::Table(Msg::Page(index - 1)))),
        text(format!("Page {} of {count}", index + 1)).size(13),
        button(text("Next").size(13))
            .style(button::secondary)
            .on_press_maybe((index + 1 < count).then_some(Message::Table(Msg::Page(index + 1))))
    ]
    .spacing(12)
    .align_y(Center)
    .into()
}

fn badge(state: &str) -> Element<'_, Message> {
    let label =
        container(text(state).size(12))
            .padding([3, 8])
            .style(move |theme: &iced::Theme| {
                let colors = theme.extended_palette();
                let pair = match state {
                    "Completed" => colors.success.weak,
                    "Running" => colors.primary.weak,
                    "Failed" => colors.danger.weak,
                    "Paused" => colors.warning.weak,
                    _ => colors.background.weak,
                };
                container::rounded_box(theme)
                    .background(pair.color)
                    .color(pair.text)
            });
    container(label).width(STATE).into()
}

fn progress(job: &Job) -> Element<'static, Message> {
    let Some(value) = permille(job) else {
        return text("—").size(14).width(PROGRESS).into();
    };
    row![
        progress_bar(0.0..=1000.0, f32::from(value))
            .girth(6)
            .style(if job.state == "Completed" {
                progress_bar::success
            } else {
                progress_bar::primary
            }),
        text(format!("{:.1}%", f32::from(value) / 10.0))
            .size(12)
            .align_x(iced::Right)
            .width(54)
    ]
    .align_y(Center)
    .spacing(6)
    .width(PROGRESS)
    .into()
}

fn line(value: &str, size: u32) -> Element<'_, Message> {
    container(
        text(value)
            .size(size)
            .wrapping(text::Wrapping::None)
            .shaping(text::Shaping::Advanced),
    )
    .width(Fill)
    .clip(true)
    .into()
}

impl App {
    fn job_row<'a>(&self, job: &'a Job, index: usize) -> Element<'a, Message> {
        let id = job.id;
        let selected = self.table.selected.contains(&id);
        let open = self.table.menu == Some(id);
        let mut file = column![line(&job.name, 14)].width(Fill);
        if !job.detail.is_empty() {
            file = file.push(line(&job.detail, 12));
        }
        let mut controls = row![].spacing(5).align_y(Center);
        for (action, label) in ACTIONS {
            if job.allows(action) {
                let command = Command::Control(id, action);
                controls = controls.push(
                    button(text(label).size(13))
                        .padding([5, 8])
                        .style(move |theme, status| {
                            let mut style = button::subtle(theme, status);
                            if action == Action::Cancel && status != button::Status::Disabled {
                                style.text_color = theme.extended_palette().danger.strong.color;
                            }
                            style
                        })
                        .on_press_maybe(
                            self.model.enabled(command).then_some(Message::Run(command)),
                        ),
                );
            }
        }
        let menu = Message::Table(Msg::Menu(id));
        controls = controls.push(iced::widget::space().width(Fill)).push(
            button(
                text(if open { "×" } else { "•••" })
                    .size(14)
                    .align_x(Center),
            )
            .padding(4)
            .width(34)
            .style(button::subtle)
            .on_press(menu.clone()),
        );
        let cells = row![
            checkbox(selected)
                .size(16)
                .on_toggle(move |checked| Message::Table(Msg::Check(id, checked))),
            container(
                text(format!("#{id}"))
                    .size(13)
                    .wrapping(text::Wrapping::None)
            )
            .width(ID)
            .clip(true),
            file,
            badge(&job.state),
            progress(job),
            controls.width(CONTROLS)
        ]
        .spacing(9)
        .align_y(Center);
        let mut content = column![cells];
        if open {
            content = content.push(self.context(job));
        }
        let surface = container(content.spacing(6))
            .padding([6, 8])
            .style(move |theme| {
                if selected {
                    container::rounded_box(theme)
                        .background(theme.palette().primary.scale_alpha(0.15))
                } else if index.is_multiple_of(2) {
                    container::rounded_box(theme)
                        .background(theme.extended_palette().background.weakest.color)
                } else {
                    container::transparent(theme)
                }
            });
        mouse_area(surface).on_right_press(menu).into()
    }

    fn context<'a>(&self, job: &'a Job) -> Element<'a, Message> {
        let id = job.id;
        let mut details = column![text(format!("#{id}  ·  {}", job.name)).size(14)];
        if !job.detail.is_empty() {
            details = details.push(text(&job.detail).size(13));
        }
        let selected = self.table.selected.contains(&id);
        let actions = row![
            button(text(if selected { "Deselect" } else { "Select" }).size(13))
                .style(button::secondary)
                .on_press(Message::Table(Msg::Check(id, !selected))),
            button(text("Copy file name").size(13))
                .style(button::secondary)
                .on_press(Message::Table(Msg::Copy(id))),
            button(text("Show only this ID").size(13))
                .style(button::secondary)
                .on_press(Message::Table(Msg::Filter(format!("#{id}"))))
        ]
        .spacing(6);
        container(details.spacing(5).push(actions))
            .style(container::bordered_box)
            .padding(9)
            .width(Fill)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Work;

    fn queue(lines: &[&str]) -> Model {
        let mut model = Model::default();
        for line in lines {
            let job = Job::parse(line, false).unwrap();
            model.data.jobs.insert(job.id, job);
        }
        model
    }

    fn ids(table: &Table, model: &Model) -> Vec<u64> {
        table.rows(model).jobs.iter().map(|job| job.id).collect()
    }

    #[test]
    fn sorts_both_ways_using_displayed_progress_and_live_updates() {
        let mut model = queue(&["3 Queued Alpha", "1 Completed beta", "2 Queued Zebra"]);
        let mut table = Table::default();
        assert_eq!(ids(&table, &model), [1, 2, 3]);
        table.sort(Key::File);
        assert_eq!(ids(&table, &model), [3, 1, 2]);
        table.sort(Key::File);
        assert_eq!(ids(&table, &model), [2, 1, 3]);
        assert!(model.begin(Command::Start));
        model.snapshot(Ok(vec![
            Job::parse("2 Running 1/4 bytes (ETA 3s)", true).unwrap(),
            Job::parse("3 Running 5/-- bytes (ETA --)", true).unwrap(),
        ]));
        table.sort(Key::Progress);
        assert_eq!(ids(&table, &model), [3, 2, 1]);
        assert_eq!(permille(&model.data.jobs[&2]), Some(250));
        assert_eq!(permille(&model.data.jobs[&1]), Some(1000));
        model.snapshot(Ok(vec![
            Job::parse("3 Running 3/4 bytes (ETA 1s)", true).unwrap(),
        ]));
        assert_eq!(ids(&table, &model), [2, 3, 1]);
        table.sort(Key::State);
        assert_eq!(ids(&table, &model), [1, 2, 3]);
    }

    #[test]
    fn filters_by_name_state_or_exact_id_and_drops_hidden_selections() {
        let mut model = queue(&["1 Paused ab.zip", "12 Running ABC.txt"]);
        let mut table = Table::default();
        table.filter(" AB ".into());
        assert_eq!(ids(&table, &model), [1, 12]);
        table.check_page(&model, true);
        table.filter("#1".into());
        assert!(table.selected.is_empty());
        assert_eq!(ids(&table, &model), [1]);
        table.filter("running".into());
        assert_eq!(ids(&table, &model), [12]);
        table.check(12, true);
        table.menu = Some(12);
        model.running = true;
        model.snapshot(Ok(vec![
            Job::parse("12 Completed 1/1 bytes done", true).unwrap(),
        ]));
        table.reconcile(&model);
        assert_eq!(table.rows(&model).total, 0);
        assert!(table.selected.is_empty());
        assert!(table.menu.is_none());
    }

    #[test]
    fn page_selection_survives_sort_but_not_removed_jobs() {
        let mut model = Model::default();
        for id in 1..=PAGE + 1 {
            let job = Job::parse(&format!("{id} Queued demo"), false).unwrap();
            model.data.jobs.insert(job.id, job);
        }
        let mut table = Table::default();
        assert_eq!(table.rows(&model).count, 2);
        table.check_page(&model, true);
        assert_eq!(table.selected.len(), PAGE);
        table.page = 1;
        table.check_page(&model, true);
        assert_eq!(table.selected.len(), PAGE + 1);
        table.sort(Key::Id);
        assert_eq!(table.page, 0);
        table.check_page(&model, false);
        assert_eq!(table.selected, BTreeSet::from([1]));
        table.page = 1;
        model.data.jobs.remove(&1);
        table.reconcile(&model);
        assert_eq!(table.page, 0);
        assert_eq!(table.rows(&model).count, 1);
        assert!(table.selected.is_empty());
    }

    #[test]
    fn bulk_serializes_and_rechecks_eligibility_between_live_requests() {
        let mut model = queue(&["1 Queued a", "2 Paused b", "3 Queued c", "4 Queued d"]);
        let mut table = Table::default();
        table.check_page(&model, true);
        model.work = Work::Loading;
        assert!(!table.start(&model, Action::Pause));
        model.work = Work::Idle;
        assert!(model.begin(Command::Start));
        assert!(!table.start(&model, Action::Resume));
        assert!(table.start(&model, Action::Pause));
        assert_eq!(table.next(&mut model, Action::Pause), Some(1));
        assert!(!table.start(&model, Action::Cancel));
        assert!(!model.enabled(Command::Control(4, Action::Pause)));
        model.snapshot(Ok(vec![
            Job::parse("3 Completed 1/1 bytes done", true).unwrap(),
        ]));
        table.finish(&mut model, 1, Action::Pause, Ok(()));
        assert_eq!(table.next(&mut model, Action::Pause), Some(4));
        table.finish(&mut model, 4, Action::Pause, Ok(()));
        assert_eq!(table.next(&mut model, Action::Pause), None);
        assert_eq!(table.selected, BTreeSet::from([2, 3]));
        assert!(model.running);
    }

    #[test]
    fn bulk_stops_on_error_and_preserves_unsent_selection() {
        let mut model = queue(&["1 Paused a", "2 Failed b", "3 Paused c"]);
        let mut table = Table::default();
        table.check_page(&model, true);
        assert!(table.start(&model, Action::Resume));
        assert_eq!(table.next(&mut model, Action::Resume), Some(1));
        table.finish(&mut model, 1, Action::Resume, Ok(()));
        assert_eq!(table.next(&mut model, Action::Resume), Some(2));
        table.finish(&mut model, 2, Action::Resume, Err(Error::Control));
        assert_eq!(table.next(&mut model, Action::Resume), None);
        assert_eq!(model.error, Some(Error::Control));
        assert!(model.idle());
        assert_eq!(table.selected, BTreeSet::from([2, 3]));
    }
}
