use super::{
    Entry, Error, HashSet, List, Page, Result, Site, Value, Web, first, get, join, json, last,
    required, rows, rx, title,
};

fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}

pub(super) fn tape(w: &mut Web<'_>, out: &mut List<'_>, p: &Page) -> Result<()> {
    let slug = last(out.source);
    let build = required(rx!(r#""buildId"\s*:\s*"([\w-]+)""#), &p.body)?;
    let endpoint = join(
        &p.url,
        &format!("https://livemixtapes.com/_next/data/{build}/mixtape/{slug}.json?slug={slug}"),
    )?;
    let body = get(w, &endpoint)?.body;
    let id = required(rx!(r#""id"\s*:\s*(\d+)"#), &body)?;
    let root = json(&body).unwrap_or_default();
    let tape = &root["pageProps"]["initialMixtape"];
    let info = &tape["data"];
    let name = match (text(&info["artist"]), text(&info["title"])) {
        (Some(a), Some(t)) => format!("{a} - {t}"),
        _ => slug.replace('-', " "),
    };
    out.title = Some(name.clone());
    let tracks = &tape["included"]["tracks"];
    let total = rows(tracks)
        .filter_map(|t| number(&t["duration"]))
        .fold(0u64, u64::saturating_add);
    let zip = join(
        &p.url,
        &format!("https://www.livemixtapes.com/download/{id}/{slug}.html"),
    )?;
    out.push(
        Entry::new(zip)
            .with_name(Some(format!("{name}.zip")))
            .with_size(total.checked_mul(32000).filter(|n| *n > 0)),
    );
    for (i, t) in rows(tracks).enumerate() {
        if out.full() {
            break;
        }
        let track = number(&t["id"]).ok_or(Error::Protocol)?;
        let u = join(
            &p.url,
            &format!("https://club.livemixtapes.com/play/{track}"),
        )?;
        let artist = text(&t["artist"])
            .map(|s| format!("{s} - "))
            .unwrap_or_default();
        let title = text(&t["title"]).map_or_else(|| track.to_string(), str::to_owned);
        let bytes = number(&t["duration"])
            .and_then(|n| n.checked_mul(12000))
            .filter(|n| *n > 0);
        out.push(
            Entry::new(u)
                .with_name(Some(format!("{:02}. {artist}{title}.mp4", i + 1)))
                .with_size(bytes),
        );
    }
    Ok(())
}
pub(super) fn stream(w: &mut Web<'_>, out: &mut List<'_>, p: &Page) -> Result<()> {
    let event = last(out.source);
    let account = rx!(r"/accounts/(\d+)/events/(\d+)")
        .captures_iter(&p.body)
        .find(|c| &c[2] == event)
        .ok_or(Error::Protocol)?;
    out.title = title(&p.body).map(|s| s.trim_end_matches("on Livestream").trim().to_owned());
    let base = format!(
        "https://api.new.livestream.com/accounts/{}/events/{event}/feed.json",
        &account[1]
    );
    let mut cursor = String::new();
    let mut done = 0;
    let mut visited = HashSet::new();
    for _ in 0..out.options.max_pages {
        if !visited.insert(cursor.clone()) {
            break;
        }
        let api = join(
            &p.url,
            &format!("{base}?{cursor}type=video&newer=-1&older=50"),
        )?;
        let feed = json(&get(w, &api)?.body)?;
        for item in rows(&feed["data"]) {
            done += 1;
            if item["type"] != "video" {
                continue;
            }
            let data = &item["data"];
            if let Some(id) = number(&data["id"]) {
                cursor = format!("id={id}&");
                if let Some(caption) = text(&data["caption"]) {
                    let u = join(out.source, &format!("{}//videos/{id}", out.source.as_str()))?;
                    out.push(Entry::new(u).with_name(Some(format!("{caption}.mp4"))));
                    if out.full() {
                        return Ok(());
                    }
                }
            }
        }
        if number(&feed["total"]).is_some_and(|n| done >= n) {
            break;
        }
    }
    Ok(())
}
pub(super) fn magenta(w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let page;
    let mut version = "58938";
    let id = if let Some(id) = first(rx!(r"-(\d{10,})(?:-\d+)?$"), out.source.path()) {
        id
    } else {
        page = get(w, out.source)?;
        version = first(
            rx!(r"odplayer%2Fv3%2Fseriesdetails%2F(\d+)%2F\d+"),
            &page.body,
        )
        .unwrap_or(version);
        first(rx!(r#"data-asset-id=["'](\d+)"#), &page.body)
            .or_else(|| first(rx!(r#""assetId"\s*:\s*"DMM_MOVIE_(\d+)"#), &page.body))
            .ok_or(Error::NotFound)?
    };
    let base = "https://wcps.t-online.de/cvss/magentamusic/vodclient/v2";
    let mut api = join(
        out.source,
        &format!("{base}/player/58935/{id}/Main%20Movie"),
    )?;
    api.query_pairs_mut().append_pair(
        "referrer",
        &format!("{base}/assetdetails/{version}/DMM_MOVIE_{id}"),
    );
    let data = json(&get(w, &api)?.body)?;
    let feature = &data["content"]["feature"];
    let meta = &feature["metadata"];
    if let Some(title) = text(&meta["title"]) {
        out.title = Some(
            text(&meta["originalTitle"])
                .map_or_else(|| title.to_owned(), |s| format!("{title}-{s}")),
        );
    }
    let hls = rows(&feature["representations"])
        .filter(|r| text(&r["type"]).is_some_and(|s| s.eq_ignore_ascii_case("HlsStreaming")))
        .collect::<Vec<_>>();
    let vr = |r: &Value| text(&r["quality"]).is_some_and(|s| s.eq_ignore_ascii_case("VR"));
    let all_vr = hls.iter().all(|r| vr(r));
    for r in hls
        .into_iter()
        .filter(|r| all_vr || !vr(r))
        .take(out.options.max_pages)
    {
        let href = text(&r["contentPackages"][0]["media"]["href"]).ok_or(Error::Protocol)?;
        let target = join(&api, href)?;
        if !target.host_str().is_some_and(Site::Magenta.scope()) {
            return Err(Error::Unsupported);
        }
        let response = get(w, &target)?;
        let src = required(
            rx!(r#"src\s*=\s*["'](https?://[^"']+m3u8[^"']*)"#),
            &response.body,
        )?;
        out.add(&target, src)?;
        if out.full() {
            break;
        }
    }
    Ok(())
}
