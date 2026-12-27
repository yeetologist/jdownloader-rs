use super::{
    Error, State, Url, decode, first, is_container, on_domain, parse_http_url, primary, rx,
    site_host,
};

fn supported(url: &Url) -> bool {
    let Some(host) = url.domain() else {
        return false;
    };
    if is_container(url)
        || crate::kvs::is_extra_file(url)
        || matches!(
            crate::templates::site_host(url),
            Some("xvideos.com" | "xnxx.com" | "xnxx.gold" | "video.fc2.com")
        )
        || crate::hosts_video::is_file(url)
    {
        return true;
    }
    let path = url.path();
    match host.trim_start_matches("www.") {
        "mydaddy.cc" | "superporn.com" | "incestflix.com" | "uflash.tv" | "bdsmstreak.com" => {
            crate::hosts_wave5_c::is_file(url.as_str())
        }
        "xiaoshenke.net" => rx!(r"^/video[a-z]?/[a-f0-9]+").is_match(path),
        "embed.clips4sale.com" => rx!(r"^/clip/\d+").is_match(path),
        "xnxx.com" | "xvideos.com" | "xvideos.red" | "xnxx.tv" => {
            rx!(r"^/(embedframe/|video[./-]?|player/)[\w-]+").is_match(path)
        }
        "fuqer.com" => path == "/nuevo/player/embed.php" && url.query().is_some(),
        "sextube6.com" => path == "/flplayer.php" && url.query().is_some(),
        "flyflv.com" => rx!(r"^/movies/player/\d+$").is_match(path),
        "hqwo.cc" => rx!(r"^/player/[a-f0-9]{32}$").is_match(path),
        "embeds.ah-me.com"
        | "al4a.com"
        | "aporntv.com"
        | "bestcam.tv"
        | "bitporno.com"
        | "desihoes.com"
        | "fux.com"
        | "4tube.com"
        | "hdsex.org"
        | "hypnotube.com"
        | "javynow.com"
        | "oncam.me"
        | "pornhost.com"
        | "porndoe.com"
        | "pornhex.com"
        | "pornsocket.com"
        | "sexbot.com"
        | "shesfreaky.com"
        | "tokyomotion.net"
        | "trannytube.tv"
        | "trendyporn.com"
        | "videosection.com"
        | "youjizz.com"
        | "youramateurporn.com"
        | "yourporntube.com"
        | "boobinspector.com"
        | "boysfood.com"
        | "freeviewmovies.com"
        | "smutr.com"
        | "stileproject.com"
        | "pornrabbit.com"
        | "xxxbunker.com" => {
            rx!(r"^/(?:videos?/|[a-z]{2}/)?(?:embed|player)/[a-z0-9_-]+/?$").is_match(path)
        }
        "spankwire.com" | "porn.com" | "pornhd.com" | "drtuber.com" | "pornoxo.com"
        | "keezmovies.com" | "empflix.com" | "motherless.com" | "pornone.com" | "thisvid.com"
        | "hclips.com" | "hdzog.com" | "upornia.com" | "hotmovs.com" | "vjav.com" | "txxx.com"
        | "pornhat.com" | "pornmd.com" | "fapster.xxx" | "pornhits.com" | "yourporn.sexy"
        | "pornhub.com" | "redtube.com" | "xhamster.com" | "youporn.com" | "spankbang.com"
        | "eporner.com" | "tnaflix.com" | "tube8.com" => {
            rx!(r"^/(?:[\w-]+/)?(?:embed|player|videos?|watch|iframe|play)(?:/|\.php|\.html|$)")
                .is_match(path)
        }
        "player.tnaflix.com" | "player.empflix.com" | "embed.redtube.com" => {
            url.query().is_some() || path != "/"
        }
        _ => false,
    }
}

fn resolve(raw: &str, base: &Url) -> Option<Url> {
    let url = parse_http_url(raw, Some(base))?;
    (url.port().is_none()
        && url
            .domain()
            .is_some_and(|host| host.contains('.') && !on_domain(host, "localhost")))
    .then_some(url)
}

pub(super) fn links(state: &mut State<'_>, base: &Url, body: &str) {
    let mut html = body.replace(r"\/", "/");
    if state.site == "pornvideost.com" {
        html = html.replace("/embed/#", "").replace("/embed//", "/embed/");
    }
    if state.site == "smutr.com"
        && let Some(link) = first(rx!(r"(https?://embed\.clips4sale\.com/clip/\d+)"), &html)
            .and_then(|v| resolve(v, base))
    {
        state.add(link, base, None);
        return;
    }
    let mut direct = Vec::new();
    let mut players = Vec::new();
    let candidates = rx!(
        r#"(?:(?:https?:)?//[^\s<>"'\\)]+|(?:<source|<video|<iframe|<embed)\b[^>]*?\bsrc\s*=\s*["']?([^"'< >]+)|(?:file|src|video_url|player_url)["']?\s*[:=]\s*["']([^"'<>]+))"#
    );
    for caps in candidates.captures_iter(&html) {
        let Some(raw) = caps.get(1).or_else(|| caps.get(2)).or_else(|| caps.get(0)) else {
            continue;
        };
        let Some(url) = resolve(raw.as_str(), base) else {
            continue;
        };
        if url == *base {
            continue;
        }
        let same = url
            .domain()
            .is_some_and(|d| primary(d.trim_start_matches("www.")) == Some(state.site));
        if rx!(r"\.(mp4|webm|m4v|flv|m3u8)$").is_match(url.path())
            || (state.site == "sex.com" && url.path().starts_with("/video/stream"))
        {
            direct.push(url);
        } else if !same && site_host(&url) != Some(state.site) && supported(&url) {
            state.add(url, base, None);
        } else if !same
            && site_host(&url) != Some(state.site)
            && caps.get(1).is_some()
            && (rx!(r"^/(embed|player|iframe)(/|\.|$)").is_match(url.path())
                || state.site == "boysfood.com")
        {
            players.push(url);
        }
    }
    if state.items.is_empty() {
        for url in players {
            state.add(url, base, None);
        }
    }
    if state.items.is_empty() {
        for url in direct {
            let ext = url.path().rsplit_once('.').map_or("mp4", |p| p.1);
            let ext = if ext == "m3u8" { "mp4" } else { ext };
            let name = state.package.as_ref().map(|t| format!("{t}.{ext}"));
            state.add(url, base, name);
        }
    }
}

