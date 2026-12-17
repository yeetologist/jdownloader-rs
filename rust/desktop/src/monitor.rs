use crate::{App, Message, model::Job};
use iced::{
    Alignment::{Center, End},
    Element, Fill, Theme,
    widget::{Space, column, container, row, text},
};
use std::{
    collections::{BTreeMap, VecDeque},
    path::Path,
};

pub const SEGMENT: u64 = 1 << 20;
const SAMPLES: usize = 60;
const CELLS: u64 = 48;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Transfer {
    pub done: u64,
    pub total: Option<u64>,
    pub speed: u64,
    pub eta: Option<u64>,
}

impl Transfer {
    pub fn parse(detail: &str) -> Option<Self> {
        let (bytes, rest) = detail.split_once(" bytes (")?;
        let (done, total) = bytes.split_once('/')?;
        let (speed, rest) = rest.split_once(" B/s, ETA ")?;
        let eta = rest.strip_suffix(')')?;
        Some(Self {
            done: done.parse().ok()?,
            total: if total == "--" {
                None
            } else {
                Some(total.parse().ok()?)
            },
            speed: speed.parse().unwrap_or_default(),
            eta: eta.strip_suffix('s').and_then(|s| s.parse().ok()),
        })
    }

    fn remaining(self) -> Option<u64> {
        self.total.map(|total| total.saturating_sub(self.done))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Segments {
    pub done: Vec<bool>,
}

impl Segments {
    pub fn scan(dir: &Path, transfer: Transfer) -> Self {
        let Some(total) = transfer.total.filter(|&t| t > 0) else {
            return Self::default();
        };
        let count = usize::try_from(total.div_ceil(SEGMENT)).unwrap_or(usize::MAX);
        if count > 1 << 20 {
            return Self::default();
        }
        let mut done = vec![false; count];
        let mut cached = false;
        if !dir.as_os_str().is_empty()
            && let Ok(entries) = std::fs::read_dir(dir.join("segments"))
        {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(offset) = name
                    .to_str()
                    .and_then(|n| n.strip_suffix(".chunk"))
                    .filter(|o| o.len() == 16)
                    .and_then(|o| u64::from_str_radix(o, 16).ok())
                else {
                    continue;
                };
                let index = usize::try_from(offset / SEGMENT).unwrap_or(usize::MAX);
                if offset % SEGMENT == 0
                    && entry.metadata().is_ok_and(|m| m.is_file() && m.len() > 32)
                    && let Some(cell) = done.get_mut(index)
                {
                    *cell = true;
                    cached = true;
                }
            }
        }
        if !cached {
            let prefix = if transfer.done >= total {
                count
            } else {
                usize::try_from(transfer.done / SEGMENT).unwrap_or(count)
            };
            done.iter_mut().take(prefix).for_each(|cell| *cell = true);
        }
        Self { done }
    }

    pub fn finished(&self) -> usize {
        self.done.iter().filter(|&&d| d).count()
    }

    pub fn cells(&self) -> Vec<u16> {
        let len = self.done.len() as u64;
        if len == 0 {
            return Vec::new();
        }
        let cells = len.min(CELLS);
        (0..cells)
            .map(|cell| {
                let first = usize::try_from(cell * len / cells).unwrap_or_default();
                let last = usize::try_from((cell + 1) * len / cells).unwrap_or_default();
                let group = &self.done[first..last.max(first + 1).min(self.done.len())];
                let finished = group.iter().filter(|&&d| d).count();
                u16::try_from(finished * 1000 / group.len().max(1)).unwrap_or(1000)
            })
            .collect()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Track {
    pub history: VecDeque<u64>,
    pub transfer: Transfer,
    pub segments: Segments,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Disk {
    pub free: u64,
    pub total: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub active: usize,
    pub speed: u64,
    pub peak: u64,
    pub average: u64,
    pub session: u64,
    pub remaining: u64,
    pub unknown: usize,
    pub eta: Option<u64>,
}

#[derive(Debug, Default)]
pub struct Monitor {
    speed: VecDeque<u64>,
    jobs: BTreeMap<u64, Track>,
    peak: u64,
    session: u64,
    disk: Option<Disk>,
}

fn push(history: &mut VecDeque<u64>, value: u64) {
    if history.len() == SAMPLES {
        history.pop_front();
    }
    history.push_back(value);
}

impl Monitor {
    pub fn record(&mut self, jobs: &BTreeMap<u64, Job>, state: &Path, connections: u16) {
        self.jobs
            .retain(|id, _| jobs.get(id).is_some_and(|j| j.state == "Running"));
        let mut total = 0u64;
        let mut active = false;
        for job in jobs.values().filter(|j| j.state == "Running") {
            let Some(transfer) = Transfer::parse(&job.detail) else {
                continue;
            };
            active = true;
            let track = self.jobs.entry(job.id).or_default();
            if transfer.done > track.transfer.done && !track.history.is_empty() {
                self.session = self
                    .session
                    .saturating_add(transfer.done - track.transfer.done);
            }
            push(&mut track.history, transfer.speed);
            track.transfer = transfer;
            track.segments = if connections > 1 {
                Segments::scan(&state.join(job.id.to_string()), transfer)
            } else {
                Segments::scan(Path::new(""), transfer)
            };
            total = total.saturating_add(transfer.speed);
        }
        if active || self.speed.back().is_some_and(|&s| s > 0) {
            push(&mut self.speed, total);
        }
        self.peak = self.peak.max(total);
        self.disk = fs4::available_space(state)
            .and_then(|free| {
                Ok(Disk {
                    free,
                    total: fs4::total_space(state)?,
                })
            })
            .ok();
    }

    pub fn track(&self, id: u64) -> Option<&Track> {
        self.jobs.get(&id)
    }

    pub fn stats(&self, jobs: &BTreeMap<u64, Job>) -> Stats {
        let mut stats = Stats {
            active: self.jobs.len(),
            speed: self.speed.back().copied().unwrap_or_default(),
            peak: self.peak,
            session: self.session,
            ..Stats::default()
        };
        let window: Vec<u64> = self.speed.iter().rev().take(10).copied().collect();
        stats.average = window.iter().sum::<u64>() / (window.len().max(1) as u64);
        for job in jobs.values() {
            match job.state.as_str() {
                "Running" => match self.jobs.get(&job.id).and_then(|t| t.transfer.remaining()) {
                    Some(left) => stats.remaining = stats.remaining.saturating_add(left),
                    None => stats.unknown += 1,
                },
                "Queued" | "Paused" => stats.unknown += 1,
                _ => (),
            }
        }
        if stats.average > 0 && stats.unknown == 0 {
            stats.eta = Some(stats.remaining.div_ceil(stats.average));
        }
        stats
    }
}

pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut unit = 0;
    let mut scaled = u128::from(bytes) * 10;
    while scaled >= 10 * 1024 && unit < UNITS.len() - 1 {
        scaled /= 1024;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{}.{} {}", scaled / 10, scaled % 10, UNITS[unit])
    }
}

pub fn duration(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m {:02}s", seconds / 60, seconds % 60),
        _ => format!("{}h {:02}m", seconds / 3600, seconds % 3600 / 60),
    }
}

fn height(value: u64, peak: u64, max: f32) -> f32 {
    let permille =
        u16::try_from(u128::from(value.min(peak)) * 1000 / u128::from(peak.max(1))).unwrap_or(1000);
    (f32::from(permille) * max / 1000.).max(1.)
}

pub fn graph<'a>(history: &VecDeque<u64>, max: f32) -> Element<'a, Message> {
    let peak = history.iter().copied().max().unwrap_or_default();
    let mut bars = row![].spacing(1).height(max).align_y(End);
    for _ in history.len()..SAMPLES {
        bars = bars.push(Space::new().width(Fill).height(1));
    }
    for &value in history {
        bars = bars.push(
            container(Space::new().width(Fill).height(height(value, peak, max))).style(
                |theme: &Theme| container::background(theme.extended_palette().primary.base.color),
            ),
        );
    }
    container(bars)
        .padding(4)
        .width(Fill)
        .style(container::bordered_box)
        .into()
}

pub fn strip<'a>(segments: &Segments) -> Element<'a, Message> {
    let mut cells = row![].spacing(2).height(10);
    for fill in segments.cells() {
        cells = cells.push(container(Space::new().width(Fill).height(10)).style(
            move |theme: &Theme| {
                let colors = theme.extended_palette();
                container::background(match fill {
                    1000 => colors.success.base.color,
                    0 => colors.background.strong.color,
                    _ => colors.primary.weak.color,
                })
            },
        ));
    }
    cells.width(Fill).into()
}

fn stat(label: &str, value: String) -> Element<'_, Message> {
    container(column![text(label).size(11), text(value).size(16)].spacing(2))
        .padding([6, 10])
        .style(container::rounded_box)
        .into()
}

pub fn connections(track: &Track, limit: u16) -> String {
    format!(
        "Limit: {limit} connections · {}/{} segments",
        track.segments.finished(),
        track.segments.done.len()
    )
}

impl App {
    fn limit(&self) -> u16 {
        self.cli.defaults.connections()
    }

