use super::{
    ACTIONS, Column, Group, Head, Item, LIST, Msg, Page, Table, controls, packages, permille, split,
};
use crate::{
    App, Message,
    model::{Action, Command, Job, Tab},
};
use iced::{
    Alignment::Center,
    Element, Fill, Length,
    widget::{
        Row, button, checkbox, column, container, mouse_area, pick_list, progress_bar, row,
        scrollable, space, text, text_input, tooltip,
    },
};

const DETAIL: u32 = 280;
const COLUMNS: [(Column, &str); 4] = [
    (Column::Id, "ID"),
    (Column::State, "State"),
    (Column::Progress, "Progress"),
    (Column::Actions, "Actions"),
];

impl std::fmt::Display for Group {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::None => "No grouping",
            Self::Package => "Group by package",
            Self::Folder => "Group by folder",
            Self::Kind => "Group by file type",
        })
    }
}

fn msg(m: Msg) -> Message {
    Message::Table(m)
}

fn small<'a>(label: impl text::IntoFragment<'a>) -> button::Button<'a, Message> {
    button(text(label).size(13)).padding([5, 9])
}

impl Table {
    pub(super) fn shows(&self, column: Column) -> bool {
        !self.hidden.contains(&column)
    }
}

impl App {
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
        let header = self.table.header(&page);
        let summary = footer(&page);
        let body: Element<'_, Message> = if page.items.is_empty() {
            container(text("No matching downloads")).center(Fill).into()
        } else {
            scrollable(
                column(
                    page.items
                        .into_iter()
                        .enumerate()
                        .map(|(i, item)| match item {
                            Item::Head(head) => self.table.group_row(&head),
                            Item::Job(job) => self.job_row(job, i),
                        }),
                )
                .spacing(2)
                .padding(iced::Padding::ZERO.right(14)),
            )
            .id(LIST)
            .height(Fill)
            .into()
        };
        let metrics = controls::ToolbarMetrics::from_jobs(self.model.data.jobs.values());
        let mut main = column![
            controls::toolbar_view(&self.table.toolbar, &metrics, |ev| msg(Msg::Toolbar(ev))),
            self.toolbar()
        ];
        if self.table.options {
            main = main.push(self.table.options());
        }
        if let Some(banner) = packages::package_banner(&self.table.pkg) {
            main = main.push(banner);
        }
        let main = main
            .push(header)
            .push(body)
            .push(summary)
            .spacing(7)
            .width(Fill);
        let mut layout = row![main].spacing(10);
        if let Some(pane) = self.detail() {
            layout = layout.push(pane);
        }
        if let Some(draft) = &self.table.properties {
            layout = layout.push(controls::properties_summary_view(draft));
        }
        if let Some(menu_id) = self.table.menu
            && let Some(job) = self.model.data.jobs.get(&menu_id)
        {
            let target = controls::ContextMenuTarget {
                status: controls::RuntimeBadge::from_state(&job.state),
                selection: if self.table.selected.len() > 1 {
                    controls::SelectionKind::Multiple
                } else {
                    controls::SelectionKind::Single
                },
                has_file: job.state == "Completed",
                has_url: job.name.starts_with("http"),
                is_stop_mark: self.table.toolbar.stop_mark == controls::StopMarkBadge::Job(menu_id),
            };
            let items = controls::context_menu_entries(target);
            layout = layout.push(controls::context_menu_view(&items, move |act| {
                msg(Msg::Context(menu_id, act))
            }));
        }
        layout.into()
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
                .on_input(|s| msg(Msg::Filter(s))),
            small("Reset").style(button::subtle).on_press_maybe(
                (!table.filter.is_empty()).then(|| msg(Msg::Filter(String::new())))
            ),
            pick_list(
                [Group::None, Group::Package, Group::Folder, Group::Kind],
                Some(table.group),
                |g| msg(Msg::Group(g))
            )
            .text_size(13)
            .padding([5, 8]),
            small("Columns")
                .style(if table.options {
                    button::primary
                } else {
                    button::subtle
                })
                .on_press(msg(Msg::Options)),
            small(if table.detail_hidden {
                "Details"
            } else {
                "Hide details"
            })
            .style(button::subtle)
            .on_press(msg(Msg::Detail)),
            text(status).size(13),
            small("All").style(button::subtle).on_press(msg(Msg::All)),
            small("Invert")
                .style(button::subtle)
                .on_press(msg(Msg::Invert)),
            small("Clear")
                .style(button::subtle)
                .on_press_maybe((count > 0).then_some(msg(Msg::Clear))),
            small("Move jobs").style(button::subtle).on_press_maybe(
                (count > 0 && table.group == Group::Package).then(|| {
                    msg(Msg::Pkg(packages::PkgMsg::StartDrag(
                        crate::pkg_ui::DragItem::Jobs(table.selected.iter().copied().collect()),
                    )))
                })
            )
        ]
        .spacing(6)
        .align_y(Center);
        for (action, label) in ACTIONS {
            let n = table.eligible(&self.model, action).count();
            bar = bar.push(
                small(format!("{label} ({n})"))
                    .style(if action == Action::Cancel {
                        button::danger
                    } else {
                        button::secondary
                    })
                    .on_press_maybe((n > 0).then_some(msg(Msg::Bulk(action)))),
            );
        }
        bar.into()
    }
}

