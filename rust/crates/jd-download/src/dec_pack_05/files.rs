use super::{
    Entry, Error, HeaderMap, List, Method, Page, Result, Web, checked, decode, field, first, get,
    header, join, json, mirrors, parse_http_url, read_text, required, rows, rx, size, values,
};

pub(super) fn banana(w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let u = out.source;
    if u.path() == "/linkfilter" {
        let target = u
            .query_pairs()
            .find(|(k, _)| k == "url")
            .ok_or(Error::Protocol)?
            .1;
        out.push(Entry::new(
            parse_http_url(&target, None).ok_or(Error::Protocol)?,
        ));
        return Ok(());
    }
    let id = required(rx!(r"/mods/(\d+)"), u.path())?;
    let data = json(&get(w, &join(u, &format!("/apiv12/Mod/{id}/ProfilePage"))?)?.body)?;
    let name = field(&data["_sName"])?;
    for file in rows(&data["_aFiles"]) {
        let version = file["_sVersion"].as_str().ok_or(Error::Protocol)?;
        let group = format!("{name}_v{version}");
        out.push(
            Entry::new(join(u, field(&file["_sDownloadUrl"])?)?)
                .with_name(Some(field(&file["_sFile"])?.to_owned()))
                .with_size(file["_nFilesize"].as_u64())
                .with_package(Some(group.clone()))
                .with_subdir(Some(group)),
        );
        if out.full() {
            return Ok(());
        }
    }
    for file in rows(&data["_aAlternateFileSources"]) {
        out.add(u, field(&file["url"])?)?;
        if out.full() {
            break;
        }
    }
    Ok(())
}

fn submit(w: &mut Web<'_>, p: &Page, photo: bool, password: &str) -> Result<Page> {
    let forms = jd_form::DocumentParser::new()
        .map_err(|_| Error::Protocol)?
        .forms(&p.body)
        .map_err(|_| Error::Protocol)?;
    let marker = if photo {
        "GuestAccessGuestLoginForm"
    } else {
        "check_pass"
    };
    let form = forms
        .into_iter()
        .find(|f| f.html.contains(marker))
        .ok_or(Error::Protocol)?;
    let action = match form.action.filter(|s| !s.is_empty()) {
        Some(path) => join(&p.url, &path)?,
        None => p.url.clone(),
    };
    if action.origin() != p.url.origin() {
        return Err(Error::Restricted);
    }
    let mut body = url::form_urlencoded::Serializer::new(String::new());
    let mut found = false;
    for input in form.fields {
        let f = input.field;
        let Some(key) = f.key.filter(|_| !f.disabled) else {
            continue;
        };
        if (photo && key == "data[GuestAccess][code][]") || (!photo && key.starts_with("dcode")) {
            body.append_pair(&key, password);
            found = true;
        } else {
            body.append_pair(&key, f.value.as_deref().map_or("", |v| v));
        }
    }
    if !found {
        if !photo {
            return Err(Error::Protocol);
        }
        body.append_pair("data[GuestAccess][code][]", password);
    }
    checked(w.page(Method::Post(body.finish()), &action)?)
}

