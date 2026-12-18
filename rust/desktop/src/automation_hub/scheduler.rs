use super::{
    AutomationHub, Msg,
    model::{MissedPolicyChoice, ScheduleActionKind, ScheduleDraft, ScheduleItem, TriggerKind},
};
use crate::style::BOLD;
use iced::{
    Alignment::Center,
    Element, Fill,
    widget::{button, column, container, pick_list, row, text, text_input},
};

pub fn view(hub: &AutomationHub) -> Element<'_, Msg> {
    let mut list = column![create_form(&hub.schedule_draft)].spacing(10);
    if hub.schedules.is_empty() {
        list = list.push(
            text("No schedules configured. Add a timed rule above to automate queue actions or speed profiles.")
                .size(13)
                .style(text::secondary),
        );
    }
    for item in &hub.schedules {
        list = list.push(schedule_card(item));
    }
    list.into()
}

fn create_form(draft: &ScheduleDraft) -> Element<'_, Msg> {
    let trigger_hint = match draft.trigger {
        TriggerKind::Daily | TriggerKind::Weekly => "HH:MM (e.g. 23:00)",
        TriggerKind::Interval => "Seconds (e.g. 3600)",
        TriggerKind::Once => "UTC RFC3339 (e.g. 2099-08-01T08:00:00Z)",
        TriggerKind::Startup => "Runs on daemon boot",
    };
    let mut trigger_row = row![
        pick_list(
            &TriggerKind::ALL[..],
            Some(draft.trigger),
            Msg::SchedTrigger
        ),
        text_input("Timezone (IANA, e.g. UTC)", &draft.timezone)
            .on_input(Msg::SchedTimezone)
            .width(200),
    ]
    .spacing(8)
    .align_y(Center);
    if draft.trigger != TriggerKind::Startup {
        trigger_row = trigger_row.push(
            text_input(trigger_hint, &draft.time_or_param)
                .on_input(Msg::SchedTimeParam)
                .width(240),
        );
    }
    if draft.trigger == TriggerKind::Weekly {
        trigger_row = trigger_row.push(
            text_input("Days (mon,tue,...)", &draft.days)
                .on_input(Msg::SchedDays)
                .width(180),
        );
    }

    container(
        column![
            row![
                text("New timed schedule").size(15).font(BOLD),
                text("Daemon evaluates IANA timezones, DST rules, and missed-run policy.")
                    .size(12)
                    .style(text::secondary),
            ]
            .spacing(12)
            .align_y(Center),
            row![
                text_input("Schedule name", &draft.name)
                    .on_input(Msg::SchedName)
                    .width(220),
                button(text("Add schedule").size(13).font(BOLD))
                    .padding([6, 12])
                    .on_press(Msg::SchedAdd),
                button(text("Run tick now").size(13))
                    .padding([6, 12])
                    .style(button::secondary)
                    .on_press(Msg::SchedTick),
            ]
            .spacing(8)
            .align_y(Center),
            trigger_row,
            action_row(draft),
        ]
        .spacing(8),
    )
    .style(container::bordered_box)
    .padding(12)
    .width(Fill)
    .into()
}

fn action_row(draft: &ScheduleDraft) -> Element<'_, Msg> {
    let mut controls = row![
        pick_list(
            &ScheduleActionKind::ALL[..],
            Some(draft.action),
            Msg::SchedAction
        ),
        pick_list(
            &MissedPolicyChoice::ALL[..],
            Some(draft.missed),
            Msg::SchedMissed
        ),
    ]
    .spacing(8)
    .align_y(Center);

    if draft.missed == MissedPolicyChoice::RunOnce {
        controls = controls.push(
            text_input("Max delay secs", &draft.max_delay)
                .on_input(Msg::SchedMaxDelay)
                .width(120),
        );
    }
    match draft.action {
        ScheduleActionKind::SetSpeedLimit => {
            controls = controls.push(
                text_input("Rate (e.g. 512K)", &draft.action_param)
                    .on_input(Msg::SchedActionParam)
                    .width(150),
            );
        }
        ScheduleActionKind::ApplySpeedProfile => {
            controls = controls.push(
                text_input("Profile name (Insights)", &draft.action_param)
                    .on_input(Msg::SchedActionParam)
                    .width(190),
            );
        }
        ScheduleActionKind::Notify => {
            controls = controls
                .push(
                    text_input("Title", &draft.action_param)
                        .on_input(Msg::SchedActionParam)
                        .width(140),
                )
                .push(
                    text_input("Message", &draft.action_message)
                        .on_input(Msg::SchedActionMessage)
                        .width(180),
                );
        }
        _ => {}
    }
    controls.into()
}

fn schedule_card(item: &ScheduleItem) -> Element<'_, Msg> {
    let next_label = item.next_run_at.as_deref().unwrap_or(if item.enabled {
        "On daemon boot / none"
    } else {
        "Disabled"
    });
    let last_label = item.last_run_at.as_deref().unwrap_or("Never");
    let toggle_label = if item.enabled { "Disable" } else { "Enable" };
    container(
        column![
            row![
                text(format!("#{} {}", item.id, item.name))
                    .size(14)
                    .font(BOLD),
                text(if item.enabled { "Enabled" } else { "Disabled" }).size(12),
                text(format!("TZ: {}", item.timezone))
                    .size(12)
                    .style(text::secondary),
                text(format!("Missed: {}", item.missed_summary()))
                    .size(12)
                    .style(text::secondary),
                button(text(toggle_label).size(12))
                    .padding([4, 10])
                    .style(button::subtle)
                    .on_press(Msg::SchedToggle(item.id, !item.enabled)),
                button(text("Remove").size(12))
                    .padding([4, 10])
                    .style(button::danger)
                    .on_press(Msg::SchedRemove(item.id)),
            ]
            .spacing(10)
            .align_y(Center),
            text(format!(
                "{} -> {} | Next: {} | Last: {}",
                item.trigger_summary(),
                item.action_summary(),
                next_label,
                last_label
            ))
            .size(12)
            .style(text::secondary),
        ]
        .spacing(4),
    )
    .style(container::bordered_box)
    .padding(10)
    .width(Fill)
    .into()
}
