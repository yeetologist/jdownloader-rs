use super::{
    ActiveWindow, DstAmbiguousPolicy, DstGapPolicy, DstPolicy, GRACE_SECS, MissedRunPolicy,
    ScheduleEntry, Trigger, Weekday, parse_timezone,
};
use chrono::{DateTime, Datelike, Duration, LocalResult, NaiveDate, TimeZone, Timelike, Utc};
use chrono_tz::Tz;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DueRun {
    pub slot_key: String,
    pub scheduled_at: DateTime<Utc>,
    pub was_missed: bool,
}

#[must_use]
pub fn window_contains(window: &ActiveWindow, instant: DateTime<Utc>, tz: Tz) -> bool {
    let local = instant.with_timezone(&tz);
    let current = u16::from(u8::try_from(local.hour()).unwrap_or(0)) * 60
        + u16::from(u8::try_from(local.minute()).unwrap_or(0));
    let start = u16::from(window.start_hour) * 60 + u16::from(window.start_minute);
    let end = u16::from(window.end_hour) * 60 + u16::from(window.end_minute);
    if start < end {
        if current < start || current >= end {
            return false;
        }
        return day_allowed(
            window.days.as_deref(),
            Weekday::from_chrono(local.weekday()),
        );
    }
    if current >= start {
        return day_allowed(
            window.days.as_deref(),
            Weekday::from_chrono(local.weekday()),
        );
    }
    if current < end {
        let prev_day = (local.date_naive() - Duration::days(1)).weekday();
        return day_allowed(window.days.as_deref(), Weekday::from_chrono(prev_day));
    }
    false
}

fn day_allowed(days: Option<&[Weekday]>, day: Weekday) -> bool {
    days.is_none_or(|allowed| allowed.contains(&day))
}

fn resolve_local(
    tz: Tz,
    date: NaiveDate,
    hour: u8,
    minute: u8,
    dst: DstPolicy,
) -> Option<DateTime<Utc>> {
    let naive = date.and_hms_opt(u32::from(hour), u32::from(minute), 0)?;
    match tz.from_local_datetime(&naive) {
        LocalResult::Single(dt) => Some(dt.with_timezone(&Utc)),
        LocalResult::Ambiguous(earliest, latest) => Some(match dst.ambiguous {
            DstAmbiguousPolicy::Earliest => earliest.with_timezone(&Utc),
            DstAmbiguousPolicy::Latest => latest.with_timezone(&Utc),
        }),
        LocalResult::None => match dst.gap {
            DstGapPolicy::Skip => None,
            DstGapPolicy::NextValid => {
                for offset in 1..=180_i64 {
                    let shifted = naive + Duration::minutes(offset);
                    match tz.from_local_datetime(&shifted) {
                        LocalResult::Single(dt) => return Some(dt.with_timezone(&Utc)),
                        LocalResult::Ambiguous(earliest, _) => {
                            return Some(earliest.with_timezone(&Utc));
                        }
                        LocalResult::None => {}
                    }
                }
                None
            }
        },
    }
}

fn apply_missed_policy(
    slot_key: String,
    scheduled_at: DateTime<Utc>,
    now: DateTime<Utc>,
    missed: MissedRunPolicy,
) -> Option<DueRun> {
    let delay = (now - scheduled_at).num_seconds();
    if delay < 0 {
        return None;
    }
    if delay <= GRACE_SECS {
        return Some(DueRun {
            slot_key,
            scheduled_at,
            was_missed: false,
        });
    }
    match missed {
        MissedRunPolicy::Skip => None,
        MissedRunPolicy::RunOnceIfMissed { max_delay_secs } => {
            let within = max_delay_secs
                .is_none_or(|limit| u64::try_from(delay).is_ok_and(|elapsed| elapsed <= limit));
            within.then_some(DueRun {
                slot_key,
                scheduled_at,
                was_missed: true,
            })
        }
    }
}

fn allowed_in_window(entry: &ScheduleEntry, instant: DateTime<Utc>, tz: Tz) -> bool {
    entry
        .window
        .as_ref()
        .is_none_or(|window| window_contains(window, instant, tz))
}

