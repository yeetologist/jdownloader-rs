use crate::{
    cli::Error,
    model::{Data, Link},
};
use serde::Deserialize;

pub(crate) const MEDIA_BASE: u64 = 1 << 48;
pub(crate) const ORIGINAL: &str = "Original video";

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Checksum {
    pub kind: String,
    pub hex: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Media {
    pub extractor: String,
    #[serde(rename = "media_id")]
    pub id: String,
    pub title: String,
    pub uploader: Option<String>,
    pub duration_secs: Option<u64>,
    pub max_height: Option<u32>,
    pub playlist: Option<String>,
    pub playlist_index: Option<u32>,
    pub mixed_playlist: bool,
    pub estimated_bytes: Option<u64>,
    pub quality: String,
    pub audio: String,
    pub subtitles: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Route {
    pub provider: String,
    pub kind: String,
    pub backend: String,
    pub id: Option<String>,
    pub explain: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Info {
    pub name: Option<String>,
    pub size: Option<u64>,
    pub estimated: bool,
    pub package: Option<String>,
    pub folder: Option<String>,
    pub provider: String,
    pub mime: Option<String>,
    pub availability: String,
    pub reason: Option<String>,
    pub checksum: Option<Checksum>,
    pub source: Option<String>,
    pub flagged: bool,
    pub variant: Option<String>,
    pub discovered_ms: u64,
    pub checked_ms: Option<u64>,
    pub media: Option<Media>,
    pub restriction: Option<String>,
    #[serde(skip)]
    pub route: Option<Route>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum State {
    Online,
    Offline,
    Failed,
    Unknown,
}

impl Info {
    pub(crate) fn state(&self) -> State {
        match self.availability.as_str() {
            "online" => State::Online,
            "offline" => State::Offline,
            "error" => State::Failed,
            _ => State::Unknown,
        }
    }

    pub(crate) fn is_media(&self) -> bool {
        self.media.is_some() || self.provider == "media"
    }

    pub(crate) fn is_folder(&self) -> bool {
        self.name.is_none() && self.source.is_some() && !self.is_media()
    }

    pub(crate) fn route_container(&self) -> Option<bool> {
        self.route.as_ref().map(|r| r.kind == "container")
    }
}

#[derive(Deserialize)]
struct Row {
    id: u64,
    url: String,
    #[serde(default)]
    folder: Option<String>,
    #[serde(default)]
    meta: Option<Info>,
    #[serde(default)]
    route: Option<Route>,
}

#[derive(Deserialize)]
struct MediaRow {
    id: u64,
    url: String,
    meta: Info,
}

#[derive(Deserialize)]
struct Listing {
    version: u32,
    links: Vec<Row>,
    #[serde(default)]
    media: Vec<MediaRow>,
}

fn link(id: u64, url: &str, query: bool) -> Result<Link, Error> {
    let parsed = reqwest::Url::parse(url).map_err(|_| Error::Format)?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(Error::Format);
    }
    let mut name = format!(
        "{}{}",
        parsed.host_str().ok_or(Error::Format)?,
        parsed.path()
    );
    if query && let Some(q) = parsed.query() {
        name.push('?');
        name.push_str(q);
    }
    Ok(Link { id, name })
}

pub(crate) fn load(raw: &str, data: &mut Data) -> Result<(), Error> {
    if !raw.trim_start().starts_with('{') {
        for line in raw.lines() {
            let link = Link::parse(line)?;
            if data.links.last().is_some_and(|last| last.id >= link.id) {
                return Err(Error::Format);
            }
            data.links.push(link);
        }
        return Ok(());
    }
    let listing: Listing = serde_json::from_str(raw).map_err(|_| Error::Format)?;
    if listing.version != 1 {
        return Err(Error::Format);
    }
    for row in listing.links {
        if row.id == 0 || row.id >= MEDIA_BASE || data.links.last().is_some_and(|l| l.id >= row.id)
        {
            return Err(Error::Format);
        }
        data.links.push(link(row.id, &row.url, false)?);
        let mut info = row.meta.unwrap_or_default();
        if info.folder.is_none() {
            info.folder = row.folder;
        }
        info.route = row.route;
        if info != Info::default() {
            data.info.insert(row.id, info);
        }
    }
    for row in listing.media {
        let id = MEDIA_BASE
            .checked_add(row.id)
            .filter(|id| data.links.last().is_none_or(|l| l.id < *id))
            .ok_or(Error::Format)?;
        data.links.push(link(id, &row.url, true)?);
        let mut info = row.meta;
        info.provider = "media".into();
        data.info.insert(id, info);
    }
    Ok(())
}

#[must_use]
pub(crate) fn java_bytes(bytes: u64) -> String {
    const UNITS: [(u64, &str); 4] = [
        (1 << 40, "TiB"),
        (1 << 30, "GiB"),
        (1 << 20, "MiB"),
        (1 << 10, "KiB"),
    ];
    for (scale, unit) in UNITS {
        if bytes >= scale {
            #[allow(clippy::cast_precision_loss)]
            let value = bytes as f64 / scale as f64;
            let text = format!("{value:.3}");
            let text = text.trim_end_matches('0').trim_end_matches('.');
            return format!("{text} {unit}");
        }
    }
    format!("{bytes} B")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_json_maps_links_and_media_into_one_ordered_table() {
        let raw = r#"{"version":1,"links":[{"id":1,"url":"https://gofile.io/d/S/file/f1/a%20b.mp4","folder":"Pack","meta":{"name":"a b.mp4","size":7036874417,"package":"Pack","provider":"gofile","availability":"online","variant":"original"}},{"id":2,"url":"https://a.test/x.zip"}],"media":[{"id":3,"url":"https://media.example.test/watch?v=m1","meta":{"name":"Clip.mp4","availability":"error","reason":"yt-dlp is not available","media":{"title":"Clip","quality":"best"}}}]}"#;
        let mut data = Data::default();
        load(raw, &mut data).unwrap();
        assert_eq!(data.links.len(), 3);
        assert_eq!(data.links[2].id, MEDIA_BASE + 3);
        assert_eq!(data.links[2].name, "media.example.test/watch?v=m1");
        assert_eq!(data.info[&1].state(), State::Online);
        assert_eq!(data.info[&1].folder.as_deref(), Some("Pack"));
        assert!(!data.info.contains_key(&2));
        assert!(data.info[&(MEDIA_BASE + 3)].is_media());
        assert_eq!(data.info[&(MEDIA_BASE + 3)].state(), State::Failed);
        let mut legacy = Data::default();
        load(
            "1 https://a.test/x.zip\n2 https://b.test/y.bin\n",
            &mut legacy,
        )
        .unwrap();
        assert_eq!(legacy.links.len(), 2);
        assert!(load(r#"{"version":2,"links":[]}"#, &mut Data::default()).is_err());
        let unordered = r#"{"version":1,"links":[{"id":2,"url":"https://a.test/a"},{"id":1,"url":"https://a.test/b"}]}"#;
        assert!(load(unordered, &mut Data::default()).is_err());
    }

    #[test]
    fn cli_routes_mark_alias_folders_and_typed_restrictions() {
        use crate::inbox::grid::is_folder_link;
        let raw = r#"{"version":1,"links":[{"id":1,"url":"https://pixeldrain.net/l/List1234","route":{"provider":"pixeldrain","kind":"container","backend":"native","id":"pixeldrain.com://list/List1234","explain":"Native Pixeldrain folder or album"}},{"id":2,"url":"https://filester.si/d/Abc1234","route":{"provider":"filester","kind":"file","backend":"native","id":"filester.me://Abc1234","explain":"Native Filester file"}},{"id":3,"url":"https://cyberfile.me/folder/0123456789abcdef0123456789abcdef","meta":{"provider":"cyberfile","availability":"error","reason":"CyberFile file or folder not found","source":"https://cyberfile.me/folder/0123456789abcdef0123456789abcdef","restriction":"removed"},"route":{"provider":"cyberfile","kind":"container","backend":"native","explain":"Native CyberFile folder or album"}},{"id":4,"url":"https://files.example.test/d/Synth01"}]}"#;
        let mut data = Data::default();
        load(raw, &mut data).unwrap();
        let folder =
            |i: usize| is_folder_link(&data.links[i].name, data.info.get(&data.links[i].id));
        assert!(!is_folder_link(&data.links[0].name, None));
        assert!(folder(0));
        assert!(!folder(1));
        assert!(folder(2));
        assert!(!folder(3));
        assert_eq!(data.info[&3].restriction.as_deref(), Some("removed"));
        assert_eq!(data.info[&3].state(), State::Failed);
        assert_eq!(
            data.info[&1].route.as_ref().map(|r| r.explain.as_str()),
            Some("Native Pixeldrain folder or album")
        );
        assert!(!data.info.contains_key(&4));
    }

    #[test]
    fn k2s_and_turbobit_routes_and_restrictions_render_in_desktop() {
        use crate::inbox::grid::is_folder_link;
        let raw = r#"{"version":1,"links":[{"id":1,"url":"https://k2s.cc/folder/fold111111111","route":{"provider":"keep2share","kind":"container","backend":"native","id":"k2s.cc://folder/fold111111111","explain":"Native Keep2Share folder or album (Java Keep2ShareCcDecrypter/Keep2ShareCc/K2SApi), up to 1 connection"}},{"id":2,"url":"https://k2s.cc/file/bbb2222222222","meta":{"provider":"keep2share","name":"prem.bin","size":999,"availability":"online","restriction":"premium"},"route":{"provider":"keep2share","kind":"file","backend":"native","id":"k2s.cc://bbb2222222222","explain":"Native Keep2Share file"}},{"id":3,"url":"https://turbobit.net/download/folder/100","route":{"provider":"turbobit","kind":"container","backend":"native","id":"turbobit.net://folder/100","explain":"Native Turbobit folder or album (Java TurboBitNetFolder/TurboBitNet/TurbobitCore), up to 1 connection"}},{"id":4,"url":"https://turbobit.net/AbCdEf123456.html","meta":{"provider":"turbobit","name":"tb.bin","size":4000,"availability":"online","reason":"estimated size from folder listing"},"route":{"provider":"turbobit","kind":"file","backend":"native","id":"turbobit.net://AbCdEf123456","explain":"Native Turbobit file"}}]}"#;
        let mut data = Data::default();
        load(raw, &mut data).unwrap();
        assert!(is_folder_link(&data.links[0].name, data.info.get(&1)));
        assert!(!is_folder_link(&data.links[1].name, data.info.get(&2)));
        assert_eq!(data.info[&2].restriction.as_deref(), Some("premium"));
        assert!(is_folder_link(&data.links[2].name, data.info.get(&3)));
        assert!(!is_folder_link(&data.links[3].name, data.info.get(&4)));
        assert_eq!(data.info[&4].name.as_deref(), Some("tb.bin"));
    }

    #[test]
    fn sizes_follow_java_number_format_with_binary_units() {
        assert_eq!(java_bytes(140_580_000_000), "130.925 GiB");
        assert_eq!(java_bytes(154_518_518_259), "143.907 GiB");
        assert_eq!(java_bytes(6 << 30), "6 GiB");
        assert_eq!(java_bytes(1536), "1.5 KiB");
        assert_eq!(java_bytes(512), "512 B");
    }
}
