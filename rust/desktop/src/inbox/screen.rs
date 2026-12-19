use super::{
    Msg, Operation, SubView, Target,
    adding::{Field, Summary},
    grid::{self, Col},
    meta, packages, rows,
};
use crate::{
    App, Message,
    cli::Error,
    model::{Command, Link, Work},
    table::Nav,
};
use iced::{
    Alignment::Center,
    Element, Fill, Task,
    widget::{
        Button, Space, button, checkbox, column, container, row, scrollable, text, text_editor,
        text_input, tooltip,
    },
};
use std::collections::BTreeSet;

pub(super) const SEARCH: &str = "linkgrabber-search";
pub(super) const EDITOR: &str = "linkgrabber-editor";

fn small<'a>(label: impl Into<String>) -> Button<'a, Message> {
    button(text(label.into()).size(13))
        .padding([3, 10])
        .style(button::secondary)
}

fn hint<'a>(content: impl Into<Element<'a, Message>>, tip: &'static str) -> Element<'a, Message> {
    tooltip(
        content,
        container(text(tip).size(12))
            .padding(6)
            .max_width(420)
            .style(container::rounded_box),
        tooltip::Position::Bottom,
    )
    .into()
}

fn send(msg: Msg) -> Message {
    Message::Inbox(msg)
}

const ADD_TIP: &str = "Paste links, text or HTML. Add links resolves files and expands folders, albums, lists, media pages and playlists online, then shows every file here with size, availability and destination. Nothing downloads until you queue it. Ctrl+Enter adds; Ctrl+V on the list opens this editor.";
const SEARCH_TIP: &str = "Filters the list by file name, host or path. Filters only hide rows; they never remove or queue links.";
const OFFLINE_TIP: &str = "Stores the raw links without contacting any site. Folder links stay unexpanded until you choose Expand folder.";
const ITEM_TIP: &str =
    "Resolves only the album entry named in a #item link instead of the whole album.";