pub(super) fn protected(w: &mut Web<'_>, out: &mut List<'_>, site: &str) -> Result<()> {
    let photo = site == "fotograf.de";
    let mut p = w.page(Method::Get, out.source)?;
    if photo && (p.status == 404 || !p.body.contains("GuestAccessGuestLoginForm")) {
        p = w.page(Method::Get, &join(out.source, "/login")?)?;
    }
    p = checked(p)?;
    if photo && !p.body.contains("GuestAccessGuestLoginForm") {
        return Err(Error::NotFound);
    }
    let password = if photo || p.body.contains("check_pass") {
        if p.url.origin() != out.source.origin() {
            return Err(Error::Restricted);
        }
        let pass = out
            .options
            .password
            .as_deref()
            .ok_or(Error::PasswordRequired)?;
        p = submit(w, &p, photo, pass)?;
        Some(pass.to_owned())
    } else {
        None
    };
    if photo {
        return photos(w, out, &p, password.as_deref());
    }
    if p.body.contains("check_pass") {
        return Err(Error::PasswordRequired);
    }
    if p.body.contains("업로드 파일이 없습니다") {
        return Err(Error::NotFound);
    }
    out.title = first(rx!(r#"<h5 class=["']title["']>\s*([^<]+)"#), &p.body)
        .or_else(|| out.source.path().strip_prefix("/d/"))
        .map(decode);
    for row in p.body.split("</tr>") {
        let Some(id) = first(rx!(r"/Act/fileDown/([a-f0-9]{32})"), row) else {
            continue;
        };
        let mut cols = values(
            rx!(r#"<td class=["']visible-md[^"']*["'][^>]*>([^<]+)"#),
            row,
        );
        let name = cols.nth(1).ok_or(Error::Protocol)?;
        out.push(
            Entry::new(join(&p.url, &format!("/Act/fileDown/{id}"))?)
                .with_name(Some(decode(name)))
                .with_size(cols.next().and_then(|s| size(s, Some(true))))
                .with_password(password.clone())
                .with_referer(Some(p.url.clone())),
        );
        if out.full() {
            break;
        }
    }
    if out.items.is_empty() {
        return Err(Error::Protocol);
    }
    Ok(())
}

fn photos(w: &mut Web<'_>, out: &mut List<'_>, p: &Page, password: Option<&str>) -> Result<()> {
    if p.body
        .contains("Wir verleihen Ihren Fotos gerade den letzten Schliff")
    {
        return Err(Error::RateLimited(None));
    }
    let path = first(rx!(r"(/funnel/overview/\d+)"), &p.body).ok_or(Error::PasswordRequired)?;
    let page = get(w, &join(&p.url, path)?)?;
    let b = &page.body;
    if let Some(title) = first(rx!(r#"class=["']ws-title["']>([^<]+)"#), b) {
        let mut parts = Vec::new();
        if let Some(author) = first(rx!(r"<title>([^<]+)"), b) {
            parts.push(author.trim());
        }
        parts.push(title.trim());
        if let Some(other) = first(rx!(r#"class=["']ws-secondary["']>([^<]+)"#), b)
            .filter(|s| s.trim() != title.trim())
        {
            parts.push(other.trim());
        }
        out.title = Some(decode(&parts.join(" - ")));
    }
    let path = required(rx!(r"(/shop/photo/[a-f0-9-]+)"), b)?;
    let detail = get(w, &join(&page.url, path)?)?;
    let data = json(required(
        rx!(r"Photo\.setData\((\[.*?\])\);"),
        &detail.body,
    )?)?;
    for file in rows(&data) {
        let url = join(
            &detail.url,
            &field(&file["photoUrlL"])?.replacen("_l.jpg", "_xl.jpg", 1),
        )?;
        let ext = url.path().rsplit_once('.').map_or("jpg", |(_, e)| e);
        let name = file["photoName"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|s| format!("{}.{ext}", s.trim().trim_end_matches(&format!(".{ext}"))));
        out.push(
            Entry::new(url)
                .with_name(name)
                .with_password(password.map(str::to_owned)),
        );
        if out.full() {
            break;
        }
    }
    Ok(())
}

pub(super) fn download(w: &mut Web<'_>, out: &mut List<'_>, site: &str) -> Result<()> {
    let u = out.source;
    if site == "4players.de" {
        let id = required(rx!(r"/download/(\d+)/"), u.path())?;
        let root = format!("https://www.4players.de/cs.php/download_start/-/download/{id}");
        for path in [
            format!("{root}/0/index.html"),
            format!("https://www.4players.de/download_start/-/download/{id}/1/index.html"),
        ] {
            mirrors::single(w, &join(u, &path)?)?;
        }
        return out.add(u, &format!("{root}/1/index.html"));
    }
    if site == "free-loops.com" {
        return loops(w, out);
    }
    if site == "filehippo.com" {
        w.seed_domain(site, "FH_PreferredCulture", "en-US");
    }
    let p = get(w, u)?;
    let b = &p.body;
    if rx!(r">\s*(?:404 Error|Sorry the page you requested could not be found|Файла не существует или он был удалён с сервера|Файл не найден|Если у вас пишет файл не найден)").is_match(b){return Err(Error::NotFound)}
    match site {
        "filehippo.com" => {
            out.title = first(rx!(r"<h3>([^<]+)"), b)
                .map(|s| format!("filehippo.com - {}", decode(s.trim())));
            out.links(&p,rx!(r#"["'](https?://(?:www\.)?filehippo\.com/(?:[a-z]{2}/)?download[^<>"']*)["']\s+class=["']update-download-link["']"#))?;
        }
        "file.karelia.ru" => return karelia(out, &p),
        _ => {
            let link = required(
                rx!(r#"href=["']([^"'<>]+)["']\s+class=["']download["']"#),
                b,
            )?;
            if let Some(url) = parse_http_url(link, None) {
                out.push(Entry::new(url));
            } else {
                let name = link.rsplit_once('/').ok_or(Error::Protocol)?.1;
                let bytes = first(rx!(r"Скачать[^<>]*?(\d+\.\d{1,2} [a-z]{2,5})<"), b)
                    .and_then(|s| size(s, Some(true)));
                out.push(
                    Entry::new(u.clone())
                        .with_name(Some(decode(name)))
                        .with_size(bytes),
                );
            }
        }
    }
    if out.items.is_empty() {
        return Err(Error::Protocol);
    }
    Ok(())
}

fn karelia(out: &mut List<'_>, p: &Page) -> Result<()> {
    let mut rows = values(
        rx!(r##"(<a href=["']#["']\s*data-href.*?select_to_zip selected)"##),
        &p.body,
    )
    .peekable();
    while let Some(row) = rows.next() {
        let Some(link) = first(rx!(r#"data-href=["'](http[^"']+)"#), row) else {
            continue;
        };
        let Some(name) = first(rx!(r#"title=["']([^"']+)"#), row) else {
            continue;
        };
        let bytes = first(rx!(r#"data-filesize=["']([^"']+)"#), row).and_then(|s| {
            size(
                &s.replace("Гбайта", "GB")
                    .replace("Мбайта", "MB")
                    .replace("Мбайт", "MB")
                    .replace("Кбайта", "kb"),
                Some(true),
            )
        });
        out.push(
            Entry::new(join(&p.url, link)?)
                .with_name(Some(decode(name)))
                .with_size(bytes)
                .with_referer(Some(p.url.clone())),
        );
        if rows.peek().is_some() {
            out.title = Some(
                first(rx!(r#"class=["']title["']>\s*<h2>([^<]+)"#), &p.body)
                    .map_or_else(|| out.source.path().trim_matches('/').to_owned(), decode),
            );
        }
        if out.full() {
            break;
        }
    }
    Ok(())
}

fn loops(w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let id = required(rx!(r"^/(\d+)"), out.source.path())?;
    let u = join(
        out.source,
        &format!("https://free-loops.com/force-audio.php?id={id}"),
    )?;
    let response = w.get_headers(&u, &HeaderMap::new())?;
    if response.status() == 404 {
        return Err(Error::NotFound);
    }
    if !response.status().is_success() {
        return Err(Error::Protocol);
    }
    let headers = response.headers();
    let name = jd_form::disposition::filename(
        headers
            .get(header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok()),
    );
    if name.is_none()
        && !headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("audio/") || v.starts_with("application/"))
    {
        let text = read_text(response)?;
        if text.contains("The file doesn't seem to be here")
            || text.contains("Go back and try another file")
        {
            return Err(Error::NotFound);
        }
        return Err(Error::Protocol);
    }
    let len = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse().ok());
    out.push(Entry::new(u).with_name(name).with_size(len));
    Ok(())
}
