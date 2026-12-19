use super::{
    Msg, State,
    check::Status,
    meta::{self, Info, MEDIA_BASE},
    rows::Item,
    sift::{self, Kind},
};
use crate::{
    Message,
    model::{Link, Model},
};
use iced::{
    Alignment::Center,
    Color, Element, Fill, Length, Theme,
    widget::{Space, button, column, container, mouse_area, row, text, tooltip},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

pub(crate) const ROW: f32 = 26.0;
pub(crate) const HEAD: f32 = 28.0;
const FILE: &str = "linkgrabber-view.json";
const PREFS_LIMIT: u64 = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub(crate) enum Col {
    Name,
    Variant,
    SaveTo,
    Size,
    Host,
    Availability,
}

impl Col {
    pub(crate) const ALL: [Self; 6] = [
        Self::Name,
        Self::Variant,
        Self::SaveTo,
        Self::Size,
        Self::Host,
        Self::Availability,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Variant => "Variant",
            Self::SaveTo => "Save to",
            Self::Size => "Size",
            Self::Host => "Host",
            Self::Availability => "Availability",
        }
    }

    const fn range(self) -> (u16, u16) {
        match self {
            Self::Name => (160, 2000),
            Self::Variant => (70, 320),
            Self::SaveTo => (90, 640),
            Self::Size => (60, 200),
            Self::Host => (60, 360),
            Self::Availability => (80, 360),
        }
    }

    const fn initial(self) -> u16 {
        match self {
            Self::Name => 360,
            Self::Variant => 118,
            Self::SaveTo => 240,
            Self::Size => 96,
            Self::Host => 120,
            Self::Availability => 150,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Prefs {
    pub version: u32,
    pub widths: BTreeMap<Col, u16>,
    pub hidden: BTreeSet<Col>,
    pub sort: Option<(Col, bool)>,
    pub sidebar: bool,
    pub grouped: bool,
    pub flatten: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            version: 1,
            widths: BTreeMap::new(),
            hidden: BTreeSet::new(),
            sort: None,
            sidebar: true,
            grouped: true,
            flatten: false,
        }
    }
}

impl Prefs {
    pub(crate) fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let Ok(meta) = fs::symlink_metadata(&path) else {
            return Self::default();
        };
        if !meta.is_file() || meta.len() > PREFS_LIMIT {
            return Self::default();
        }
        let mut prefs: Self = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .filter(|p: &Self| p.version == 1)
            .unwrap_or_default();
        prefs.hidden.remove(&Col::Name);
        for (col, width) in &mut prefs.widths {
            let (low, high) = col.range();
            *width = (*width).clamp(low, high);
        }
        prefs
    }

    pub(crate) fn save(&self, dir: &Path) {
        let Ok(raw) = serde_json::to_vec_pretty(self) else {
            return;
        };
        let tmp = dir.join(format!("{FILE}.tmp"));
        if fs::write(&tmp, raw).is_ok() {
            let _ = fs::rename(&tmp, dir.join(FILE));
        }
    }

    pub(crate) fn width(&self, col: Col) -> u16 {
        self.widths
            .get(&col)
            .copied()
            .unwrap_or_else(|| col.initial())
    }

    pub(crate) fn resize(&mut self, col: Col, width: f32) {
        let (low, high) = col.range();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let width = width.clamp(f32::from(low), f32::from(high)).round() as u16;
        self.widths.insert(col, width);
    }

    pub(crate) fn shown(&self) -> impl Iterator<Item = Col> + '_ {
        Col::ALL
            .into_iter()
            .filter(|c| *c == Col::Name || !self.hidden.contains(c))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Agg {
    pub count: usize,
    pub bytes: u64,
    pub sized: usize,
    pub estimated: bool,
    pub online: usize,
    pub offline: usize,
    pub failed: usize,
    pub hosts: BTreeSet<String>,
    pub folder: String,
    pub ids: Vec<u64>,
}

impl Agg {
    fn add(&mut self, link: &Link, info: Option<&Info>, status: Option<&Status>) {
        self.count += 1;
        self.ids.push(link.id);
        if let Some(size) = size_of(info) {
            self.bytes = self.bytes.saturating_add(size);
            self.sized += 1;
            self.estimated |= info.is_some_and(|i| i.estimated || i.size.is_none());
        }
        match state_of(info, status) {
            meta::State::Online => self.online += 1,
            meta::State::Offline => self.offline += 1,
            meta::State::Failed => self.failed += 1,
            meta::State::Unknown => (),
        }
        if self.hosts.len() < 4 {
            self.hosts.insert(sift::host(&link.name).to_owned());
        }
        if self.folder.is_empty()
            && let Some(folder) = info.and_then(|i| i.folder.as_deref())
        {
            folder.clone_into(&mut self.folder);
        }
    }

    pub(crate) fn availability(&self) -> String {
        let mut parts = Vec::new();
        if self.online > 0 {
            parts.push(format!("{}/{} online", self.online, self.count));
        }
        if self.offline > 0 {
            parts.push(format!("{} offline", self.offline));
        }
        if self.failed > 0 {
            parts.push(format!("{} failed", self.failed));
        }
        if parts.is_empty() {
            return "Not checked".into();
        }
        parts.join(" · ")
    }

    pub(crate) fn size(&self) -> String {
        match (self.sized, self.count) {
            (0, _) => "Unknown".into(),
            (s, c) if self.estimated && s < c => {
                format!("~{} + unknown", meta::java_bytes(self.bytes))
            }
            _ if self.estimated => format!("~{}", meta::java_bytes(self.bytes)),
            (s, c) if s == c => meta::java_bytes(self.bytes),
            _ => format!("≥ {}", meta::java_bytes(self.bytes)),
        }
    }

    fn host(&self) -> String {
        match self.hosts.len() {
            0 => String::new(),
            1 => self.hosts.iter().next().cloned().unwrap_or_default(),
            n if n >= 4 => "Several hosts".into(),
            n => format!("{n} hosts"),
        }
    }
}

fn size_of(info: Option<&Info>) -> Option<u64> {
    let info = info?;
    info.size
        .or_else(|| info.media.as_ref().and_then(|m| m.estimated_bytes))
}

fn state_of(info: Option<&Info>, status: Option<&Status>) -> meta::State {
    match status {
        Some(Status::Available(_)) => return meta::State::Online,
        Some(Status::Unavailable(_)) => return meta::State::Offline,
        _ => (),
    }
    info.map_or(meta::State::Unknown, Info::state)
}

pub(crate) fn is_folder_link(name: &str, info: Option<&Info>) -> bool {
    if info.is_some_and(Info::is_folder) {
        return true;
    }
    if let Some(container) = info.and_then(Info::route_container) {
        return container;
    }
    let (host, path) = name.split_once('/').unwrap_or((name, ""));
    let host = host.strip_prefix("www.").unwrap_or(host);
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    match host {
        "gofile.io" => segments.len() == 2 && segments[0] == "d",
        "pixeldrain.com" | "pixeldrain.eu.cc" => segments.first() == Some(&"l"),
        "filester.me" => segments.first() == Some(&"f"),
        "cyberfile.me" | "cyberfile.su" => segments.first() == Some(&"folder"),
        h if h.starts_with("bunkr.") => segments.first() == Some(&"a"),
        _ => false,
    }
}

pub(crate) fn display_name(link: &Link, info: Option<&Info>) -> String {
    if let Some(name) = info.and_then(|i| i.name.clone()) {
        return name;
    }
    if let Some(title) = info.and_then(|i| i.media.as_ref()).map(|m| m.title.clone()) {
        return title;
    }
    if is_folder_link(&link.name, info) {
        return link.name.clone();
    }
    let leaf = sift::file(&link.name);
    if leaf.is_empty() {
        link.name.clone()
    } else {
        decode(leaf)
    }
}

fn decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = raw.get(i + 1..i + 3)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).map_or_else(
        |_| raw.to_owned(),
        |s| s.chars().filter(|c| !c.is_control()).collect(),
    )
}