impl App {
    pub(crate) fn inbox(&self) -> Element<'_, Message> {
        let state = &self.inbox;
        let top = self.inbox_top();
        if let Some(panel) = self.inbox_panel() {
            return column![top, panel].spacing(6).into();
        }
        let m = &self.model;
        let mut body = column![top].spacing(6);
        if state.editor {
            body = body.push(self.add_editor());
        }
        body = body.push(self.add_toolbar());
        if state.drawer == Some(super::Drawer::More) {
            body = body.push(self.more_menu());
        }
        if let Some(info) = &state.preview {
            body = body.push(text(info).size(13));
        }
        if let Some(line) = self.add_status() {
            body = body.push(line);
        }
        if let Some(pkg_bar) = packages::banner(&state.pkg) {
            body = body.push(pkg_bar);
        }
        if let Some(summary) = state.checks.summary() {
            let mut line = row![text(summary).size(13).width(Fill)].align_y(Center);
            if state.checks.running() {
                line = line.push(
                    small("Cancel checks")
                        .style(button::danger)
                        .on_press(send(Msg::Cancel)),
                );
            }
            body = body.push(line);
        }
        if state.drawer == Some(super::Drawer::Columns) {
            body = body.push(self.column_menu());
        }
        if let Some(menu) = state.menu.as_ref().and_then(|t| self.context_menu(t)) {
            body = body.push(menu);
        }
        let catalog = state.catalog(&m.data.links);
        let query = state.search.trim().to_ascii_lowercase();
        let matching: Vec<&Link> = m
            .data
            .links
            .iter()
            .filter(|link| state.matches(link, &catalog.duplicates, &query))
            .collect();
        let shown = matching.len();
        let (items, totals) = state.items(m, matching);
        let packages = items
            .iter()
            .filter(|i| matches!(i, rows::Item::Group(..)))
            .count();
        let table: Element<'_, Message> = if shown == 0 {
            let hint_text = if m.data.links.is_empty() {
                "No links yet. Choose Add links, paste links, text or HTML, then press Ctrl+Enter."
            } else {
                "No matches. Clear the search or pick another entry in the sidebar."
            };
            container(text(hint_text).size(14)).center(Fill).into()
        } else {
            let base = self.inbox_base.as_str();
            scrollable(rows::list(m, state, catalog, items, base))
                .id(iced::widget::Id::new("linkgrabber-rows"))
                .height(Fill)
                .into()
        };
        let grid_col = column![grid::header(state), table].height(Fill);
        let main: Element<'_, Message> = if state.prefs.sidebar {
            row![grid::sidebar(m, state, catalog), grid_col]
                .spacing(4)
                .height(Fill)
                .into()
        } else {
            grid_col.into()
        };
        body = body.push(main);
        if let Some(id) = state.details
            && let Some(panel) = self.detail_panel(id)
        {
            body = body.push(panel);
        }
        if !state.selected.is_empty() {
            body = body.push(self.selection_actions());
        }
        let body = body.push(grid::footer(m, state, &totals, packages));
        if state.resizing.is_some() {
            return iced::widget::mouse_area(body)
                .on_move(|p| send(Msg::ResizeMove(p.x)))
                .on_release(send(Msg::ResizeEnd))
                .on_exit(send(Msg::ResizeEnd))
                .interaction(iced::mouse::Interaction::ResizingHorizontally)
                .into();
        }
        body.into()
    }

    fn inbox_top(&self) -> Element<'_, Message> {
        let state = &self.inbox;
        let tab = |label: String, view: SubView| {
            button(text(label).size(13))
                .padding([3, 10])
                .style(if state.view == view {
                    button::primary
                } else {
                    button::text
                })
                .on_press(send(Msg::SubView(view)))
        };
        let mut bar = row![
            tab("Links".into(), SubView::Links),
            tab(
                format!("Filtered ({})", state.filtered.entries.len()),
                SubView::Filtered
            ),
            tab(
                format!("Rules ({})", state.rules.rules.len()),
                SubView::Rules
            ),
            tab("Ordered rules".into(), SubView::Advanced),
            tab(
                state
                    .clipboard
                    .status_label(super::clipboard::now_epoch_ms())
                    .into(),
                SubView::Clipboard
            ),
            Space::new().width(Fill),
        ]
        .spacing(4)
        .align_y(Center);
        if state.view == SubView::Links {
            bar = bar
                .push(
                    checkbox(state.prefs.grouped)
                        .label("Group by package")
                        .text_size(13)
                        .size(14)
                        .on_toggle(|v| send(Msg::ToggleGrouped(v))),
                )
                .push(hint(
                    checkbox(state.prefs.flatten)
                        .label("Flatten folders")
                        .text_size(13)
                        .size(14)
                        .on_toggle(|v| send(Msg::Flatten(v))),
                    "Groups nested folders under their top folder instead of one package per subfolder.",
                ))
                .push(small(if state.prefs.sidebar { "Hide sidebar" } else { "Sidebar" }).on_press(send(Msg::Sidebar)))
                .push(small("Columns").on_press(send(Msg::Columns)));
        }
        bar.into()
    }

    fn add_editor(&self) -> Element<'_, Message> {
        let m = &self.model;
        let add = m.enabled(Command::Fetch);
        let input = text_editor(&m.editor)
            .id(iced::widget::Id::new(EDITOR))
            .placeholder("Paste links, text or HTML. Ctrl+Enter adds them.")
            .on_action(Message::Edit)
            .key_binding(move |press| {
                let enter = matches!(
                    press.key.as_ref(),
                    iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter)
                );
                if enter && press.modifiers.command() {
                    return add.then_some(text_editor::Binding::Custom(send(Msg::Add)));
                }
                text_editor::Binding::from_key_press(press)
            })
            .size(13)
            .height(110)
            .padding(6);
        let size = if m.input.is_empty() {
            String::new()
        } else {
            format!(
                "{} lines · {} of {} KiB",
                m.editor.line_count(),
                m.input.len().div_ceil(1024),
                crate::model::INPUT_LIMIT / 1024
            )
        };
        let actions = row![
            text(size).size(12).width(Fill),
            small("Paste").on_press(Message::Paste),
            small("Clear")
                .on_press_maybe((!m.input.is_empty()).then(|| Message::Input(String::new()))),
            small("Close").on_press(send(Msg::Editor(false))),
            hint(
                button(text("Add links").size(13))
                    .padding([3, 14])
                    .on_press_maybe(add.then_some(send(Msg::Add))),
                ADD_TIP
            ),
        ]
        .spacing(6)
        .align_y(Center);
        container(column![input, actions].spacing(4))
            .padding(6)
            .style(container::bordered_box)
            .into()
    }

    fn add_toolbar(&self) -> Element<'_, Message> {
        let m = &self.model;
        let state = &self.inbox;
        let idle = m.idle();
        let open = if state.editor {
            "Hide editor"
        } else {
            "Add links…"
        };
        let mut bar = row![
            hint(
                button(text(open).size(13))
                    .padding([3, 14])
                    .on_press(send(Msg::Editor(!state.editor))),
                ADD_TIP
            ),
            hint(
                text_input("Search name, host or path", &state.search)
                    .id(iced::widget::Id::new(SEARCH))
                    .on_input_maybe(idle.then_some(|s| send(Msg::Search(s))))
                    .size(13)
                    .padding(4)
                    .width(260),
                SEARCH_TIP
            ),
        ]
        .spacing(6)
        .align_y(Center);
        if !state.search.is_empty() {
            bar = bar.push(
                small("Reset").on_press_maybe(idle.then_some(send(Msg::Search(String::new())))),
            );
        }
        bar = bar.push(Space::new().width(Fill));
        if state.selected.is_empty() {
            bar = bar
                .push(
                    button(text("Queue all").size(13))
                        .padding([3, 10])
                        .on_press_maybe(
                            m.enabled(Command::PromoteAll)
                                .then_some(Message::Run(Command::PromoteAll)),
                        ),
                )
                .push(
                    small(if m.confirm_clear {
                        "Confirm clear"
                    } else {
                        "Clear list"
                    })
                    .style(button::danger)
                    .on_press_maybe(
                        m.enabled(Command::Clear)
                            .then_some(Message::Run(Command::Clear)),
                    ),
                );
        }
        bar.push(small("More ▾").on_press(send(Msg::More))).into()
    }

    fn more_menu(&self) -> Element<'_, Message> {
        let m = &self.model;
        let state = &self.inbox;
        let has_input = m.enabled(Command::Grab);
        let dups = state.catalog(&m.data.links).duplicates.len();
        row![
            hint(
                small("Add without resolving")
                    .on_press_maybe(has_input.then_some(send(Msg::AddOffline))),
                OFFLINE_TIP
            ),
            hint(
                small("Add selected album item").on_press_maybe(
                    m.enabled(Command::FetchSelected)
                        .then_some(send(Msg::AddSelectedItem))
                ),
                ITEM_TIP
            ),
            small(if state.preview.is_some() {
                "Hide input preview"
            } else {
                "Preview input offline"
            })
            .on_press_maybe(has_input.then_some(send(Msg::Preview))),
            small(format!("Select duplicates ({dups})"))
                .on_press_maybe((m.idle() && dups > 0).then_some(send(Msg::SelectDuplicates))),
            small("Select shown").on_press_maybe(m.idle().then_some(send(Msg::SelectShown))),
        ]
        .spacing(6)
        .align_y(Center)
        .into()
    }

    fn add_status(&self) -> Option<Element<'_, Message>> {
        let state = &self.inbox;
        if !state.adding.is_empty() {
            let label = match state.adding.len() {
                1 => "Adding links: resolving files and folders…".to_owned(),
                n => format!("Adding links: {n} batches resolving…"),
            };
            return Some(
                row![
                    text(label).size(13).width(Fill),
                    small("Cancel")
                        .style(button::danger)
                        .on_press(send(Msg::CancelAdd))
                ]
                .align_y(Center)
                .into(),
            );
        }
        let summary = state.last.as_ref()?;
        let mut line = row![text(summary.line()).size(13).width(Fill)].align_y(Center);
        if !summary.failures.is_empty() {
            let reasons: Vec<String> = summary
                .failures
                .iter()
                .take(6)
                .map(|f| f.reason.clone())
                .collect();
            line = line.push(tooltip(
                text("Why?").size(13).style(text::danger),
                container(text(reasons.join("\n")).size(12))
                    .padding(6)
                    .style(container::rounded_box),
                tooltip::Position::Bottom,
            ));
        }
        Some(line.into())
    }

    fn column_menu(&self) -> Element<'_, Message> {
        let prefs = &self.inbox.prefs;
        let mut bar = row![text("Columns:").size(13)].spacing(10).align_y(Center);
        for col in Col::ALL {
            let toggle = checkbox(col == Col::Name || !prefs.hidden.contains(&col))
                .label(col.label())
                .text_size(13)
                .size(14)
                .on_toggle_maybe(
                    (col != Col::Name).then_some(move |_| send(Msg::ToggleColumn(col))),
                );
            bar = bar.push(toggle);
        }
        bar.push(text("Drag header edges to resize. Click a header to sort.").size(12))
            .into()
    }

    fn context_menu(&self, target: &Target) -> Option<Element<'_, Message>> {
        let mut bar = match target {
            Target::Link(id) => self.link_menu(*id)?,
            Target::Package(name) => self.package_menu(name),
        };
        bar = bar
            .push(Space::new().width(Fill))
            .push(small("Close").on_press(send(Msg::Menu(None))));
        Some(
            container(scrollable(bar).direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(4).scroller_width(4),
            )))
            .padding([4, 6])
            .style(container::bordered_box)
            .into(),
        )
    }

    fn link_menu(&self, id: u64) -> Option<iced::widget::Row<'_, Message>> {
        let m = &self.model;
        let idle = m.idle();
        let mut bar = row![].spacing(6).align_y(Center);
        let link = m.data.links.iter().find(|l| l.id == id)?;
        let info = m.data.info.get(&id);
        bar = bar.push(
            text(grid::display_name(link, info))
                .size(13)
                .font(crate::style::BOLD),
        );
        bar = bar.push(
            small("Queue")
                .on_press_maybe(idle.then_some(send(Msg::MediaRun("queue-one", vec![id])))),
        );
        if grid::is_folder_link(&link.name, info) {
            bar = bar
                .push(small("Expand folder").on_press_maybe(idle.then_some(send(Msg::Expand(id)))));
        }
        if let Some(raw) = grid::media_raw(id) {
            let media = info.and_then(|i| i.media.as_ref());
            for field in [Field::Quality, Field::Audio, Field::Subtitles] {
                let current = media.map_or("", |md| match field {
                    Field::Quality => md.quality.as_str(),
                    Field::Audio => md.audio.as_str(),
                    Field::Subtitles => md.subtitles.as_str(),
                });
                let options: Vec<String> =
                    field.choices().iter().map(|c| (*c).to_owned()).collect();
                let picked = (!current.is_empty()).then(|| current.to_owned());
                bar = bar.push(
                    iced::widget::pick_list(options, picked, move |value| {
                        send(Msg::MediaSet(id, field, value))
                    })
                    .placeholder(match field {
                        Field::Quality => "Quality",
                        Field::Audio => "Audio",
                        Field::Subtitles => "Subtitles",
                    })
                    .text_size(13)
                    .padding([2, 6]),
                );
            }
            if media.is_some_and(|md| md.mixed_playlist) {
                bar = bar
                    .push(small("Add whole playlist").on_press_maybe(
                        idle.then_some(send(Msg::MediaRun("playlist", vec![raw]))),
                    ));
            }
            if info.is_some_and(|i| i.state() == meta::State::Failed) {
                bar = bar.push(
                    small("Retry")
                        .on_press_maybe(idle.then_some(send(Msg::MediaRun("retry", vec![raw])))),
                );
            }
        } else if !grid::is_folder_link(&link.name, info) {
            bar = bar.push(
                small("Check availability")
                    .on_press_maybe(idle.then_some(send(Msg::MediaRun("check-one", vec![id])))),
            );
        }
        bar = bar
            .push(small("Copy URL").on_press(send(Msg::CopyUrl(id))))
            .push(small("Details").on_press(send(Msg::Details(id))))
            .push(
                small("Remove")
                    .style(button::danger)
                    .on_press_maybe(idle.then_some(send(Msg::MediaRun("remove-one", vec![id])))),
            );
        Some(bar)
    }

    fn package_menu(&self, name: &str) -> iced::widget::Row<'_, Message> {
        let mut bar = row![].spacing(6).align_y(Center);
        let pkg = name.to_owned();
        let priority = self.inbox.pkg.packages.priority_of(name);
        bar =
            bar.push(text(name.to_owned()).size(13).font(crate::style::BOLD))
                .push(small("Select package").on_press(send(Msg::LinkPkg(
                    packages::LinkPkgMsg::SelectPackage(pkg.clone(), true),
                ))))
                .push(small("Rename").on_press(send(Msg::LinkPkg(
                    packages::LinkPkgMsg::StartRename(pkg.clone()),
                ))))
                .push(small("Save to…").on_press(send(Msg::LinkPkg(
                    packages::LinkPkgMsg::OpenDestination(pkg.clone()),
                ))))
                .push(small("Merge selected here").on_press(send(Msg::LinkPkg(
                    packages::LinkPkgMsg::MergeSelected(pkg.clone()),
                ))))
                .push(small("Split…").on_press(send(Msg::LinkPkg(
                    packages::LinkPkgMsg::StartSplit(pkg.clone()),
                ))))
                .push(small("Split by host").on_press(send(Msg::LinkPkg(
                    packages::LinkPkgMsg::SplitByHost(pkg.clone()),
                ))))
                .push(
                    small(format!("Priority {priority:+} ▲")).on_press(send(Msg::LinkPkg(
                        packages::LinkPkgMsg::SetPriority(pkg.clone(), (priority + 1).clamp(-3, 3)),
                    ))),
                )
                .push(
                    small("▼").on_press(send(Msg::LinkPkg(packages::LinkPkgMsg::SetPriority(
                        pkg.clone(),
                        (priority - 1).clamp(-3, 3),
                    )))),
                )
                .push(small("Move up").on_press(send(Msg::LinkPkg(
                    packages::LinkPkgMsg::MovePackage(pkg.clone(), -1),
                ))))
                .push(small("Move down").on_press(send(Msg::LinkPkg(
                    packages::LinkPkgMsg::MovePackage(pkg.clone(), 1),
                ))))
                .push(
                    small(if self.inbox.collapsed.contains(name) {
                        "Expand"
                    } else {
                        "Collapse"
                    })
                    .on_press(send(Msg::TogglePackageCollapse(pkg))),
                );
        bar
    }

    fn detail_panel(&self, id: u64) -> Option<Element<'_, Message>> {
        let m = &self.model;
        let link = m.data.links.iter().find(|l| l.id == id)?;
        let info = m.data.info.get(&id);
        let mut lines = vec![
            format!("Name: {}", grid::display_name(link, info)),
            format!("Address: {}", link.name),
            format!(
                "Save to: {}",
                self.inbox.save_to(&self.inbox_base, link, info)
            ),
        ];
        if let Some(info) = info {
            lines.push(format!(
                "Provider: {}   Size: {}   Type: {}",
                if info.provider.is_empty() {
                    "direct"
                } else {
                    &info.provider
                },
                info.size.map_or_else(
                    || "unknown".to_owned(),
                    |s| if info.estimated {
                        format!("~{} (estimate)", meta::java_bytes(s))
                    } else {
                        format!("{} ({s} bytes)", meta::java_bytes(s))
                    }
                ),
                info.mime.as_deref().unwrap_or("unknown")
            ));
            if let Some(sum) = &info.checksum {
                lines.push(format!("Checksum: {} {}", sum.kind, sum.hex));
            }
            if let Some(source) = &info.source {
                lines.push(format!("Found in: {source}"));
            }
            if let Some(media) = &info.media {
                lines.push(format!(
                    "Media: {} · {} · up to {} · {}",
                    media.extractor,
                    media.duration_secs.map_or_else(
                        || "unknown length".to_owned(),
                        |d| format!("{}:{:02}", d / 60, d % 60)
                    ),
                    media
                        .max_height
                        .map_or_else(|| "unknown height".to_owned(), |h| format!("{h}p")),
                    media.uploader.as_deref().unwrap_or("unknown uploader")
                ));
            }
            if info.flagged {
                lines.push(
                    "GoFile flagged this file as malicious. Queueing is refused by default.".into(),
                );
            }
            if let Some(reason) = &info.reason {
                lines.push(format!("Status: {reason}"));
            }
            if let Some(restriction) = &info.restriction {
                lines.push(format!("Restriction: {}", restriction.replace('_', " ")));
            }
            if let Some(route) = &info.route {
                lines.push(format!("Route: {}", route.explain));
            }
        }
        let body = column(lines.into_iter().map(|l| text(l).size(12).into())).spacing(2);
        Some(
            container(
                row![
                    body.width(Fill),
                    small("Close").on_press(send(Msg::Menu(None)))
                ]
                .align_y(iced::Alignment::Start),
            )
            .padding(6)
            .style(container::bordered_box)
            .into(),
        )
    }

    fn update_layout(&mut self, msg: &Msg) {
        let state = &mut self.inbox;
        let m = &self.model;
        match *msg {
            Msg::ToggleGrouped(on) => {
                state.prefs.grouped = on;
                state.prefs.save(&self.cli.state);
            }
            Msg::Flatten(on) => {
                state.prefs.flatten = on;
                state.prefs.save(&self.cli.state);
                state.sync_info(&m.data);
            }
            Msg::Sidebar => {
                state.prefs.sidebar = !state.prefs.sidebar;
                state.prefs.save(&self.cli.state);
            }
            Msg::Columns => state.drawer = toggle(state.drawer, super::Drawer::Columns),
            Msg::ToggleColumn(col) if col != Col::Name => {
                if !state.prefs.hidden.remove(&col) {
                    state.prefs.hidden.insert(col);
                }
                state.prefs.save(&self.cli.state);
            }
            Msg::Sort(col) => {
                state.prefs.sort = match state.prefs.sort {
                    Some((c, false)) if c == col => Some((col, true)),
                    Some((c, true)) if c == col => None,
                    _ => Some((col, false)),
                };
                state.prefs.save(&self.cli.state);
            }
            Msg::ResizeStart(col) => state.resizing = Some((col, state.prefs.width(col), None)),
            Msg::ResizeMove(x) => {
                if let Some((col, start, origin)) = &mut state.resizing {
                    let origin = *origin.get_or_insert(x);
                    let (col, start) = (*col, *start);
                    state.prefs.resize(col, f32::from(start) + x - origin);
                }
            }
            Msg::ResizeEnd if state.resizing.take().is_some() => {
                state.prefs.save(&self.cli.state);
            }
            _ => (),
        }
    }

    pub(super) fn update_screen(&mut self, msg: Msg) -> Task<Message> {
        let state = &mut self.inbox;
        let m = &mut self.model;
        match msg {
            msg @ (Msg::ToggleGrouped(_)
            | Msg::Flatten(_)
            | Msg::Sidebar
            | Msg::Columns
            | Msg::ToggleColumn(_)
            | Msg::Sort(_)
            | Msg::ResizeStart(_)
            | Msg::ResizeMove(_)
            | Msg::ResizeEnd) => {
                self.update_layout(&msg);
                return Task::none();
            }
            Msg::Click(id) => self.click(id),
            Msg::ClickGroup(ids) => self.click_group(&ids),
            Msg::Menu(target) => {
                if target.is_none() {
                    state.details = None;
                }
                if let Some(Target::Link(id)) = &target {
                    state.focus = Some(*id);
                    if !state.selected.contains(id) {
                        state.select(BTreeSet::from([*id]));
                    }
                }
                state.menu = target;
            }
            Msg::Details(id) => {
                state.details = Some(id);
                state.focus = Some(id);
            }
            Msg::More => state.drawer = toggle(state.drawer, super::Drawer::More),
            Msg::Editor(open) => {
                state.editor = open;
                if open {
                    return iced::widget::operation::focus(iced::widget::Id::new(EDITOR));
                }
            }
            Msg::Add => return self.add_links(Command::Fetch),
            Msg::AddOffline => return self.add_links(Command::Grab),
            Msg::AddSelectedItem => return Task::done(Message::Run(Command::FetchSelected)),
            Msg::Added(input, result) => return self.added(input, result),
            Msg::CancelAdd => {
                for (input, handle) in state.adding.drain(..) {
                    handle.abort();
                    m.collecting.retain(|text| *text != input);
                }
                m.notice =
                    "Adding cancelled. Rows already saved stay in the list; nothing was queued.";
                return self.refresh();
            }
            Msg::Expand(id) => return self.expand(id),
            Msg::MediaSet(id, field, value) => return self.media_set(id, field, value),
            Msg::MediaRun(verb, ids) => return self.row_action(verb, ids),
            Msg::CopyUrl(id) => {
                state.menu = None;
                if let Some(link) = m.data.links.iter().find(|l| l.id == id) {
                    return iced::clipboard::write(format!("https://{}", link.name));
                }
            }
            Msg::Nav(nav, shift) => return self.inbox_nav(nav, shift),
            Msg::Pasted(Some(clip)) => {
                state.editor = true;
                let auto = self
                    .media
                    .should_auto_analyze(&clip, self.settings.auto_analyze_paste());
                if auto {
                    clip.trim().clone_into(&mut self.media.last_auto_url);
                }
                let text = std::sync::Arc::new(clip);
                let paste = Task::done(Message::Edit(text_editor::Action::Edit(
                    text_editor::Edit::Paste(text),
                )));
                if auto {
                    return paste.chain(Task::done(send(Msg::Add)));
                }
                return Task::batch([
                    paste,
                    iced::widget::operation::focus(iced::widget::Id::new(EDITOR)),
                ]);
            }
            _ => (),
        }
        Task::none()
    }

    fn add_links(&mut self, command: Command) -> Task<Message> {
        let Some(input) = self.model.collect(command) else {
            return Task::none();
        };
        self.media.busy = !self.inbox.adding.is_empty();
        self.model.notice = "";
        let cli = self.cli.clone();
        let online = command == Command::Fetch;
        let submitted = input.clone();
        let (task, handle) = Task::perform(
            async move { cli.add_links(submitted, online).await },
            move |result| send(Msg::Added(input, result)),
        )
        .abortable();
        self.inbox.adding.push((self.model.input.clone(), handle));
        task
    }

    fn added(&mut self, input: String, result: Result<Summary, Error>) -> Task<Message> {
        self.inbox.adding.retain(|(text, _)| *text != input);
        let locked = matches!(result, Err(Error::CyberfilePassword));
        let outcome = result.as_ref().map(|_| ()).map_err(Clone::clone);
        self.model.collected(&input, outcome);
        if let Ok(summary) = result {
            if self.model.input.is_empty() {
                self.inbox.editor = false;
            }
            self.inbox.last = Some(summary);
            self.model.notice = "";
        }
        if locked {
            let urls = crate::cyberfile::links(&input);
            self.ask_cyberfile(urls, crate::cyberfile::Retry::Collect(input));
        }
        self.refresh()
    }

    fn expand(&mut self, id: u64) -> Task<Message> {
        let Some(link) = self.model.data.links.iter().find(|l| l.id == id) else {
            return Task::none();
        };
        let input = self
            .model
            .data
            .info
            .get(&id)
            .and_then(|i| i.source.clone())
            .filter(|s| s.contains(&link.name))
            .unwrap_or_else(|| format!("https://{}", link.name));
        self.inbox.menu = None;
        self.model.collecting.push(input.clone());
        let cli = self.cli.clone();
        let submitted = input.clone();
        let (task, handle) = Task::perform(
            async move { cli.add_links(submitted, true).await },
            move |result| send(Msg::Added(input, result)),
        )
        .abortable();
        self.inbox
            .adding
            .push((format!("https://{}", link.name), handle));
        task
    }

    fn media_set(&mut self, id: u64, field: Field, value: String) -> Task<Message> {
        let Some(raw) = grid::media_raw(id) else {
            return Task::none();
        };
        self.media_command(vec![
            "set".to_owned(),
            raw.to_string(),
            field.flag().to_owned(),
            value,
        ])
    }

    fn media_command(&mut self, args: Vec<String>) -> Task<Message> {
        if !self.model.idle() {
            return Task::none();
        }
        self.model.work = Work::Sending;
        let cli = self.cli.clone();
        Task::perform(async move { cli.media_items(args).await }, |result| {
            send(Msg::Done(Operation::Queue, result.map(|_| String::new())))
        })
    }

    fn row_action(&mut self, verb: &'static str, ids: Vec<u64>) -> Task<Message> {
        let state = &mut self.inbox;
        state.menu = None;
        match verb {
            "queue-one" | "remove-one" | "check-one" => {
                state.select(ids.into_iter().collect());
                let op = match verb {
                    "queue-one" => Operation::Queue,
                    "remove-one" => Operation::Remove,
                    _ => Operation::Check,
                };
                if op == Operation::Remove {
                    state.removing = true;
                }
                Task::done(send(Msg::Request(op)))
            }
            "retry" | "playlist" => {
                let ids: BTreeSet<u64> = ids.into_iter().collect();
                self.media_command(vec![verb.to_owned(), super::positions(&ids)])
            }
            _ => Task::none(),
        }
    }

    fn visible(&self) -> Vec<u64> {
        let m = &self.model;
        let state = &self.inbox;
        let catalog = state.catalog(&m.data.links);
        let query = state.search.trim().to_ascii_lowercase();
        let matching: Vec<&Link> = m
            .data
            .links
            .iter()
            .filter(|link| state.matches(link, &catalog.duplicates, &query))
            .collect();
        state
            .items(m, matching)
            .0
            .into_iter()
            .filter_map(|item| match item {
                rows::Item::Link(link) => Some(link.id),
                rows::Item::Group(..) => None,
            })
            .collect()
    }

    fn click_group(&mut self, ids: &[u64]) {
        if !self.model.idle() || ids.is_empty() {
            return;
        }
        self.inbox.menu = None;
        let mut chosen = if self.table.modifiers.command() {
            std::mem::take(&mut self.inbox.selected)
        } else {
            BTreeSet::new()
        };
        if self.table.modifiers.command() && ids.iter().all(|id| chosen.contains(id)) {
            for id in ids {
                chosen.remove(id);
            }
        } else {
            chosen.extend(ids.iter().copied());
        }
        self.inbox.focus = ids.first().copied();
        self.inbox.anchor = self.inbox.focus;
        self.inbox.select(chosen);
    }

    fn click(&mut self, id: u64) {
        if !self.model.idle() {
            return;
        }
        let modifiers = self.table.modifiers;
        self.inbox.menu = None;
        if modifiers.shift()
            && let Some(anchor) = self.inbox.anchor
        {
            let order = self.visible();
            let a = order.iter().position(|x| *x == anchor);
            let b = order.iter().position(|x| *x == id);
            if let (Some(a), Some(b)) = (a, b) {
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                let mut chosen = if modifiers.command() {
                    self.inbox.selected.clone()
                } else {
                    BTreeSet::new()
                };
                chosen.extend(order[lo..=hi].iter().copied());
                self.inbox.select(chosen);
                self.inbox.focus = Some(id);
                return;
            }
        }
        if modifiers.command() {
            let mut chosen = std::mem::take(&mut self.inbox.selected);
            if !chosen.remove(&id) {
                chosen.insert(id);
            }
            self.inbox.select(chosen);
        } else {
            self.inbox.select(BTreeSet::from([id]));
        }
        self.inbox.focus = Some(id);
        self.inbox.anchor = Some(id);
        if self.inbox.details.is_some() {
            self.inbox.details = Some(id);
        }
    }

    fn nav_move(&mut self, delta: isize, shift: bool) -> Task<Message> {
        let order = self.visible();
        if order.is_empty() {
            return Task::none();
        }
        let current = self
            .inbox
            .focus
            .and_then(|f| order.iter().position(|x| *x == f));
        let last = order.len() - 1;
        let next = match (current, delta) {
            (_, isize::MIN) | (None, _) => 0,
            (_, isize::MAX) => last,
            (Some(i), d) => i.saturating_add_signed(d).min(last),
        };
        let id = order[next];
        self.inbox.focus = Some(id);
        if shift && let Some(anchor) = self.inbox.anchor {
            let a = order.iter().position(|x| *x == anchor).unwrap_or(next);
            let (lo, hi) = if a <= next { (a, next) } else { (next, a) };
            self.inbox.select(order[lo..=hi].iter().copied().collect());
        } else {
            self.inbox.anchor = Some(id);
            self.inbox.select(BTreeSet::from([id]));
        }
        if self.inbox.details.is_some() {
            self.inbox.details = Some(id);
        }
        let row = self.visible_row(id);
        iced::widget::operation::scroll_to(
            iced::widget::Id::new("linkgrabber-rows"),
            iced::widget::scrollable::AbsoluteOffset {
                x: None,
                y: Some((row - 4.0 * grid::ROW).max(0.0)),
            },
        )
    }

    fn inbox_nav(&mut self, nav: Nav, shift: bool) -> Task<Message> {
        if self.inbox.view != SubView::Links {
            return Task::none();
        }
        match nav {
            Nav::Move(delta) => return self.nav_move(delta, shift),
            Nav::Toggle => {
                if let Some(id) = self.inbox.focus {
                    let on = !self.inbox.selected.contains(&id);
                    return self.update_inbox(Msg::Toggle(id, on));
                }
            }
            Nav::All => {
                let all = self.visible();
                self.inbox.select(all.into_iter().collect());
            }
            Nav::Escape => {
                if self.inbox.menu.is_some() || self.inbox.details.is_some() {
                    self.inbox.menu = None;
                    self.inbox.details = None;
                } else {
                    self.inbox.select(BTreeSet::new());
                }
            }
            Nav::ConfirmOrOpen | Nav::Detail => {
                if let Some(id) = self.inbox.focus {
                    self.inbox.details = Some(id);
                }
            }
            Nav::Act(crate::model::Action::Cancel) => {
                return self.update_inbox(Msg::Request(Operation::Remove));
            }
            Nav::Collapse | Nav::Expand => {
                if let Some(id) = self.inbox.focus
                    && let Some(link) = self.model.data.links.iter().find(|l| l.id == id)
                {
                    let pkg = self.inbox.package_of(link, self.model.data.info.get(&id));
                    if nav == Nav::Collapse {
                        self.inbox.collapsed.insert(pkg);
                    } else {
                        self.inbox.collapsed.remove(&pkg);
                    }
                    self.inbox.pkg.save(&self.cli.state, &self.inbox.collapsed);
                }
            }
            Nav::Refresh => return Task::done(Message::Refresh),
            Nav::FocusFilter => {
                return iced::widget::operation::focus(iced::widget::Id::new(SEARCH));
            }
            Nav::Paste => {
                return iced::clipboard::read().map(|v| send(Msg::Pasted(v)));
            }
            Nav::CopySelected => {
                let names: Vec<String> = self
                    .model
                    .data
                    .links
                    .iter()
                    .filter(|l| self.inbox.selected.contains(&l.id))
                    .map(|l| format!("https://{}", l.name))
                    .collect();
                if !names.is_empty() {
                    return iced::clipboard::write(names.join("\n"));
                }
            }
            _ => (),
        }
        Task::none()
    }

    fn visible_row(&self, id: u64) -> f32 {
        let m = &self.model;
        let state = &self.inbox;
        let catalog = state.catalog(&m.data.links);
        let query = state.search.trim().to_ascii_lowercase();
        let matching: Vec<&Link> = m
            .data
            .links
            .iter()
            .filter(|link| state.matches(link, &catalog.duplicates, &query))
            .collect();
        let mut y = 0.0;
        for item in state.items(m, matching).0 {
            match item {
                rows::Item::Link(link) if link.id == id => return y,
                rows::Item::Link(_) => y += grid::ROW,
                rows::Item::Group(..) => y += grid::HEAD,
            }
        }
        y
    }
}

