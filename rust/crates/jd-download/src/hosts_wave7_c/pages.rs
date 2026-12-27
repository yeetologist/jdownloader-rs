use super::{
    Error, Item, Link, Method, Page, Value, Web, api, checked, decode, delay, field, first, get,
    is_file, join, json, rx, size,
};
use api::{ajax, post_json};
use jd_form::{DocumentParser, FormPart};
pub(super) fn read(link: &Link, web: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    match link.site {
        "video.mediaset.it" => api::mediaset(link, web, download),
        "hidrive.com" => api::hidrive(link, web, download),
        "dlive.tv" => api::dlive(link, web, download),
        "facecast.net" => api::facecast(link, web, download),
        "wistia.com" => api::wistia(link, web),
        "commons.wikimedia.org" => api::wiki(link, web),
        "docdroid.net" => api::doc(link, web, download),
        _ => {
            let mut url = link.url.clone();
            url.set_scheme("https").map_err(|()| Error::InvalidUrl)?;
            let mut p = get(web, &url)?;
            if link.site == "download.gg" && p.url.path().starts_with("/analyz-") {
                p = get(web, &url)?;
            }
            match link.site {
                "fileshare.ro" | "filehost.ro" => romanian(link, &p.body),
                "solidfiles.com" => solid(&p),
                "download.gg" => download_gg(link, &p, download),
                "fileim.com" => fileim(link, web, &p, download),
                "zaycev.net" => zaycev(link, web, &p, download),
                "iycdn.com" => iycdn(link, web, &p, download),
                "anime-ultime.net" => anime(link, web, &p, download),
                "hyperfileshare.com" => hyper(link, web, p, download),
                _ => Err(Error::InvalidUrl),
            }
        }
    }
}
fn bytes(raw: Option<&str>) -> Option<u64> {
    raw.and_then(|s| size(s, Some(true)))
}
fn romanian(link: &Link, h: &str) -> Result<Item, Error> {
    let n = bytes(first(rx!(r"<br>([^<]+?),\s*\d+ download-uri"), h));
    let (name, url) = if link.site == "fileshare.ro" {
        let name = first(rx!(r"<title>FileShare Download ([^<]+)</title>"), h)
            .or_else(|| first(rx!(r"<h3>([^<]+)</h3>"), h))
            .ok_or(Error::Protocol)?;
        if n.is_none() {
            return Err(Error::Protocol);
        }
        (name, first(rx!(r#"["'](/download/[^<>"']+)"#), h))
    } else {
        let name = first(rx!(r"<title>Download ([^<]+)</title>"), h)
            .or_else(|| first(rx!(r"color=blue size=2>([^<]+)<"), h))
            .unwrap_or(&link.fid);
        (
            name,
            first(
                rx!(r#"["'](https?://[^/]+\.filehost\.ro/download/[^<>"']+)"#),
                h,
            ),
        )
    };
    Ok(Item::new(decode(name), n, url))
}
fn solid(p: &Page) -> Result<Item, Error> {
    if p.url.path().contains("/error/") {
        return Err(Error::NotFound);
    }
    let h = &p.body;
    let name = first(rx!(r#"class="node-name">([^<]+)"#), h)
        .or_else(|| first(rx!(r"<title>([^<]+) [-|] Solidfiles"), h))
        .ok_or(Error::Protocol)?;
    let n = first(rx!(r#""size"\s*:\s*"?(\d+)"#), h)
        .or_else(|| first(rx!(r#"class="filesize">\(([^)]+)"#), h))
        .or_else(|| first(rx!(r"dt>File size<.*?dd>([^<]+)"), h))
        .or_else(|| first(rx!(r"</copy-button>([^<]+?) -"), h));
    let url = first(
        rx!(r#"class="direct-download regular-download"[^>]*href="([^"]+)"#),
        h,
    )
    .or_else(|| {
        first(
            rx!(r#"(https?://s\d+\.solidfilesusercontent\.com/[^"'\s]+)"#),
            h,
        )
    });
    Ok(Item::new(
        decode(name).trim().replace(' ', "_"),
        bytes(n),
        url,
    ))
}
fn download_gg(link: &Link, p: &Page, download: bool) -> Result<Item, Error> {
    let name = first(rx!(r#"class="name">([^<]+)"#), &p.body).unwrap_or(&link.fid);
    let mut item = Item::new(
        decode(name),
        bytes(first(rx!(r#"class="file-size">([^<]+)"#), &p.body)),
        None,
    );
    if download {
        let forms = DocumentParser::new()
            .map_err(|_| Error::Protocol)?
            .forms(&p.body)
            .map_err(|_| Error::Protocol)?;
        let form = forms
            .iter()
            .find(|f| {
                f.action
                    .as_ref()
                    .is_some_and(|a| rx!(r"^/?download/.+").is_match(a))
            })
            .ok_or(Error::Protocol)?;
        let mut url = join(&p.url, form.action.as_deref().ok_or(Error::Protocol)?)?;
        let mut params = url::form_urlencoded::Serializer::new(String::new());
        for part in jd_form::form_data(&form.fields, None) {
            if let FormPart::Variable { key, value } = part {
                params.append_pair(&key, value.as_deref().unwrap_or_default());
            }
        }
        let data = params.finish();
        if form.method == jd_form::method::Method::Post {
            item.post = Some(data);
        } else if !data.is_empty() {
            url.set_query(Some(&data));
        }
        item.media = Some(url.into());
    }
    Ok(item)
}
fn fileim(link: &Link, web: &mut Web<'_>, p: &Page, download: bool) -> Result<Item, Error> {
    if !is_file(p.url.as_str()) {
        return Err(Error::NotFound);
    }
    let h = &p.body;
    let name = first(rx!(r#"id="FileName" title="([^"]+)"#), h)
        .or_else(|| first(rx!(r"<title>\s*FileIM Download File\s*: ([^<]+)"), h))
        .or_else(|| first(rx!(r#"id="download_name" title="([^"]+)"#), h))
        .unwrap_or(&link.fid);
    let fields = jd_form::FieldParser::new()
        .map_err(|_| Error::Protocol)?
        .parse_detailed_fields(h);
    let input = |key: &str| {
        fields
            .iter()
            .find(|f| f.field.key.as_deref() == Some(key))
            .and_then(|f| f.field.value.as_deref())
    };
    let mut item = Item::new(
        decode(name),
        bytes(input("download_filesize").or_else(|| first(rx!(r#"id="FileSize">([^<]+)"#), h))),
        None,
    );
    if download {
        let mip = input("download_mip").ok_or(Error::Protocol)?;
        let args = input("download_args").ok_or(Error::Protocol)?;
        if input("download_fonlycode").is_none() || !rx!(r"download\.fid=\d+;").is_match(h) {
            return Err(Error::Protocol);
        }
        let servers = ajax(
            web,
            &join(&p.url, "/ajax/download/getdownservers.ashx?type=0")?,
            Method::Get,
        )?;
        let data: Value =
            serde_json::from_str(&decode(&servers.body)).map_err(|_| Error::Protocol)?;
        let domain = field(&data[0]["domain"])?;
        let mut url = join(&p.url, "/ajax/download/setperdown.ashx")?;
        url.query_pairs_mut()
            .append_pair("mip", mip)
            .append_pair("args", args);
        let path = ajax(web, &url, Method::Get)?;
        let slug = rx!(r"[^a-z0-9]").replace_all(&item.name, "_");
        web.pause(2)?;
        item.media = Some(format!(
            "https://{domain}/download/{}/{args}/{slug}",
            path.body.trim()
        ));
    }
    Ok(item)
}
fn estimate(h: &str) -> Option<u64> {
    let rate = first(rx!(r#"content="(\d+)kbps"[^>]*itemProp="bitrate""#), h)?
        .parse::<u64>()
        .ok()?;
    let c = rx!(r"PT00H0(\d+)M(\d+)S").captures(h)?;
    let secs = c
        .get(1)?
        .as_str()
        .parse::<u64>()
        .ok()?
        .checked_mul(60)?
        .checked_add(c.get(2)?.as_str().parse().ok()?)?;
    secs.checked_mul(rate)?.checked_mul(128)
}
fn zaycev(link: &Link, web: &mut Web<'_>, p: &Page, download: bool) -> Result<Item, Error> {
    let h = &p.body;
    if p.url != link.url || rx!(r#"http-equiv=["']?refresh"#).is_match(h) {
        return Err(Error::NotFound);
    }
    let name = first(rx!(r#"alt="([^"]+)"[^>]*placeholder="/track\.svg""#), h)
        .or_else(|| first(rx!(r"ТРЕК\s*</span>\s*<h1[^>]*>\s*([^<]+)"), h))
        .unwrap_or(&link.fid);
    let n = bytes(first(
        rx!(r#"content="([^"]+)"[^>]*itemProp="contentSize""#),
        h,
    ))
    .or_else(|| estimate(h));
    let mut item = Item::new(format!("{}.mp3", decode(name).trim()), n, None);
    if download {
        let base = join(&p.url, "/api/external/track/")?;
        let data = post_json(
            web,
            &join(&base, "filezmeta/")?,
            &serde_json::json!({"trackIds":[link.fid],"subscription":false}),
        )?;
        let track = &data["tracks"][0];
        item.media = Some(if let Ok(id) = field(&track["download"]) {
            get(web, &join(&base, &format!("download/{id}"))?)?
                .body
                .trim()
                .into()
        } else {
            let id = field(&track["streaming"])?;
            let stream = json(&get(web, &join(&base, &format!("play/{id}"))?)?)?;
            field(&stream["url"])?.into()
        });
    }
    Ok(item)
}
fn wait(web: &Web<'_>, secs: u64) -> Result<(), Error> {
    if secs > 180 {
        return Err(delay(secs));
    }
    Ok(web.pause(secs)?)
}
fn iycdn(link: &Link, web: &mut Web<'_>, p: &Page, download: bool) -> Result<Item, Error> {
    let h = &p.body;
    let id = &link.fid;
    let name = first(rx!(r#"/file-\d+\.html\]([^"<]+)\[/url\]"#), h).unwrap_or(id);
    let mut item = Item::new(
        decode(name),
        first(rx!(r">\s*文件大小\s*:([^<]+)"), h).and_then(|v| size(&format!("{v}b"), Some(true))),
        None,
    );
    if !download {
        return Ok(item);
    }
    if h.contains("action=get_vip_fl") {
        let reply = checked(web.page(
            Method::Post(format!("action=get_vip_fl&file_id={id}")),
            &join(&p.url, "/ajax.php")?,
        )?)?;
        let mut mirrors = reply
            .body
            .trim()
            .strip_prefix("true|")
            .ok_or(Error::Protocol)?
            .split('|')
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        item.media = mirrors.next();
        item.mirrors = mirrors.collect();
    } else {
        let down = format!("/down-{id}.html");
        let next;
        let page = if h.contains(&down) {
            next = get(web, &join(&p.url, &down)?)?;
            &next
        } else {
            p
        };
        if page.body.contains("imagecode.php") {
            return Err(Error::CaptchaRequired);
        }
        let action = first(rx!(r"url\s*:\s*'([^']+)'"), &page.body)
            .unwrap_or("ajax.php")
            .trim_start_matches('/');
        let reply = ajax(
            web,
            &join(&page.url, &format!("/{action}"))?,
            Method::Post(format!("action=load_down_addr2&file_id={id}")),
        )?;
        let mut mirrors = rx!(r#""([^"]*dl2?\.php[^"]+)""#)
            .captures_iter(&reply.body)
            .filter_map(|c| Some(c.get(1)?.as_str().to_owned()));
        item.media = mirrors.next();
        item.mirrors = mirrors.collect();
        if item.media.is_none() && (page.body.contains("vip.php") || reply.body.contains("vip.php"))
        {
            return Err(Error::AccountRequired);
        }
    }
    Ok(item)
}
fn anime(link: &Link, web: &mut Web<'_>, p: &Page, download: bool) -> Result<Item, Error> {
    let h = &p.body;
    let name = first(rx!(r"<h1>([^<]+)</h1>"), h)
        .map(decode)
        .or_else(|| first(rx!(r"/info-0-1/\d+/([^/]+)"), p.url.path()).map(|v| v.replace('-', " ")))
        .unwrap_or_else(|| link.fid.clone());
    let n = first(rx!(r"Taille\s*:\s*([^<]*)<br\s*/?>"), h);
    if n == Some("") {
        return Err(Error::NotFound);
    }
    let ext = first(rx!(r"Conteneur\s*:\s*([a-z0-9]+)"), h).unwrap_or("mp4");
    let direct = first(rx!(r#"(/ddl/\d+/orig/[^/#"]+)""#), h)
        .filter(|s| s.starts_with(&format!("/ddl/{}/", link.fid)));
    let mut item = Item::new(format!("{}.{ext}", name.trim()), bytes(n), direct);
    if download && direct.is_none() {
        let url = join(&p.url, "/ddl/authorized_download.php")?;
        let post = || Method::Post(format!("idfile={}&type=orig", link.fid));
        let mut data = json(&ajax(web, &url, post())?)?;
        if data["link"].is_null() {
            wait(web, data["wait"].as_u64().ok_or(Error::Protocol)?)?;
            data = json(&ajax(web, &url, post())?)?;
        }
        item.media = Some(field(&data["link"]).map_err(|_| delay(60))?.into());
    }
    Ok(item)
}
fn hyper(link: &Link, web: &mut Web<'_>, mut p: Page, download: bool) -> Result<Item, Error> {
    if let Some(url) = first(rx!(r#"The document has moved <a href="([^"]+)"#), &p.body) {
        p = get(web, &join(&p.url, &decode(url))?)?;
    }
    if rx!(r"Not Found").is_match(&p.body) {
        return Err(Error::NotFound);
    }
    let name = first(rx!(r"<title>Download ([^<]+)"), &p.body)
        .or_else(|| first(rx!(r"<span>Download([^<]+)"), &p.body))
        .unwrap_or(&link.fid);
    let n = first(rx!(r"File size:.*?strong>([^<]+)"), &p.body)
        .and_then(|s| size(&format!("{s}B"), Some(true)));
    let mut item = Item::new(decode(name), n, None);
    if download {
        let step = |p: &Page| {
            let html = decode(&p.body);
            let path = first(
                rx!(r#"href="(download\.php\?code=[a-f0-9]+&sid=[a-f0-9]+&s=\d)""#),
                &html,
            )
            .ok_or(Error::Protocol)?;
            join(&p.url, path)
        };
        let next = get(web, &step(&p)?)?;
        item.media = Some(step(&next)?.into());
    }
    Ok(item)
}
