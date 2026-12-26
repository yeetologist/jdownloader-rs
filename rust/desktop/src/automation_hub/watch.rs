use super::{
    AutomationHub, Msg,
    model::{WatchDraft, WatchModeChoice, WatchRootItem},
};
use crate::style::BOLD;
use iced::{
    Alignment::Center,
    Element, Fill,
    widget::{button, column, container, pick_list, row, text, text_input},
};

pub fn view(hub: &AutomationHub) -> Element<'_, Msg> {
    let mut list = column![create_form(&hub.watch_draft)].spacing(10);
    if hub.watch_roots.is_empty() {
        list = list.push(
            text("No watch roots configured. Only explicit local directories are watched.")
                .size(13)
                .style(text::secondary),
        );
    }
    for root in &hub.watch_roots {
        let edit_val = hub.dest_edits.get(&root.id).map_or("", String::as_str);
        list = list.push(root_card(root, edit_val));
    }
    list.into()
}

fn create_form(draft: &WatchDraft) -> Element<'_, Msg> {
    container(
        column![
            row![
                text("Add watched folder").size(15).font(BOLD),
                text("New roots stage in LinkGrabber by default with rules and per-root destination. Self-loops and symlinks are rejected.")
                    .size(12)
                    .style(text::secondary),
            ]
            .spacing(12)
            .align_y(Center),
            row![
                text_input("Absolute watch directory path", &draft.path)
                    .on_input(Msg::WatchPath)
                    .width(280),
                text_input("Per-root destination (optional)", &draft.destination)
                    .on_input(Msg::WatchDestination)
                    .width(240),
                text_input("Processed dir (optional)", &draft.processed)
                    .on_input(Msg::WatchProcessed)
                    .width(200),
            ]
            .spacing(8),
            row![
                pick_list(&WatchModeChoice::ALL[..], Some(draft.mode), Msg::WatchMode),
                text_input("Stability secs", &draft.stability_secs)
                    .on_input(Msg::WatchStability)
                    .width(100),
                button(text("Add watch root").size(13).font(BOLD))
                    .padding([6, 12])
                    .on_press(Msg::WatchAdd),
                button(text("Scan all now").size(13))
                    .padding([6, 12])
                    .style(button::secondary)
                    .on_press(Msg::WatchScanAll),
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

fn root_card<'a>(root: &'a WatchRootItem, edit_val: &'a str) -> Element<'a, Msg> {
    let mode_badge = if root.is_direct_queue() {
        "Legacy Direct Queue"
    } else {
        "LinkGrabber (Confirm)"
    };
    let dest_text = root
        .destination_dir
        .as_deref()
        .unwrap_or("Default destination");
    let proc_text = root.processed_dir.as_deref().unwrap_or("Keep in place");
    let id = root.id;

    let mut actions = row![
        button(text(if root.enabled { "Disable" } else { "Enable" }).size(12))
            .padding([4, 10])
            .style(button::subtle)
            .on_press(Msg::WatchToggle(id, !root.enabled)),
        button(text("Scan now").size(12))
            .padding([4, 10])
            .style(button::secondary)
            .on_press(Msg::WatchScanRoot(id)),
    ]
    .spacing(8)
    .align_y(Center);

    if root.is_direct_queue() {
        actions = actions.push(
            button(text("Migrate to LinkGrabber").size(12).font(BOLD))
                .padding([4, 10])
                .on_press(Msg::WatchSetMode(id, WatchModeChoice::LinkGrabber)),
        );
    } else {
        actions = actions.push(
            button(text("Switch to Direct Queue").size(12))
                .padding([4, 10])
                .style(button::subtle)
                .on_press(Msg::WatchSetMode(id, WatchModeChoice::DirectQueue)),
        );
    }

    actions = actions.push(
        button(text("Remove").size(12))
            .padding([4, 10])
            .style(button::danger)
            .on_press(Msg::WatchRemove(id)),
    );

    container(
        column![
            row![
                text(format!("#{} {}", root.id, root.path))
                    .size(14)
                    .font(BOLD),
                text(mode_badge).size(12),
                text(if root.enabled { "Active" } else { "Paused" })
                    .size(12)
                    .style(text::secondary),
            ]
            .spacing(10)
            .align_y(Center),
            text(format!(
                "Destination: {dest_text} | Processed: {proc_text} | Stability: {}s",
                root.stability_secs
            ))
            .size(12)
            .style(text::secondary),
            actions,
            row![
                text_input("Update per-root destination path", edit_val)
                    .on_input(move |v| Msg::WatchDestDraft(id, v))
                    .width(300),
                button(text("Save destination").size(12))
                    .padding([4, 10])
                    .style(button::subtle)
                    .on_press(Msg::WatchSaveDestination(id)),
                button(text("Clear destination").size(12))
                    .padding([4, 10])
                    .style(button::subtle)
                    .on_press(Msg::WatchClearDestination(id)),
            ]
            .spacing(8)
            .align_y(Center),
        ]
        .spacing(6),
    )
    .style(container::bordered_box)
    .padding(10)
    .width(Fill)
    .into()
}