fn toggle(current: Option<super::Drawer>, drawer: super::Drawer) -> Option<super::Drawer> {
    (current != Some(drawer)).then_some(drawer)
}

#[cfg(test)]
mod tests {
    use super::super::{Drawer, Operation, Target, adding::Summary, grid, meta, rows::Item, sift};
    use super::*;
    use crate::{cli::Cli, model::Tab};

    fn name(i: u64) -> String {
        match i {
            20 => "clip-20.mkv".into(),
            21 => "notes-21.zip".into(),
            _ => format!("clip-{i:02}.mp4"),
        }
    }

    fn listing() -> String {
        let rows: Vec<String> = (1..=21u64)
            .map(|i| {
                format!(
                    r#"{{"id":{i},"url":"https://gofile.io/d/Synth21/file/f{i:02}/{n}","folder":"Synthetic Pack 21","meta":{{"name":"{n}","size":{s},"package":"Synthetic Pack 21","folder":"Synthetic Pack 21","provider":"gofile","availability":"online","checksum":{{"kind":"md5","hex":"{m:032x}"}},"source":"https://gofile.io/d/Synth21"{v}}}}}"#,
                    n = name(i),
                    s = 6_000_000_000 + i * 123_456_789,
                    m = i * 0x1111,
                    v = if i == 21 { "" } else { r#","variant":"original""# }
                )
            })
            .collect();
        let media = r#"{"id":1,"url":"https://media.example.test/watch?v=m1","meta":{"name":"Clip m1.mp4","package":"Synthetic List","availability":"error","reason":"yt-dlp is not available","media":{"title":"Clip m1","quality":"best","audio":"original","mixed_playlist":true}}}"#;
        format!(
            r#"{{"version":1,"links":[{}],"media":[{media}]}}"#,
            rows.join(",")
        )
    }

    fn app(dir: &std::path::Path) -> App {
        let (mut app, _) = App::boot(Cli::isolated(dir));
        std::fs::create_dir_all(&app.cli.state).unwrap();
        meta::load(&listing(), &mut app.model.data).unwrap();
        app.inbox.sync_links(&[]);
        app.inbox.sync_info(&app.model.data);
        "/downloads".clone_into(&mut app.inbox_base);
        app.model.tab = Tab::Links;
        app.model.work = Work::Idle;
        app
    }

    fn java_rows() -> Vec<String> {
        let fixture =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/javafirst.txt");
        std::fs::read_to_string(fixture)
            .unwrap()
            .lines()
            .filter_map(|l| l.strip_prefix("GofileListingCases Synth21 name="))
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn gofile_listing_renders_one_package_with_java_names_sizes_variants_and_totals() {
        let dir = tempfile::tempdir().unwrap();
        let app = app(dir.path());
        let natives: Vec<&Link> = app
            .model
            .data
            .links
            .iter()
            .filter(|l| grid::media_raw(l.id).is_none())
            .collect();
        let (items, totals) = app.inbox.items(&app.model, natives);
        let Item::Group(package, agg) = &items[0] else {
            panic!("first row must be the package");
        };
        assert_eq!(package, "Synthetic Pack 21");
        assert_eq!(items.len(), 22);
        assert_eq!(agg.count, 21);
        assert_eq!(agg.bytes, 154_518_518_259);
        assert_eq!(agg.size(), "143.907 GiB");
        assert_eq!(agg.availability(), "21/21 online");
        assert_eq!(totals.online, 21);
        let java = java_rows();
        assert_eq!(java.len(), 21);
        for (row, expected) in items[1..].iter().zip(&java) {
            let Item::Link(link) = row else {
                panic!("package children follow the package row");
            };
            let info = app.model.data.info.get(&link.id);
            let shown = grid::display_name(link, info);
            let size = info.and_then(|i| i.size).unwrap();
            let variant = grid::variant(link, info);
            let java_variant = expected.contains("active=ORIGINAL");
            assert!(
                expected.starts_with(&format!("{shown} size={size} ")),
                "{expected}"
            );
            assert!(expected.contains("available=TRUE"));
            assert_eq!(variant == meta::ORIGINAL, java_variant, "{shown}");
            assert_eq!(variant.is_empty(), !java_variant, "{shown}");
            assert_eq!(
                app.inbox.save_to("/downloads", link, info),
                "/downloads/Synthetic Pack 21"
            );
        }
    }

    #[test]
    fn every_linkgrabber_overlay_builds_and_layout_prefs_persist() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        let _ = app.view();
        let media_id = meta::MEDIA_BASE + 1;
        for msg in [
            Msg::Editor(true),
            Msg::More,
            Msg::Columns,
            Msg::Menu(Some(Target::Link(3))),
            Msg::Menu(Some(Target::Link(media_id))),
            Msg::Menu(Some(Target::Package("Synthetic Pack 21".into()))),
            Msg::Details(media_id),
            Msg::Sidebar,
            Msg::ResizeStart(Col::Variant),
            Msg::ResizeMove(100.0),
            Msg::ResizeMove(160.0),
        ] {
            let _ = app.update_inbox(msg);
            let _ = app.view();
        }
        assert_eq!(app.inbox.drawer, Some(Drawer::Columns));
        let _ = app.update_inbox(Msg::ResizeEnd);
        for msg in [
            Msg::Sort(Col::Size),
            Msg::Sort(Col::Size),
            Msg::ToggleColumn(Col::Host),
            Msg::ToggleColumn(Col::Name),
        ] {
            let _ = app.update_inbox(msg);
        }
        let prefs = grid::Prefs::load(&app.cli.state);
        assert_eq!(prefs, app.inbox.prefs);
        assert_eq!(prefs.width(Col::Variant), 178);
        assert_eq!(prefs.sort, Some((Col::Size, true)));
        assert!(prefs.hidden.contains(&Col::Host));
        assert!(!prefs.hidden.contains(&Col::Name));
        assert!(!prefs.sidebar);
        let order = app.visible();
        assert_eq!(order.first(), Some(&21));
        let _ = app.view();
    }

    #[test]
    fn selection_filters_and_flatten_never_mix_media_into_native_commands() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        let media_id = meta::MEDIA_BASE + 1;
        let _ = app.update_inbox(Msg::Toggle(2, true));
        let _ = app.update_inbox(Msg::Toggle(media_id, true));
        assert_eq!(
            app.inbox.arguments(Operation::Queue).unwrap(),
            ["add-link", "2"]
        );
        assert_eq!(app.inbox.media_selected(), [1]);
        let catalog = sift::Catalog::new(&app.model.data.links);
        let count = |app: &App| {
            app.model
                .data
                .links
                .iter()
                .filter(|l| app.inbox.matches(l, &catalog.duplicates, ""))
                .count()
        };
        let _ = app.update_inbox(Msg::Kind(sift::Kind::Archive));
        assert_eq!(count(&app), 1);
        let _ = app.update_inbox(Msg::Kind(sift::Kind::All));
        let _ = app.update_inbox(Msg::Availability(sift::Availability::Unavailable));
        assert_eq!(count(&app), 1);
        let _ = app.update_inbox(Msg::Availability(sift::Availability::Unchecked));
        assert_eq!(count(&app), 0);
        let _ = app.update_inbox(Msg::Availability(sift::Availability::All));
        assert_eq!(count(&app), 22);
        let _ = app.update_inbox(Msg::Search("NOTES-21".into()));
        assert_eq!(app.visible(), [21]);
        let _ = app.update_inbox(Msg::Search(String::new()));
        app.model.data.info.get_mut(&5).unwrap().package = Some("Outer/Inner".into());
        app.inbox.sync_info(&app.model.data);
        let link = app.model.data.links[4].clone();
        assert_eq!(
            app.inbox.package_of(&link, app.model.data.info.get(&5)),
            "Outer/Inner"
        );
        let _ = app.update_inbox(Msg::Flatten(true));
        assert_eq!(
            app.inbox.package_of(&link, app.model.data.info.get(&5)),
            "Outer"
        );
        assert_eq!(app.model.data.links.len(), 22);
    }