#[must_use]
pub fn evaluate_entry(entry: &ScheduleEntry, now: DateTime<Utc>, boot_id: &str) -> Option<DueRun> {
    if !entry.enabled {
        return None;
    }
    let tz = parse_timezone(&entry.timezone).ok()?;
    let anchor = entry.last_evaluated_at.unwrap_or(entry.created_at);
    if now < anchor {
        return None;
    }
    match &entry.trigger {
        Trigger::Startup => {
            if !allowed_in_window(entry, now, tz) {
                return None;
            }
            Some(DueRun {
                slot_key: format!("startup:{boot_id}"),
                scheduled_at: now,
                was_missed: false,
            })
        }
        Trigger::Once { at_utc } => eval_once(entry, *at_utc, anchor, now, tz),
        Trigger::Daily { hour, minute } => {
            eval_calendar(entry, None, *hour, *minute, anchor, now, tz)
        }
        Trigger::Weekly { days, hour, minute } => eval_calendar(
            entry,
            Some(days.as_slice()),
            *hour,
            *minute,
            anchor,
            now,
            tz,
        ),
        Trigger::Interval {
            start_utc,
            every_secs,
        } => eval_interval(entry, *start_utc, *every_secs, anchor, now, tz),
    }
}

fn eval_once(
    entry: &ScheduleEntry,
    at_utc: DateTime<Utc>,
    anchor: DateTime<Utc>,
    now: DateTime<Utc>,
    tz: Tz,
) -> Option<DueRun> {
    if at_utc > now {
        return None;
    }
    let include = if entry.last_evaluated_at.is_none() {
        true
    } else {
        at_utc > anchor
    };
    if !include || !allowed_in_window(entry, at_utc, tz) {
        return None;
    }
    let slot_key = format!("once:{}", at_utc.timestamp());
    apply_missed_policy(slot_key, at_utc, now, entry.missed)
}

fn eval_calendar(
    entry: &ScheduleEntry,
    days: Option<&[Weekday]>,
    hour: u8,
    minute: u8,
    anchor: DateTime<Utc>,
    now: DateTime<Utc>,
    tz: Tz,
) -> Option<DueRun> {
    let start_date = (anchor - Duration::days(1)).with_timezone(&tz).date_naive();
    let end_date = (now + Duration::days(1)).with_timezone(&tz).date_naive();
    let max_days = 400_i64;
    let effective_start = if (end_date - start_date).num_days() > max_days {
        end_date - Duration::days(max_days)
    } else {
        start_date
    };
    let mut latest: Option<(String, DateTime<Utc>)> = None;
    let mut day = effective_start;
    while day <= end_date {
        if day_allowed(days, Weekday::from_chrono(day.weekday()))
            && let Some(scheduled_at) = resolve_local(tz, day, hour, minute, entry.dst)
        {
            let after_anchor = if entry.last_evaluated_at.is_none() {
                scheduled_at >= anchor
            } else {
                scheduled_at > anchor
            };
            if after_anchor && scheduled_at <= now && allowed_in_window(entry, scheduled_at, tz) {
                let key = format!(
                    "local:{day}T{hour:02}:{minute:02}:{}",
                    entry.timezone.trim()
                );
                if latest.as_ref().is_none_or(|(_, prev)| scheduled_at > *prev) {
                    latest = Some((key, scheduled_at));
                }
            }
        }
        day += Duration::days(1);
    }
    let (slot_key, scheduled_at) = latest?;
    apply_missed_policy(slot_key, scheduled_at, now, entry.missed)
}