pub(crate) fn kind_of(link: &Link, info: Option<&Info>) -> Kind {
    if let Some(media) = info.and_then(|i| i.media.as_ref()) {
        return if media.audio != "original" && !media.audio.is_empty() {
            Kind::Audio
        } else {
            Kind::Video
        };
    }
    Kind::of(&display_name(link, info))
}

pub(crate) fn variant(link: &Link, info: Option<&Info>) -> String {
    match info {
        Some(info) if info.is_media() => info
            .variant
            .clone()
            .or_else(|| info.media.as_ref().map(|m| m.quality.clone()))
            .unwrap_or_else(|| "best".into()),
        Some(info) if info.variant.as_deref() == Some("original") => meta::ORIGINAL.into(),
        Some(info) if info.variant.is_some() => info.variant.clone().unwrap_or_default(),
        Some(info)
            if matches!(
                info.provider.as_str(),
                "lulustream" | "my3cloud" | "streamcash" | "kvs-demo"
            ) =>
        {
            String::new()
        }
        _ if kind_of(link, info) == Kind::Video => meta::ORIGINAL.into(),
        _ => String::new(),
    }
}

impl State {
    pub(crate) fn package_of(&self, link: &Link, info: Option<&Info>) -> String {
        if let Some(name) = self.pkg.packages.assignments.get(&link.id) {
            return name.clone();
        }
        let listed = info
            .and_then(|i| i.package.clone())
            .or_else(|| info.and_then(|i| i.media.as_ref()?.playlist.clone()));
        match listed {
            Some(name) if self.prefs.flatten => name.split('/').next().unwrap_or(&name).to_owned(),
            Some(name) => name,
            None => sift::host(&link.name).to_owned(),
        }
    }