    #[test]
    fn add_collapses_editor_only_when_nothing_newer_was_typed() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        let _ = app.update_inbox(Msg::Editor(true));
        app.model
            .set_input("https://gofile.io/d/Synth21".into())
            .unwrap();
        let submitted = app.model.collect(Command::Fetch).unwrap();
        let _ = app.added(submitted, Ok(Summary::default()));
        assert!(!app.inbox.editor);
        assert_eq!(app.model.input, "");
        let _ = app.update_inbox(Msg::Editor(true));
        app.model
            .set_input("https://a.test/one.zip".into())
            .unwrap();
        let first = app.model.collect(Command::Fetch).unwrap();
        app.model
            .set_input("https://a.test/two.zip".into())
            .unwrap();
        let _ = app.added(first, Ok(Summary::default()));
        assert!(app.inbox.editor);
        assert_eq!(app.model.input, "https://a.test/two.zip");
        let second = app.model.collect(Command::Fetch).unwrap();
        let _ = app.added(second, Err(Error::GoFileMissing));
        assert!(app.inbox.editor);
        assert_eq!(app.model.error, Some(Error::GoFileMissing));
        assert_eq!(app.model.data.links.len(), 22);
    }

    #[test]
    fn cancel_keeps_saved_rows_and_duplicates_are_flagged_without_removal() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        app.model
            .set_input("https://a.test/one.zip".into())
            .unwrap();
        let _ = app.update_inbox(Msg::Add);
        assert_eq!(app.inbox.adding.len(), 1);
        assert_eq!(app.model.collecting.len(), 1);
        let _ = app.update_inbox(Msg::CancelAdd);
        assert!(!app.model.idle());
        app.model.work = Work::Idle;
        assert!(app.inbox.adding.is_empty());
        assert_eq!(app.model.collecting, Vec::<String>::new());
        assert_eq!(app.model.data.links.len(), 22);
        assert!(app.model.data.jobs.is_empty());
        assert_eq!(app.model.input, "https://a.test/one.zip");
        let first = app.model.data.links[0].clone();
        app.model.data.links.push(Link {
            id: 900,
            name: first.name.clone(),
        });
        app.inbox.sync_links(&[]);
        let before = app.visible().len();
        let dup = app.inbox.catalog(&app.model.data.links).duplicates[&900];
        assert_eq!(
            grid::duplicate_label(&app.model, dup),
            format!(
                "Duplicate of {}",
                grid::display_name(&first, app.model.data.info.get(&first.id))
            )
        );
        let _ = app.update_inbox(Msg::Duplicates(true));
        assert_eq!(app.visible(), [900]);
        let _ = app.update_inbox(Msg::Duplicates(false));
        assert_eq!(app.visible().len(), before);
        assert_eq!(app.model.data.links.len(), 23);
        assert!(app.model.data.jobs.is_empty());
    }

    #[test]
    fn keyboard_moves_extends_and_clears_selection_in_display_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        let _ = app.update_inbox(Msg::Nav(Nav::Move(1), false));
        let first = app.visible()[0];
        assert_eq!(app.inbox.focus, Some(first));
        let _ = app.update_inbox(Msg::Nav(Nav::Move(2), true));
        assert_eq!(app.inbox.selected.len(), 3);
        let _ = app.update_inbox(Msg::Nav(Nav::ConfirmOrOpen, false));
        assert!(app.inbox.details.is_some());
        let _ = app.update_inbox(Msg::Nav(Nav::Escape, false));
        assert!(app.inbox.details.is_none());
        let _ = app.update_inbox(Msg::Nav(Nav::Escape, false));
        assert!(app.inbox.selected.is_empty());
        let _ = app.update_inbox(Msg::Nav(Nav::All, false));
        assert_eq!(app.inbox.selected.len(), 22);
    }
}