    pub fn job_monitor(&self, id: u64) -> Option<Element<'_, Message>> {
        let track = self.monitor.track(id)?;
        let t = track.transfer;
        let mut body = column![
            text("Live transfer").size(11),
            graph(&track.history, 36.),
            text(format!(
                "{}/s · ETA {}",
                size(t.speed),
                t.eta.map_or_else(|| "--".into(), duration)
            ))
            .size(12),
        ]
        .spacing(4);
        if !track.segments.done.is_empty() {
            body = body
                .push(strip(&track.segments))
                .push(text(connections(track, self.limit())).size(12));
        }
        Some(body.into())
    }

    pub fn monitor_panel(&self) -> Element<'_, Message> {
        let jobs = &self.model.data.jobs;
        let s = self.monitor.stats(jobs);
        let eta = match (s.eta, s.active) {
            (_, 0) => "Idle".into(),
            (Some(eta), _) => duration(eta),
            (None, _) => "Unknown".into(),
        };
        let mut stats = row![
            stat("Active", s.active.to_string()),
            stat("Speed", format!("{}/s", size(s.speed))),
            stat("Average", format!("{}/s", size(s.average))),
            stat("Peak", format!("{}/s", size(s.peak))),
            stat("This session", size(s.session)),
            stat("Remaining", size(s.remaining)),
            stat("Queue ETA", eta),
        ]
        .spacing(8);
        if let Some(disk) = self.monitor.disk {
            stats = stats.push(stat(
                "Free in state folder",
                format!("{} of {}", size(disk.free), size(disk.total)),
            ));
        }
        let mut panel = column![
            text("Live monitor").size(20),
            stats.wrap(),
            graph(&self.monitor.speed, 64.)
        ]
        .spacing(10);
        if self.monitor.disk.is_some_and(|d| d.free < s.remaining) {
            panel = panel.push(
                container(text("Remaining bytes exceed free space on the state volume.").size(14))
                    .padding([6, 10])
                    .style(container::danger),
            );
        }
        for (id, track) in &self.monitor.jobs {
            let name = jobs.get(id).map_or("", |j| j.name.as_str());
            let mut item = column![
                row![
                    text(format!("#{id}")).width(60),
                    text(name).width(Fill).shaping(text::Shaping::Advanced),
                    text(format!("{}/s", size(track.transfer.speed))),
                ]
                .spacing(8)
                .align_y(Center),
                graph(&track.history, 24.),
            ]
            .spacing(4);
            if !track.segments.done.is_empty() {
                item = item
                    .push(strip(&track.segments))
                    .push(text(connections(track, self.limit())).size(12));
            }
            panel = panel.push(container(item).padding(8).style(container::rounded_box));
        }
        panel.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(id: u64, detail: &str) -> Job {
        Job::parse(&format!("{id} Running {detail}"), true).unwrap()
    }