impl Table {
    fn options(&self) -> Element<'static, Message> {
        let mut bar = row![text("Visible columns").size(13)]
            .spacing(14)
            .align_y(Center);
        for (column, label) in COLUMNS {
            bar = bar.push(
                checkbox(self.shows(column))
                    .label(label)
                    .size(15)
                    .text_size(13)
                    .on_toggle(move |on| msg(Msg::Column(column, on))),
            );
        }
        bar = bar.push(space().width(Fill)).push(
            text("↑↓ move · Shift extend · Space select · Ctrl+A all · P/R/Del act · I details · Esc")
                .size(12),
        );
        container(column![bar, crate::shell::widths(self.widths)].spacing(6))
            .padding([6, 10])
            .style(container::bordered_box)
            .into()
    }

    fn header(&self, page: &Page<'_>) -> Element<'static, Message> {
        let sort = |key, label: &str, width: Length| {
            let suffix = match (key == self.key, self.descending) {
                (false, _) => "",
                (true, true) => " ↓",
                (true, false) => " ↑",
            };
            button(text(format!("{label}{suffix}")).size(13))
                .padding([5, 0])
                .width(width)
                .style(if key == self.key {
                    button::text
                } else {
                    button::subtle
                })
                .on_press(msg(Msg::Sort(key)))
        };
        let all =
            !page.jobs.is_empty() && page.jobs.iter().all(|job| self.selected.contains(&job.id));
        let select = checkbox(all).size(16).on_toggle_maybe(
            (!page.jobs.is_empty()).then_some(|checked| msg(Msg::CheckPage(checked))),
        );
        let mut cells: Row<'static, Message> = row![
            tooltip(select, "Select page", tooltip::Position::Top).style(container::bordered_box)
        ];
        if self.shows(Column::Id) {
            cells = cells.push(sort(
                super::Key::Id,
                "ID",
                self.widths.get(Column::Id).into(),
            ));
        }
        cells = cells.push(sort(super::Key::File, "File", Fill));
        if self.shows(Column::State) {
            cells = cells.push(sort(
                super::Key::State,
                "State",
                self.widths.get(Column::State).into(),
            ));
        }
        if self.shows(Column::Progress) {
            cells = cells.push(sort(
                super::Key::Progress,
                "Progress",
                self.widths.get(Column::Progress).into(),
            ));
        }
        if self.shows(Column::Actions) {
            cells = cells.push(
                text("Actions")
                    .size(13)
                    .width(self.widths.get(Column::Actions)),
            );
        }
        container(cells.spacing(9).align_y(Center))
            .padding(iced::Padding::from([2, 8]).right(22))
            .style(container::bordered_box)
            .into()
    }

    fn group_row(&self, head: &Head) -> Element<'_, Message> {
        let key = head.key.clone();
        let count = head.ids.len();
        let all = !head.ids.is_empty() && head.ids.iter().all(|id| self.selected.contains(id));
        let label = if head.key.is_empty() {
            match self.group {
                Group::Kind => "No extension".to_owned(),
                Group::Package => "Unassigned".to_owned(),
                _ => "No folder".to_owned(),
            }
        } else {
            head.key.clone()
        };
        let toggle = msg(Msg::Collapse(key.clone()));
        let renaming = self
            .pkg
            .rename
            .as_ref()
            .filter(|r| head.is_package && r.original == key);
        let name_cell: Element<'_, Message> = if let Some(draft) = renaming {
            row![
                text_input("Package name", &draft.draft)
                    .size(13)
                    .width(180)
                    .on_input(|v| msg(Msg::Pkg(packages::PkgMsg::RenameDraft(v))))
                    .on_submit(msg(Msg::Pkg(packages::PkgMsg::CommitRename))),
                button(text("Save").size(11))
                    .padding([2, 6])
                    .on_press(msg(Msg::Pkg(packages::PkgMsg::CommitRename))),
                button(text("Cancel").size(11))
                    .padding([2, 6])
                    .style(button::subtle)
                    .on_press(msg(Msg::Pkg(packages::PkgMsg::CancelRename))),
            ]
            .spacing(4)
            .align_y(Center)
            .into()
        } else {
            let prio = head
                .priority
                .filter(|&p| p != 0)
                .map(|p| format!(" [{p:+}]"))
                .unwrap_or_default();
            container(
                text(format!("{label}{prio}"))
                    .size(14)
                    .wrapping(text::Wrapping::None),
            )
            .width(Fill)
            .clip(true)
            .into()
        };
        let speed = crate::pkg_ui::format_speed(head.metrics.speed_bps);
        let eta = crate::pkg_ui::format_eta(head.metrics.eta_secs);
        let summary = if head.metrics.active_jobs > 0 {
            format!("{count} files · {speed} · ETA {eta}")
        } else {
            format!("{count} files")
        };
        let key_chk = key.clone();
        let mut cells = row![
            checkbox(all)
                .size(16)
                .on_toggle(move |on| msg(Msg::CheckGroup(key_chk.clone(), on))),
            button(text(if head.collapsed { "▸" } else { "▾" }).size(14))
                .padding([2, 6])
                .style(button::subtle)
                .on_press(toggle.clone()),
            name_cell,
            text(summary).size(12).width(self.widths.get(Column::State)),
        ]
        .spacing(9)
        .align_y(Center);
        if self.shows(Column::Progress) {
            cells = cells.push(meter(
                head.progress,
                head.metrics.total_jobs > 0
                    && head.metrics.completed_jobs == head.metrics.total_jobs,
                self.widths.get(Column::Progress),
            ));
        }
        if head.is_package {
            cells = cells.push(self.package_row_actions(&key, head.priority.unwrap_or(0)));
        }
        let surface = container(cells)
            .padding([5, 8])
            .style(|theme: &iced::Theme| {
                container::rounded_box(theme)
                    .background(theme.extended_palette().background.weak.color)
            });
        mouse_area(surface).on_double_click(toggle).into()
    }

    fn package_row_actions(&self, name: &str, priority: i32) -> Element<'_, Message> {
        let pkg = name.to_owned();
        let drag_btn = if self.pkg.drag.is_some() {
            button(text("Drop").size(11))
                .padding([2, 6])
                .style(button::primary)
                .on_press(msg(Msg::Pkg(packages::PkgMsg::DropOnPackage(pkg.clone()))))
        } else {
            pkg_act(
                "Drag",
                packages::PkgMsg::StartDrag(crate::pkg_ui::DragItem::Package(pkg.clone())),
            )
        };
        row![
            drag_btn,
            pkg_act("↑", packages::PkgMsg::MovePackage(pkg.clone(), "up")),
            pkg_act("↓", packages::PkgMsg::MovePackage(pkg.clone(), "down")),
            pkg_act(
                "P+",
                packages::PkgMsg::SetPriority(vec![pkg.clone()], (priority + 1).clamp(-3, 3))
            ),
            pkg_act("Ren", packages::PkgMsg::StartRename(pkg.clone())),
            pkg_act("Dest", packages::PkgMsg::OpenDestination(vec![pkg.clone()])),
            pkg_act("Merge", packages::PkgMsg::MergeSelected(pkg.clone())),
            pkg_act("Split", packages::PkgMsg::SplitSelected(pkg.clone())),
            pkg_act("Host", packages::PkgMsg::SplitByHost(pkg.clone())),
            pkg_act("Pause", packages::PkgMsg::PausePackages(vec![pkg.clone()]))
                .style(button::secondary),
            pkg_act(
                "Resume",
                packages::PkgMsg::ResumePackages(vec![pkg.clone()])
            )
            .style(button::secondary),
            pkg_act(
                "Retry now",
                packages::PkgMsg::RetryPackages(vec![pkg.clone()])
            )
            .style(button::secondary),
            pkg_act(
                "Cancel",
                packages::PkgMsg::RequestConfirm(crate::pkg_ui::PackageConfirm::Cancel(vec![
                    pkg.clone()
                ]))
            )
            .style(button::danger),
            pkg_act(
                "Unpkg",
                packages::PkgMsg::RequestConfirm(crate::pkg_ui::PackageConfirm::DeletePackageOnly(
                    vec![pkg.clone()]
                ))
            ),
            pkg_act(
                "Del",
                packages::PkgMsg::RequestConfirm(
                    crate::pkg_ui::PackageConfirm::DeletePackageAndJobs(vec![pkg])
                )
            )
            .style(button::danger),
        ]
        .spacing(4)
        .align_y(Center)
        .into()
    }
}