pub(super) fn fallback(state: &mut State<'_>, base: &Url, body: &str) -> Result<(), Error> {
    match state.site {
        "badjojo.com" => {
            if let Some(raw) = first(rx!(r#"<h4>Source\s*</h4>\s*<a[^>]+?url=([^"']+)"#), body)
                && let Ok(decoded) = percent_encoding::percent_decode_str(raw).decode_utf8()
                && let Some(url) = parse_http_url(&decoded, None)
            {
                state.add(url, base, None);
            } else {
                state.self_link(base);
            }
        }
        "boysfood.com" | "boobinspector.com" | "camvideos.org" | "crazyporn.xxx" | "fapbox.com"
        | "freeviewmovies.com" | "pornrabbit.com" | "stileproject.com" | "pornsteep.com"
        | "vidxporn.com" | "pornziz.com" | "xnhub.com" | "wild-pornstars.com" => {
            state.self_link(base);
        }
        "kamababax.com" => return Err(Error::NotFound),
        "hqporner.com" | "hqpornerpro.com" => hq(state, base, body)?,
        "ero-video.net" => ero(state, base, body)?,
        _ => {}
    }
    Ok(())
}

fn hq(state: &mut State<'_>, base: &Url, body: &str) -> Result<(), Error> {
    let player = first(rx!(r#"["'](/player/video\.php\?id=[a-f0-9]+)["']"#), body)
        .and_then(|v| resolve(v, base))
        .ok_or(Error::Empty)?;
    let page = state.get(&player)?;
    let best = rx!(r#"data-fluid-hd[^>]*src=["']([^"'<>]+?(\d+)\.mp4(?:\?[^"']*)?)["']"#)
        .captures_iter(&page.body)
        .filter_map(|c| {
            Some((
                c.get(2)?.as_str().parse::<u32>().ok()?,
                resolve(c.get(1)?.as_str(), &page.url)?,
            ))
        })
        .max_by_key(|p| p.0)
        .ok_or(Error::Empty)?;
    let names = rx!(r#"/actress/[^"']+["'][^>]*>([^<]+)</a>"#)
        .captures_iter(body)
        .filter_map(|c| Some(decode(c.get(1)?.as_str())))
        .collect::<Vec<_>>()
        .join(", ");
    let name = state.package.as_ref().map(|t| {
        if names.is_empty() || t.contains(&names) {
            format!("{t}.mp4")
        } else {
            format!("{names} - {t}.mp4")
        }
    });
    state.add(best.1, base, name);
    Ok(())
}

fn ero(state: &mut State<'_>, base: &Url, body: &str) -> Result<(), Error> {
    if let Some(url) = first(
        rx!(r#"<a href=["'](https?://[^"']+)["'][^>]*>\s*<i[^>]*></i>Original URL</a>"#),
        body,
    )
    .and_then(|v| resolve(v, base))
    {
        state.add(url, base, None);
    }
    if let Some(url) = first(
        rx!(r#"window\.NMA\.video\.url\s*=\s*['"](/movie/hls[^"'<>]+)"#),
        body,
    )
    .and_then(|v| resolve(v, base))
    {
        let page = state.redirect_page(&url)?.ok_or(Error::Protocol)?;
        if !page.body.trim_start().starts_with("#EXTM3U") {
            return Err(Error::Protocol);
        }
        let mut lines = page.body.lines().map(str::trim).filter(|s| !s.is_empty());
        let mut best = None;
        while let Some(line) = lines.next() {
            if line.starts_with("#EXT-X-STREAM-INF:")
                && let Some(rate) =
                    first(rx!(r"[:,]BANDWIDTH=(\d+)"), line).and_then(|v| v.parse::<u64>().ok())
                && let Some(child) = lines.next().and_then(|v| resolve(v, &page.url))
                && best.as_ref().is_none_or(|(bw, _)| rate > *bw)
            {
                best = Some((rate, child));
            }
        }
        let target = best.map_or(page.url, |(_, u)| u);
        state.add(
            target,
            base,
            state.package.as_ref().map(|t| format!("{t}.mp4")),
        );
    }
    Ok(())
}