    pub(crate) fn save_to(&self, base: &str, link: &Link, info: Option<&Info>) -> String {
        let package = self.package_of(link, info);
        let custom = self.pkg.packages.folder_of(&package);
        let folder = if custom.is_empty() {
            info.and_then(|i| i.folder.clone()).unwrap_or_default()
        } else {
            custom.to_owned()
        };
        match (base.is_empty(), folder.is_empty()) {
            (_, true) => base.to_owned(),
            (true, false) => folder,
            (false, false) => format!("{}/{folder}", base.trim_end_matches('/')),
        }
    }

    pub(crate) fn sort_key(&self, model: &Model, link: &Link, col: Col) -> (u64, String) {
        let info = model.data.info.get(&link.id);
        match col {
            Col::Size => (size_of(info).unwrap_or(0), String::new()),
            Col::Availability => (
                state_of(info, self.checks.results.get(&link.name)) as u64,
                String::new(),
            ),
            Col::Host => (0, sift::host(&link.name).to_ascii_lowercase()),
            Col::Variant => (0, variant(link, info)),
            Col::SaveTo => (0, self.save_to("", link, info)),
            Col::Name => (0, display_name(link, info).to_ascii_lowercase()),
        }
    }

    pub(crate) fn items<'a>(&self, model: &Model, links: Vec<&'a Link>) -> (Vec<Item<'a>>, Agg) {
        let mut links = links;
        if let Some((col, descending)) = self.prefs.sort {
            links.sort_by_cached_key(|l| self.sort_key(model, l, col));
            if descending {
                links.reverse();
            }
        }
        let mut totals = Agg::default();
        for link in &links {
            totals.add(
                link,
                model.data.info.get(&link.id),
                self.checks.results.get(&link.name),
            );
        }
        if !self.prefs.grouped {
            return (links.into_iter().map(Item::Link).collect(), totals);
        }
        let mut groups: BTreeMap<String, (Agg, Vec<&'a Link>)> = BTreeMap::new();
        for link in links {
            let info = model.data.info.get(&link.id);
            let group = groups.entry(self.package_of(link, info)).or_default();
            group.0.add(link, info, self.checks.results.get(&link.name));
            group.1.push(link);
        }
        let mut order: Vec<String> = self
            .pkg
            .packages
            .order
            .iter()
            .filter(|name| groups.contains_key(*name))
            .cloned()
            .collect();
        order.extend(
            groups
                .keys()
                .filter(|k| !self.pkg.packages.order.contains(k))
                .cloned()
                .collect::<Vec<_>>(),
        );
        if let Some((col, descending)) = self.prefs.sort {
            order.sort_by_cached_key(|name| {
                let agg = groups.get(name).map(|g| &g.0);
                match col {
                    Col::Size => (agg.map_or(0, |a| a.bytes), String::new()),
                    Col::Availability => (agg.map_or(0, |a| a.online as u64), String::new()),
                    _ => (0, name.to_ascii_lowercase()),
                }
            });
            if descending {
                order.reverse();
            }
        }
        let mut items = Vec::with_capacity(totals.count + order.len());
        for name in order {
            if let Some((agg, members)) = groups.remove(&name) {
                let open = !self.collapsed.contains(&name);
                items.push(Item::Group(name, agg));
                if open {
                    items.extend(members.into_iter().map(Item::Link));
                }
            }
        }
        (items, totals)
    }
}

