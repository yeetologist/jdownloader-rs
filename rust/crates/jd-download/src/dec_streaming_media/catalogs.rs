use super::{
    Error, List, Result, Value, Web, api, first, get, id, json, leaf, on_domain, post, rows, rx,
};

pub(super) fn lix(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let folder = leaf(out.source)?;
    let root = post(
        web,
        &format!("https://api.lixstreamingcaio.com/v2/s/home/resources/{folder}"),
        String::new(),
        out.source,
    )?;
    let info = rows(&root["files"]).next().ok_or(Error::NotFound)?;
    let uid = id(&root["suid"])?;
    out.title(info["display_name"].as_str());
    let mut payload = json!({"uid":uid,"dir_id":id(&info["id"])?,"page_size":20,"offset":0});
    for _ in 0..out.options.max_pages {
        let files = post(
            web,
            "https://api.lixstreamingcaio.com/v2/s/assets/d/list",
            payload.to_string(),
            out.source,
        )?;
        let before = out.items.len();
        let entries = files.as_array().ok_or(Error::Protocol)?;
        for file in entries {
            let fid = id(&file["id"])?;
            let link = format!("https://www.lixstream.com/s/{folder}?p={uid}&f={fid}");
            let old = out.items.len();
            out.add(
                &link,
                file["display_name"].as_str().map(|name| {
                    format!(
                        "{}.mp4",
                        rx!(r"(?:\.mp4)?(?:\.m3u8)?$")
                            .replace_all(name, "")
                            .trim_end_matches(".mp4")
                    )
                }),
                file["size"].as_u64(),
            );
            if out.full() {
                return Ok(());
            }
            if out.items.len() > old {
                payload["offset"] = file["update_time"].clone();
                payload["file_id"] = Value::String(fid);
            }
        }
        if entries.len() < 20 || before == out.items.len() {
            break;
        }
        if !payload["offset"].is_number() {
            return Err(Error::Protocol);
        }
    }
    Ok(())
}

pub(super) fn channel(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let html = get(web, out.source)?;
    if rx!("This channel is unavailable at your location").is_match(&html) {
        return Err(Error::Restricted);
    }
    if rx!("This channel is blocked under the following Community Guideline").is_match(&html) {
        return Err(Error::NotFound);
    }
    let channel = leaf(out.source)?;
    out.title(
        first(
            rx!(r#"itemprop=["']name["']\s+content=["']([^"']+)"#),
            &html,
        )
        .or(Some(channel)),
    );
    for _ in 0..out.options.max_pages {
        let before = out.items.len();
        let payload = json!({"channel_id":channel,"limit":10,"offset":before});
        let page = post(
            web,
            "https://api.bitchute.com/api/beta/channel/videos",
            payload.to_string(),
            out.source,
        )?;
        for video in page["videos"].as_array().ok_or(Error::Protocol)? {
            let fid = id(&video["video_id"])?;
            out.add(
                &format!("https://www.bitchute.com/video/{fid}"),
                video["video_name"].as_str().map(|s| format!("{s}.mp4")),
                None,
            );
            if out.full() {
                return Ok(());
            }
        }
        if out.items.len() - before < 10 {
            break;
        }
    }
    Ok(())
}

pub(super) fn aparat(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let path = out.source.path();
    let playlist = rx!(r"^/playlist/").is_match(path);
    let key = first(rx!(r"^/(?:v|playlist)/([a-z0-9]+)"), path).ok_or(Error::InvalidUrl)?;
    let endpoint = if playlist {
        format!("playlist/one/playlist_id/{key}")
    } else {
        format!("video/show/videohash/{key}?pr=1&mf=1")
    };
    let root = api(
        web,
        &format!("https://www.aparat.com/api/fa/v1/video/{endpoint}"),
    )?;
    let info = &root["data"];
    if matches!(info["status"].as_u64(), Some(404 | 410)) {
        return Err(Error::NotFound);
    }
    let attrs = &info["attributes"];
    out.title(
        attrs["title"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or(Some(key)),
    );
    if playlist {
        if attrs["cnt"] == 0 {
            return Err(Error::NotFound);
        }
        for video in rows(&root["included"]).filter(|v| {
            v["type"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("Video"))
        }) {
            let uid = id(&video["attributes"]["uid"])?;
            out.add(
                &format!("https://www.aparat.com/v/{uid}?playlist={key}"),
                None,
                None,
            );
            if out.full() {
                break;
            }
        }
    } else {
        if !info["type"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("VideoShow"))
        {
            return Err(Error::Protocol);
        }
        let best = rows(&attrs["file_link_all"])
            .filter_map(|v| {
                let profile = v["profile"].as_str()?;
                let height = first(rx!(r"^([0-9]+)p$"), profile)?.parse::<u32>().ok()?;
                Some((height, profile, v["urls"][0].as_str()?))
            })
            .max_by_key(|v| v.0);
        if let Some((_, profile, src)) = best {
            out.add(
                src,
                out.title.as_ref().map(|s| format!("{s}_{profile}.mp4")),
                None,
            );
        }
    }
    Ok(())
}

pub(super) fn imdb(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let mut u = out.source.clone();
    let video = rx!(r"/videogallery/?$").is_match(u.path());
    let mut last = 1;
    for page in 1..=out.options.max_pages {
        let html = get(web, &u)?.replace("pro.imdb.com", "www.imdb.com");
        if rx!(r#"(?:id="no_content"|class="ilm_notice"|video-total">\s*0–0)"#).is_match(&html) {
            return Err(Error::NotFound);
        }
        if page == 1 {
            if let Some(maximum) = rx!(r"\?page=([0-9]+)&(?:amp;)?ref_=")
                .captures_iter(&html)
                .filter_map(|c| c.get(1)?.as_str().parse::<usize>().ok())
                .max()
            {
                last = maximum;
            }
            let fallback = format!(
                "imdb.com - {}",
                first(rx!(r"([a-z]{2}[0-9]+)"), u.path()).ok_or(Error::Protocol)?
            );
            out.title(
                first(rx!(r#"itemprop=['"]url['"]>([^<]+)</a>"#), &html)
                    .or_else(|| {
                        first(
                            rx!(r"<title>\s*(.*?)(?:\s*-\s*Videos\s*-\s*IMDb)?\s*</title>"),
                            &html,
                        )
                    })
                    .or(Some(&fallback)),
            );
        }
        let before = out.items.len();
        for link in crate::crawl::extract_href_urls(&html, &u) {
            if !link.host_str().is_some_and(|h| on_domain(h, "imdb.com")) {
                continue;
            }
            let name = if video {
                first(
                    rx!(r"/(?:video|videoplayer)/(?:[\w-]+/)?vi([0-9]+)"),
                    link.path(),
                )
                .zip(out.title.as_ref())
                .map(|(n, t)| format!("{n}_{t}.mp4"))
            } else {
                first(
                    rx!(r"/(?:name|title)/[a-z]{2}[0-9]+/mediaviewer/rm([0-9]+)"),
                    link.path(),
                )
                .zip(out.title.as_ref())
                .map(|(n, t)| format!("{t}_{n}_.jpg"))
            };
            if name.is_some() {
                out.add(link.as_str(), name, None);
            }
            if out.full() {
                return Ok(());
            }
        }
        if page >= last || before == out.items.len() {
            break;
        }
        u.set_query(Some(&format!("page={}", page + 1)));
    }
    Ok(())
}