fn pkg_act(label: &'static str, m: packages::PkgMsg) -> button::Button<'static, Message> {
    button(text(label).size(11))
        .padding([2, 5])
        .style(button::subtle)
        .on_press(msg(Msg::Pkg(m)))
}

fn footer(page: &Page<'_>) -> Element<'static, Message> {
    let index = page.index;
    let count = page.count;
    let running = page.jobs.iter().filter(|j| j.state == "Running").count();
    row![
        text(format!(
            "{} downloads · {} shown on this page · {running} running",
            page.total,
            page.jobs.len()
        ))
        .size(13)
        .width(Fill),
        small("Previous")
            .style(button::secondary)
            .on_press_maybe((index > 0).then(|| msg(Msg::Page(index - 1)))),
        text(format!("Page {} of {count}", index + 1)).size(13),
        small("Next")
            .style(button::secondary)
            .on_press_maybe((index + 1 < count).then_some(msg(Msg::Page(index + 1))))
    ]
    .spacing(12)
    .align_y(Center)
    .into()
}

fn badge(state: &str, width: u32) -> Element<'_, Message> {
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
    container(label).width(width).into()
}

fn meter(value: Option<u16>, done: bool, width: u32) -> Element<'static, Message> {
    let Some(value) = value else {
        return text("—").size(14).width(width).into();
    };
    row![
        progress_bar(0.0..=1000.0, f32::from(value))
            .girth(6)
            .style(if done {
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
    .width(width)
    .into()
}

fn line<'a>(value: impl text::IntoFragment<'a>, size: u32) -> Element<'a, Message> {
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
    fn controls(&self, job: &Job, open: bool) -> Element<'_, Message> {
        let id = job.id;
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
        controls
            .push(space().width(Fill))
            .push(
                button(
                    text(if open { "×" } else { "•••" })
                        .size(14)
                        .align_x(Center),
                )
                .padding(4)
                .width(34)
                .style(button::subtle)
                .on_press(msg(Msg::Menu(id))),
            )
            .width(self.table.widths.get(Column::Actions))
            .into()
    }

    fn job_row<'a>(&'a self, job: &'a Job, index: usize) -> Element<'a, Message> {
        let id = job.id;
        let table = &self.table;
        let selected = table.selected.contains(&id);
        let focused = table.focus == Some(id);
        let open = table.menu == Some(id);
        let name = if table.group == Group::Folder {
            split(&job.name).1
        } else {
            &job.name
        };
        let mut file = column![line(name, 14)].width(Fill);
        if let Some(media) = self.media.queued_media.get(&job.id) {
            let subtitle = if job.detail.is_empty() {
                format!("[{}] {}", media.extractor, media.title)
            } else {
                format!("[{}] {}", media.extractor, job.detail)
            };
            file = file.push(line(subtitle, 12));
        } else if !job.detail.is_empty() {
            file = file.push(line(&job.detail, 12));
        }
        let mut cells = row![
            checkbox(selected)
                .size(16)
                .on_toggle(move |on| msg(Msg::Check(id, on)))
        ];
        if table.shows(Column::Id) {
            cells = cells.push(
                container(
                    text(format!("#{id}"))
                        .size(13)
                        .wrapping(text::Wrapping::None),
                )
                .width(table.widths.get(Column::Id))
                .clip(true),
            );
        }
        cells = cells.push(file);
        if table.shows(Column::State) {
            cells = cells.push(badge(&job.state, table.widths.get(Column::State)));
        }
        if table.shows(Column::Progress) {
            cells = cells.push(meter(
                permille(job),
                job.state == "Completed",
                table.widths.get(Column::Progress),
            ));
        }
        if table.shows(Column::Actions) {
            cells = cells.push(self.controls(job, open));
        }
        let mut content = column![cells.spacing(9).align_y(Center)];
        if open {
            content = content.push(self.context(job));
        }
        let surface = container(content.spacing(6))
            .padding([6, 8])
            .style(move |theme| {
                let palette = theme.extended_palette();
                let style = if selected {
                    container::rounded_box(theme)
                        .background(theme.palette().primary.scale_alpha(0.15))
                } else if index.is_multiple_of(2) {
                    container::rounded_box(theme).background(palette.background.weakest.color)
                } else {
                    container::transparent(theme)
                };
                if focused {
                    style.border(
                        iced::border::rounded(4)
                            .color(palette.primary.strong.color)
                            .width(1),
                    )
                } else {
                    style
                }
            });
        mouse_area(surface)
            .on_press(msg(Msg::Click(id)))
            .on_right_press(msg(Msg::Menu(id)))
            .into()
    }

    fn context<'a>(&self, job: &'a Job) -> Element<'a, Message> {
        let id = job.id;
        let selected = self.table.selected.contains(&id);
        let mut actions = row![
            small(if selected { "Deselect" } else { "Select" })
                .style(button::secondary)
                .on_press(msg(Msg::Check(id, !selected))),
            small("Copy file name")
                .style(button::secondary)
                .on_press(msg(Msg::Copy(id, false))),
            small("Copy folder")
                .style(button::secondary)
                .on_press_maybe(
                    (!split(&job.name).0.is_empty()).then_some(msg(Msg::Copy(id, true)))
                ),
            small("Show only this ID")
                .style(button::secondary)
                .on_press(msg(Msg::Filter(format!("#{id}")))),
            small("Open folder")
                .style(button::secondary)
                .on_press(Message::Desktop(crate::desktop::Msg::Reveal(id)))
        ]
        .spacing(6);
        for (action, label) in ACTIONS {
            if job.allows(action) {
                let command = Command::Control(id, action);
                actions = actions.push(
                    small(label)
                        .style(if action == Action::Cancel {
                            button::danger
                        } else {
                            button::secondary
                        })
                        .on_press_maybe(
                            self.model.enabled(command).then_some(Message::Run(command)),
                        ),
                );
            }
        }
        container(actions.wrap())
            .style(container::bordered_box)
            .padding(9)
            .width(Fill)
            .into()
    }

    fn detail(&self) -> Option<Element<'_, Message>> {
        let table = &self.table;
        if table.detail_hidden {
            return None;
        }
        let jobs = &self.model.data.jobs;
        let body = if let Some(job) = table.focus.and_then(|id| jobs.get(&id)) {
            let (folder, file) = split(&job.name);
            let mut info = column![
                text(file).size(16).shaping(text::Shaping::Advanced),
                field("ID", format!("#{}", job.id)),
                field(
                    "Folder",
                    if folder.is_empty() {
                        "—".into()
                    } else {
                        folder.into()
                    }
                ),
                field("State", job.state.clone()),
            ]
            .spacing(8);
            if !job.detail.is_empty() {
                info = info.push(field("Transfer", job.detail.clone()));
            }
            if let Some(media) = self.media.queued_media.get(&job.id) {
                info = info
                    .push(field("Media source", media.extractor.clone()))
                    .push(field("Title", media.title.clone()))
                    .push(field("Variant", media.variant_key.clone()))
                    .push(field(
                        "Duration",
                        crate::media::format_duration_display(media.duration_secs),
                    ));
                if let Some(pl) = &media.playlist_id {
                    let label = match media.playlist_index {
                        Some(idx) => format!("{pl} (#{idx})"),
                        None => pl.clone(),
                    };
                    info = info.push(field("Playlist", label));
                }
            }
            info = info.push(meter(
                permille(job),
                job.state == "Completed",
                self.table.widths.get(Column::Progress),
            ));
            if let Some(live) = self.job_monitor(job.id) {
                info = info.push(live);
            }
            info.push(self.context_column(job))
        } else {
            let mut states = std::collections::BTreeMap::<&str, usize>::new();
            for job in jobs.values() {
                *states.entry(job.state.as_str()).or_default() += 1;
            }
            let mut info = column![text("Queue overview").size(16)].spacing(8);
            for (state, n) in states {
                info = info.push(field(state, n.to_string()));
            }
            info.push(field("Selected", table.selected.len().to_string()))
                .push(text("Click a row or use the arrow keys for details.").size(12))
        };
        Some(
            container(scrollable(body.padding(12)))
                .style(container::bordered_box)
                .width(DETAIL)
                .height(Fill)
                .into(),
        )
    }

    fn context_column<'a>(&self, job: &'a Job) -> Element<'a, Message> {
        let id = job.id;
        let mut actions = column![
            small("Copy file name")
                .style(button::secondary)
                .on_press(msg(Msg::Copy(id, false)))
        ]
        .spacing(6);
        for (action, label) in ACTIONS {
            let command = Command::Control(id, action);
            if job.allows(action) {
                actions =
                    actions.push(small(label).style(button::secondary).on_press_maybe(
                        self.model.enabled(command).then_some(Message::Run(command)),
                    ));
            }
        }
        actions.into()
    }
}

fn field(label: &str, value: String) -> Element<'_, Message> {
    column![
        text(label).size(11),
        text(value).size(13).shaping(text::Shaping::Advanced)
    ]
    .spacing(2)
    .into()
}