fn cell<'a>(content: impl Into<Element<'a, Message>>, width: Length) -> Element<'a, Message> {
    container(content)
        .width(width)
        .height(Fill)
        .padding([0, 6])
        .align_y(Center)
        .clip(true)
        .into()
}

fn width_of(state: &State, col: Col) -> Length {
    if col == Col::Name {
        Length::FillPortion(1)
    } else {
        Length::Fixed(f32::from(state.prefs.width(col)))
    }
}

fn label(value: impl Into<String>) -> iced::widget::Text<'static> {
    text(value.into())
        .size(13)
        .wrapping(iced::widget::text::Wrapping::None)
}

fn badge(kind: Kind, media: bool) -> Element<'static, Message> {
    let tag = if media {
        "MEDIA"
    } else {
        match kind {
            Kind::Archive => "ZIP",
            Kind::Video => "VID",
            Kind::Audio => "AUD",
            Kind::Image => "IMG",
            Kind::Document => "DOC",
            Kind::All | Kind::Other => "FILE",
        }
    };
    text(tag)
        .size(10)
        .font(crate::style::BOLD)
        .width(36)
        .style(|theme: &Theme| iced::widget::text::Style {
            color: Some(theme.extended_palette().primary.base.color),
        })
        .into()
}

pub(crate) struct Row<'a> {
    pub link: &'a Link,
    pub index: usize,
    pub duplicate: Option<String>,
    pub base: &'a str,
}

fn tone(theme: &Theme, state: meta::State) -> Color {
    let p = theme.extended_palette();
    match state {
        meta::State::Online => p.success.base.color,
        meta::State::Offline | meta::State::Failed => p.danger.base.color,
        meta::State::Unknown => p.background.strongest.color,
    }
}