fn eval_interval(
    entry: &ScheduleEntry,
    start_utc: DateTime<Utc>,
    every_secs: u64,
    anchor: DateTime<Utc>,
    now: DateTime<Utc>,
    tz: Tz,
) -> Option<DueRun> {
    if every_secs == 0 || now < start_utc {
        return None;
    }
    let elapsed = u64::try_from((now - start_utc).num_seconds()).ok()?;
    let idx = elapsed / every_secs;
    let offset = i64::try_from(idx.checked_mul(every_secs)?).ok()?;
    let scheduled_at = start_utc + Duration::seconds(offset);
    let after_anchor = if entry.last_evaluated_at.is_none() {
        scheduled_at >= anchor
    } else {
        scheduled_at > anchor
    };
    if !after_anchor || !allowed_in_window(entry, scheduled_at, tz) {
        return None;
    }
    let slot_key = format!("interval:{idx}");
    apply_missed_policy(slot_key, scheduled_at, now, entry.missed)
}

#[must_use]
pub fn next_run_at(entry: &ScheduleEntry, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    if !entry.enabled {
        return None;
    }
    let tz = parse_timezone(&entry.timezone).ok()?;
    match &entry.trigger {
        Trigger::Startup => None,
        Trigger::Once { at_utc } => next_once(entry, *at_utc, now, tz),
        Trigger::Daily { hour, minute } => next_calendar(entry, None, *hour, *minute, now, tz),
        Trigger::Weekly { days, hour, minute } => {
            next_calendar(entry, Some(days.as_slice()), *hour, *minute, now, tz)
        }
        Trigger::Interval {
            start_utc,
            every_secs,
        } => next_interval(entry, *start_utc, *every_secs, now, tz),
    }
}

fn next_once(
    entry: &ScheduleEntry,
    at_utc: DateTime<Utc>,
    now: DateTime<Utc>,
    tz: Tz,
) -> Option<DateTime<Utc>> {
    let slot_key = format!("once:{}", at_utc.timestamp());
    if entry.last_slot_key.as_deref() == Some(slot_key.as_str()) {
        return None;
    }
    if !allowed_in_window(entry, at_utc, tz) {
        return None;
    }
    if at_utc >= now {
        return Some(at_utc);
    }
    apply_missed_policy(slot_key, at_utc, now, entry.missed).map(|due| due.scheduled_at)
}

fn next_calendar(
    entry: &ScheduleEntry,
    days: Option<&[Weekday]>,
    hour: u8,
    minute: u8,
    now: DateTime<Utc>,
    tz: Tz,
) -> Option<DateTime<Utc>> {
    let start_date = (now - Duration::days(1)).with_timezone(&tz).date_naive();
    for offset in 0..=15_i64 {
        let day = start_date + Duration::days(offset);
        if !day_allowed(days, Weekday::from_chrono(day.weekday())) {
            continue;
        }
        let Some(scheduled_at) = resolve_local(tz, day, hour, minute, entry.dst) else {
            continue;
        };
        if scheduled_at < now || !allowed_in_window(entry, scheduled_at, tz) {
            continue;
        }
        let key = format!(
            "local:{day}T{hour:02}:{minute:02}:{}",
            entry.timezone.trim()
        );
        if entry.last_slot_key.as_deref() == Some(key.as_str()) {
            continue;
        }
        return Some(scheduled_at);
    }
    None
}

fn next_interval(
    entry: &ScheduleEntry,
    start_utc: DateTime<Utc>,
    every_secs: u64,
    now: DateTime<Utc>,
    tz: Tz,
) -> Option<DateTime<Utc>> {
    if every_secs == 0 {
        return None;
    }
    let start_idx = if now <= start_utc {
        0_u64
    } else {
        let elapsed = u64::try_from((now - start_utc).num_seconds()).ok()?;
        let base = elapsed / every_secs;
        let rem = elapsed % every_secs;
        if rem == 0 { base } else { base.checked_add(1)? }
    };
    for step in 0..4096_u64 {
        let idx = start_idx.checked_add(step)?;
        let offset = i64::try_from(idx.checked_mul(every_secs)?).ok()?;
        let candidate = start_utc + Duration::seconds(offset);
        let key = format!("interval:{idx}");
        if entry.last_slot_key.as_deref() == Some(key.as_str()) {
            continue;
        }
        if allowed_in_window(entry, candidate, tz) {
            return Some(candidate);
        }
    }
    None
}
