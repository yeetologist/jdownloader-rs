use super::{AutomationHub, Msg, model::HistoryFilter};
use crate::style::BOLD;
use iced::{
    Alignment::Center,
    Element, Fill,
    widget::{button, column, container, row, text},
};

pub fn view(hub: &AutomationHub) -> Element<'_, Msg> {
    let filter_bar = row![
        filter_btn(hub.history_filter, HistoryFilter::All, "All"),
        filter_btn(hub.history_filter, HistoryFilter::Scheduler, "Scheduler"),
        filter_btn(
            hub.history_filter,
            HistoryFilter::FolderWatch,
            "Folder Watch"
        ),
        filter_btn(hub.history_filter, HistoryFilter::EventRules, "Event Rules"),
    ]
    .spacing(8)
    .align_y(Center);

    let mut content = column![
        row![
            text("Safe Automation History").size(15).font(BOLD),
            text("Sanitized execution records without credentials, tokens, or scripts.")
                .size(12)
                .style(text::secondary),
        ]
        .spacing(12)
        .align_y(Center),
        filter_bar,
    ]
    .spacing(10);

    if matches!(
        hub.history_filter,
        HistoryFilter::All | HistoryFilter::Scheduler
    ) {
        content = content.push(scheduler_history(hub));
    }
    if matches!(
        hub.history_filter,
        HistoryFilter::All | HistoryFilter::FolderWatch
    ) {
        content = content.push(watch_history(hub));
    }
    if matches!(
        hub.history_filter,
        HistoryFilter::All | HistoryFilter::EventRules
    ) {
        content = content.push(rules_history(hub));
    }
    content.into()
}

fn scheduler_history(hub: &AutomationHub) -> Element<'_, Msg> {
    let mut col = column![text("Scheduler runs").size(14).font(BOLD)].spacing(6);
    if hub.schedule_runs.is_empty() {
        col = col.push(
            text("No schedule runs recorded.")
                .size(12)
                .style(text::secondary),
        );
    }
    for run in hub.schedule_runs.iter().rev().take(40) {
        col = col.push(line_box(format!(
            "#{} schedule={} [{}] {} — {} ({})",
            run.id, run.schedule_id, run.status, run.executed_at, run.detail, run.slot_key
        )));
    }
    if !hub.schedule_notes.is_empty() {
        col = col.push(text("Schedule notifications").size(14).font(BOLD));
        for note in hub.schedule_notes.iter().rev().take(20) {
            col = col.push(line_box(format!(
                "#{} schedule={} [{}] {}: {}",
                note.id, note.schedule_id, note.created_at, note.title, note.message
            )));
        }
    }
    col.into()
}

fn watch_history(hub: &AutomationHub) -> Element<'_, Msg> {
    let mut col = column![
        text("Folder Watch imports & diagnostics")
            .size(14)
            .font(BOLD)
    ]
    .spacing(6);
    if hub.watch_imports.is_empty() {
        col = col.push(
            text("No Folder Watch imports recorded.")
                .size(12)
                .style(text::secondary),
        );
    }
    for rec in hub.watch_imports.iter().rev().take(40) {
        col = col.push(line_box(format!(
            "#{} root={} [{}] {} | imported={} dups={} unsupported={} | {} ({})",
            rec.id,
            rec.root_id,
            rec.status,
            rec.created_at,
            rec.imported_count,
            rec.skipped_duplicates,
            rec.unsupported.len(),
            rec.source_path,
            rec.diagnostics
        )));
    }
    col.into()
}

fn rules_history(hub: &AutomationHub) -> Element<'_, Msg> {
    let mut col = column![text("Event Rule audit log").size(14).font(BOLD)].spacing(6);
    if hub.rule_audit.is_empty() {
        col = col.push(
            text("No event rule executions recorded.")
                .size(12)
                .style(text::secondary),
        );
    }
    for rec in hub.rule_audit.iter().rev().take(40) {
        col = col.push(line_box(format!(
            "ts={} rule={} [{}] {}",
            rec.timestamp_unix_secs, rec.rule_id, rec.status, rec.detail
        )));
    }
    col.into()
}

fn line_box(label: String) -> Element<'static, Msg> {
    container(text(label).size(12))
        .style(container::bordered_box)
        .padding(8)
        .width(Fill)
        .into()
}

fn filter_btn(
    current: HistoryFilter,
    target: HistoryFilter,
    label: &'static str,
) -> Element<'static, Msg> {
    button(text(label).size(12).font(BOLD))
        .padding([5, 10])
        .style(if current == target {
            button::primary
        } else {
            button::subtle
        })
        .on_press(Msg::HistoryFilter(target))
        .into()
}