pub(crate) fn link_row<'a>(
    model: &'a Model,
    state: &'a State,
    r: &Row<'a>,
) -> Element<'a, Message> {
    let link = r.link;
    let id = link.id;
    let info = model.data.info.get(&id);
    let status = state.checks.results.get(&link.name);
    let selected = state.selected.contains(&id);
    let folder = is_folder_link(&link.name, info);
    let mut name_row = row![
        badge(kind_of(link, info), info.is_some_and(Info::is_media)),
        label(display_name(link, info)).font(crate::style::BOLD),
    ]
    .spacing(6)
    .align_y(Center);
    if state.prefs.grouped {
        name_row = row![Space::new().width(14), name_row].align_y(Center);
    }
    if let Some(dup) = &r.duplicate {
        name_row = name_row.push(label(dup.clone()).style(iced::widget::text::warning));
    }
    let avail = state_of(info, status);
    let (avail_text, reason) = availability_text(info, status, folder);
    let mut cells = row![].height(Fill).align_y(Center);
    let mut name_cell = Some(name_row);
    for col in state.prefs.shown() {
        let content: Element<'a, Message> = match col {
            Col::Name => name_cell
                .take()
                .map_or_else(|| label("").into(), Into::into),
            Col::Variant => {
                let value = variant(link, info);
                if value.is_empty() {
                    Space::new().into()
                } else {
                    label(value).style(iced::widget::text::secondary).into()
                }
            }
            Col::SaveTo => label(short_path(&state.save_to(r.base, link, info)))
                .style(iced::widget::text::secondary)
                .into(),
            Col::Size => label(size_label(info)).into(),
            Col::Host => label(sift::host(&link.name).to_owned()).into(),
            Col::Availability => availability_cell(avail_text.clone(), reason.clone(), avail),
        };
        cells = cells.push(cell(content, width_of(state, col)));
    }
    let focused = state.focus == Some(id);
    let index = r.index;
    let body = container(cells)
        .height(ROW)
        .width(Fill)
        .style(move |theme: &Theme| row_style(theme, index, selected, focused));
    mouse_area(body)
        .on_press(Message::Inbox(Msg::Click(id)))
        .on_right_press(Message::Inbox(Msg::Menu(Some(super::Target::Link(id)))))
        .on_double_click(Message::Inbox(Msg::Details(id)))
        .into()
}

fn size_label(info: Option<&Info>) -> String {
    match info {
        Some(i) if i.estimated => i
            .size
            .map_or_else(|| "Unknown".into(), |b| format!("~{}", meta::java_bytes(b))),
        Some(i) if i.size.is_some() => i.size.map(meta::java_bytes).unwrap_or_default(),
        Some(i) => i
            .media
            .as_ref()
            .and_then(|m| m.estimated_bytes)
            .map_or_else(|| "Unknown".into(), |b| format!("~{}", meta::java_bytes(b))),
        None => "Unknown".into(),
    }
}

fn availability_text(
    info: Option<&Info>,
    status: Option<&Status>,
    folder: bool,
) -> (String, Option<String>) {
    match status {
        Some(Status::Pending) => return ("Checking…".into(), None),
        Some(Status::Available(detail)) => return ("Online".into(), Some(detail.clone())),
        Some(Status::Unavailable(detail)) => return ("Offline".into(), Some(detail.clone())),
        None => (),
    }
    let reason = info.and_then(|i| i.reason.clone());
    let label = match info.map(Info::state) {
        Some(meta::State::Online) if info.is_some_and(|i| i.flagged) => "Online · flagged",
        Some(meta::State::Online) => "Online",
        Some(meta::State::Offline) => "Offline",
        Some(meta::State::Failed) => "Failed — see details",
        _ if folder => "Folder — expand to list",
        _ => "Not checked",
    };
    (label.into(), reason)
}

fn availability_cell<'a>(
    label_text: String,
    reason: Option<String>,
    state: meta::State,
) -> Element<'a, Message> {
    let body = label(label_text).style(move |theme: &Theme| iced::widget::text::Style {
        color: Some(tone(theme, state)),
    });
    match reason {
        Some(reason) => tooltip(
            body,
            container(text(reason).size(12))
                .padding(6)
                .style(container::rounded_box),
            tooltip::Position::Bottom,
        )
        .into(),
        None => body.into(),
    }
}

fn row_style(theme: &Theme, index: usize, selected: bool, focused: bool) -> container::Style {
    let p = theme.extended_palette();
    let mut style = if selected {
        container::background(p.primary.weak.color)
    } else if index % 2 == 1 {
        container::background(p.background.weak.color)
    } else {
        container::Style::default()
    };
    if selected {
        style = style.color(p.primary.weak.text);
    }
    if focused {
        style = style.border(
            iced::border::rounded(2)
                .color(p.primary.base.color)
                .width(1),
        );
    }
    style
}