    #[test]
    fn parses_cli_snapshot_detail() {
        let t = Transfer::parse("5/10 bytes (2 B/s, ETA 3s)").unwrap();
        assert_eq!(
            t,
            Transfer {
                done: 5,
                total: Some(10),
                speed: 2,
                eta: Some(3)
            }
        );
        let t = Transfer::parse("5/-- bytes (0 B/s, ETA --)").unwrap();
        assert_eq!((t.total, t.eta), (None, None));
        assert!(Transfer::parse("garbage").is_none());
    }

    #[test]
    fn scans_cached_segments_and_falls_back_to_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("segments");
        std::fs::create_dir(&cache).unwrap();
        for offset in [0, 2 * SEGMENT] {
            std::fs::write(cache.join(format!("{offset:016x}.chunk")), [0; 40]).unwrap();
        }
        std::fs::write(cache.join(".pending-abcdef"), [0; 40]).unwrap();
        std::fs::write(cache.join(format!("{:016x}.chunk", 5)), [0; 40]).unwrap();
        let transfer = Transfer {
            done: 2 * SEGMENT,
            total: Some(3 * SEGMENT + 1),
            ..Transfer::default()
        };
        let segments = Segments::scan(dir.path(), transfer);
        assert_eq!(segments.done, [true, false, true, false]);
        assert_eq!(segments.cells(), [1000, 0, 1000, 0]);
        let prefix = Segments::scan(&dir.path().join("none"), transfer);
        assert_eq!(prefix.done, [true, true, false, false]);
        let wide = Segments {
            done: (0..96).map(|i| i < 49).collect(),
        };
        let cells = wide.cells();
        assert_eq!(
            (cells.len(), cells[0], cells[24], cells[47]),
            (48, 1000, 500, 0)
        );
    }

    #[test]
    fn aggregates_history_session_bytes_and_eta() {
        let dir = tempfile::tempdir().unwrap();
        let mut monitor = Monitor::default();
        let mut jobs = BTreeMap::new();
        jobs.insert(1, running(1, "100/1000 bytes (100 B/s, ETA 9s)"));
        jobs.insert(2, running(2, "0/500 bytes (50 B/s, ETA 10s)"));
        monitor.record(&jobs, dir.path(), 1);
        jobs.insert(1, running(1, "300/1000 bytes (200 B/s, ETA 4s)"));
        jobs.insert(2, running(2, "100/500 bytes (100 B/s, ETA 4s)"));
        monitor.record(&jobs, dir.path(), 1);
        let s = monitor.stats(&jobs);
        assert_eq!((s.active, s.speed, s.peak, s.session), (2, 300, 300, 300));
        assert_eq!((s.average, s.remaining, s.eta), (225, 1100, Some(5)));
        assert!(monitor.disk.is_some_and(|d| d.total >= d.free));
        jobs.insert(3, Job::parse("3 Queued x", false).unwrap());
        assert_eq!(monitor.stats(&jobs).eta, None);
        jobs.clear();
        monitor.record(&jobs, dir.path(), 1);
        monitor.record(&jobs, dir.path(), 1);
        let s = monitor.stats(&jobs);
        assert_eq!((s.active, s.speed, monitor.speed.len()), (0, 0, 3));
        for _ in 0..80 {
            monitor.record(
                &[(1, running(1, "1/2 bytes (1 B/s, ETA 1s)"))].into(),
                dir.path(),
                1,
            );
        }
        assert_eq!(monitor.speed.len(), SAMPLES);
        assert_eq!(monitor.track(1).unwrap().history.len(), SAMPLES);
    }

    #[test]
    fn formats_sizes_durations_and_connections() {
        assert_eq!(size(512), "512 B");
        assert_eq!(size(1536), "1.5 KiB");
        assert_eq!(size(u64::MAX), "16777215.9 TiB");
        assert_eq!(duration(59), "59s");
        assert_eq!(duration(61), "1m 01s");
        assert_eq!(duration(7260), "2h 01m");
        let track = Track {
            segments: Segments {
                done: vec![true, true, false],
            },
            ..Track::default()
        };
        assert_eq!(
            connections(&track, 4),
            "Limit: 4 connections · 2/3 segments"
        );
        assert!((height(0, 0, 10.) - 1.).abs() < f32::EPSILON);
        assert!((height(5, 10, 10.) - 5.).abs() < f32::EPSILON);
    }
}