pub(crate) fn group_row<'a>(
    state: &'a State,
    name: &str,
    agg: &Agg,
    base: &str,
) -> Element<'a, Message> {
    let open = !state.collapsed.contains(name);
    let pkg = name.to_owned();
    let selected = !agg.ids.is_empty() && agg.ids.iter().all(|id| state.selected.contains(id));
    let arrow = mouse_area(
        container(label(if open { "▾" } else { "▸" }))
            .width(18)
            .align_x(Center),
    )
    .interaction(iced::mouse::Interaction::Pointer)
    .on_press(Message::Inbox(Msg::TogglePackageCollapse(pkg.clone())));
    let mut title = row![
        arrow,
        label(name.to_owned()).font(crate::style::BOLD),
        label(format!(
            "{} {}",
            agg.count,
            if agg.count == 1 { "link" } else { "links" }
        ))
        .style(iced::widget::text::secondary),
    ]
    .spacing(6)
    .align_y(Center);
    let priority = state.pkg.packages.priority_of(name);
    if priority != 0 {
        title = title
            .push(label(format!("priority {priority:+}")).style(iced::widget::text::secondary));
    }
    if state.pkg.drag.is_some() {
        title = title.push(button(text("Drop here").size(11)).padding([1, 6]).on_press(
            Message::Inbox(Msg::LinkPkg(super::packages::LinkPkgMsg::DropOnPackage(
                pkg.clone(),
            ))),
        ));
    }
    let state_tone = if agg.offline + agg.failed > 0 {
        meta::State::Offline
    } else if agg.online == agg.count && agg.count > 0 {
        meta::State::Online
    } else {
        meta::State::Unknown
    };
    let custom = state.pkg.packages.folder_of(name);
    let folder = if custom.is_empty() {
        agg.folder.clone()
    } else {
        custom.to_owned()
    };
    let mut cells = row![].height(Fill).align_y(Center);
    let mut title_cell = Some(title);
    for col in state.prefs.shown() {
        let content: Element<'a, Message> = match col {
            Col::Name => title_cell
                .take()
                .map_or_else(|| label("").into(), Into::into),
            Col::Variant => label(String::new()).into(),
            Col::SaveTo => label(short_path(&join(base, &folder)))
                .style(iced::widget::text::secondary)
                .into(),
            Col::Size => label(agg.size()).font(crate::style::BOLD).into(),
            Col::Host => label(agg.host()).into(),
            Col::Availability => availability_cell(agg.availability(), None, state_tone),
        };
        cells = cells.push(cell(content, width_of(state, col)));
    }
    let body = container(cells)
        .height(HEAD)
        .width(Fill)
        .style(move |theme: &Theme| {
            let p = theme.extended_palette();
            let pair = if selected {
                p.primary.weak
            } else {
                p.background.neutral
            };
            container::background(pair.color).color(pair.text)
        });
    mouse_area(body)
        .on_press(Message::Inbox(Msg::ClickGroup(agg.ids.clone())))
        .on_double_click(Message::Inbox(Msg::TogglePackageCollapse(pkg.clone())))
        .on_right_press(Message::Inbox(Msg::Menu(Some(super::Target::Package(pkg)))))
        .into()
}

pub(crate) fn header(state: &State) -> Element<'_, Message> {
    let mut line = row![].height(26).align_y(Center);
    for col in state.prefs.shown() {
        let arrow = match state.prefs.sort {
            Some((c, false)) if c == col => " ▲",
            Some((c, true)) if c == col => " ▼",
            _ => "",
        };
        let title = button(label(format!("{}{arrow}", col.label())).font(crate::style::BOLD))
            .padding([2, 6])
            .style(button::text)
            .on_press(Message::Inbox(Msg::Sort(col)));
        let grip = mouse_area(container(Space::new().width(5).height(Fill)).style(
            |theme: &Theme| container::background(theme.extended_palette().background.strong.color),
        ))
        .interaction(iced::mouse::Interaction::ResizingHorizontally)
        .on_press(Message::Inbox(Msg::ResizeStart(col)));
        let content = row![container(title).width(Fill).clip(true), grip].align_y(Center);
        line = line.push(container(content).width(width_of(state, col)).height(Fill));
    }
    container(line)
        .width(Fill)
        .style(|theme: &Theme| {
            container::background(theme.extended_palette().background.neutral.color)
        })
        .into()
}

pub(crate) fn footer<'a>(
    model: &Model,
    state: &State,
    totals: &Agg,
    packages: usize,
) -> Element<'a, Message> {
    let selected: Vec<&Link> = model
        .data
        .links
        .iter()
        .filter(|l| state.selected.contains(&l.id))
        .collect();
    let mut chosen = Agg::default();
    for link in selected {
        chosen.add(
            link,
            model.data.info.get(&link.id),
            state.checks.results.get(&link.name),
        );
    }
    let unknown = totals.count - totals.online - totals.offline - totals.failed;
    let mut parts = vec![
        format!("{packages} packages"),
        format!("{} links", totals.count),
        totals.size(),
        format!(
            "{} online · {} offline · {} failed · {unknown} not checked",
            totals.online, totals.offline, totals.failed
        ),
    ];
    if chosen.count > 0 {
        parts.push(format!("Selected {} ({})", chosen.count, chosen.size()));
    }
    container(label(parts.join("   ·   ")))
        .padding([4, 8])
        .width(Fill)
        .style(|theme: &Theme| {
            container::background(theme.extended_palette().background.weak.color)
        })
        .into()
}

fn side_item<'a>(caption: String, active: bool, msg: Msg) -> Element<'a, Message> {
    button(label(caption))
        .width(Fill)
        .padding([2, 8])
        .style(if active {
            button::primary
        } else {
            button::text
        })
        .on_press(Message::Inbox(msg))
        .into()
}

pub(super) fn sidebar<'a>(
    model: &'a Model,
    state: &'a State,
    catalog: &'a sift::Catalog,
) -> Element<'a, Message> {
    let dups = catalog.duplicates.len();
    let mut kinds: BTreeMap<Kind, usize> = BTreeMap::new();
    let mut hosts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut states = [0usize; 4];
    for link in &model.data.links {
        let info = model.data.info.get(&link.id);
        *kinds.entry(kind_of(link, info)).or_default() += 1;
        *hosts.entry(sift::host(&link.name)).or_default() += 1;
        states[state_of(info, state.checks.results.get(&link.name)) as usize] += 1;
    }
    let mut col = column![label("Type").font(crate::style::BOLD)]
        .spacing(2)
        .width(200);
    for kind in Kind::ALL {
        let count = if kind == Kind::All {
            model.data.links.len()
        } else {
            kinds.get(&kind).copied().unwrap_or(0)
        };
        if count > 0 || kind == Kind::All {
            col = col.push(side_item(
                format!("{kind} ({count})"),
                state.kind == kind,
                Msg::Kind(kind),
            ));
        }
    }
    col = col.push(label("Availability").font(crate::style::BOLD));
    for avail in sift::Availability::ALL {
        let count = match avail {
            sift::Availability::All => model.data.links.len(),
            sift::Availability::Available => states[0],
            sift::Availability::Unavailable => states[1] + states[2],
            sift::Availability::Unchecked => states[3],
        };
        col = col.push(side_item(
            format!("{avail} ({count})"),
            state.availability == avail,
            Msg::Availability(avail),
        ));
    }
    col = col.push(label("Hosts").font(crate::style::BOLD));
    let mut ranked: Vec<(&str, usize)> = catalog
        .hosts
        .iter()
        .filter(|h| h.as_str() != sift::ALL_HOSTS)
        .map(|h| (h.as_str(), hosts.get(h.as_str()).copied().unwrap_or(0)))
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    for (host, count) in ranked.into_iter().take(12) {
        let active = state.host.as_deref() == Some(host);
        let next = if active {
            sift::ALL_HOSTS.to_owned()
        } else {
            host.to_owned()
        };
        col = col.push(side_item(
            format!("{host} ({count})"),
            active,
            Msg::Host(next),
        ));
    }
    col = col.push(label("Duplicates").font(crate::style::BOLD));
    col = col.push(side_item(
        format!("Show duplicates ({dups})"),
        state.duplicates,
        Msg::Duplicates(!state.duplicates),
    ));
    container(iced::widget::scrollable(col).height(Fill))
        .padding([4, 4])
        .style(|theme: &Theme| {
            container::background(theme.extended_palette().background.weak.color)
        })
        .into()
}

#[must_use]
pub(crate) fn media_raw(id: u64) -> Option<u64> {
    id.checked_sub(MEDIA_BASE).filter(|n| *n > 0)
}

fn join(base: &str, folder: &str) -> String {
    match (base.is_empty(), folder.is_empty()) {
        (_, true) => base.to_owned(),
        (true, false) => folder.to_owned(),
        (false, false) => format!("{}/{folder}", base.trim_end_matches('/')),
    }
}

pub(crate) fn short_path(path: &str) -> String {
    const LIMIT: usize = 40;
    let home = std::env::var("HOME").unwrap_or_default();
    let path = match path.strip_prefix(home.as_str()) {
        Some(rest) if home.len() > 1 && (rest.is_empty() || rest.starts_with('/')) => {
            format!("~{rest}")
        }
        _ => path.to_owned(),
    };
    if path.chars().count() <= LIMIT {
        return path;
    }
    let mut tail = String::new();
    for part in path.rsplit('/').filter(|p| !p.is_empty()) {
        let next = if tail.is_empty() {
            part.to_owned()
        } else {
            format!("{part}/{tail}")
        };
        if !tail.is_empty() && next.chars().count() > LIMIT - 2 {
            break;
        }
        tail = next;
    }
    format!("…/{tail}")
}

pub(crate) fn duplicate_label(model: &Model, dup: sift::Duplicate) -> String {
    let (verb, id) = match dup {
        sift::Duplicate::Same(id) => ("Duplicate of", id),
        sift::Duplicate::Mirror(id) => ("Same file as", id),
    };
    model
        .data
        .links
        .binary_search_by_key(&id, |l| l.id)
        .ok()
        .map(|i| &model.data.links[i])
        .map_or_else(
            || dup.to_string(),
            |link| {
                format!(
                    "{verb} {}",
                    display_name(link, model.data.info.get(&link.id))
                )
            },
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_estimates_and_variants_are_visible_in_the_table() {
        let link = Link {
            id: 1,
            name: "fixture.test/clip".into(),
        };
        let mut info = Info {
            provider: "lulustream".into(),
            size: Some(1024),
            estimated: true,
            variant: Some("high 1280x720".into()),
            ..Info::default()
        };
        assert_eq!(variant(&link, Some(&info)), "high 1280x720");
        assert!(size_label(Some(&info)).starts_with('~'));
        let mut total = Agg::default();
        total.add(&link, Some(&info), None);
        assert_eq!(total.size(), size_label(Some(&info)));
        info.variant = None;
        assert_eq!(variant(&link, Some(&info)), "");
        total.add(&link, None, None);
        assert!(total.size().ends_with("+ unknown"));
    }

    #[test]
    fn save_to_keeps_the_package_folder_visible_when_paths_are_long() {
        assert_eq!(short_path("/srv/dl/Pack"), "/srv/dl/Pack");
        assert_eq!(
            short_path("/srv/very/long/download/root/folder/for/testing/Synthetic Pack 21"),
            "…/folder/for/testing/Synthetic Pack 21"
        );
        assert_eq!(join("/srv/dl/", "Pack"), "/srv/dl/Pack");
        assert_eq!(join("", "Pack"), "Pack");
        assert_eq!(join("/srv", ""), "/srv");
    }
}
