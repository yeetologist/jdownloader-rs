use super::{
    Error, List, Method, Result, Url, Value, Web, checked, data, get, id, json, number, param,
    parse, rows, rx, site_host, string, unescape,
};

pub(super) fn pcloud(web: &mut Web<'_>, u: &Url, out: &mut List<'_>) -> Result<()> {
    let code = param(u, "code").ok_or(Error::InvalidUrl)?;
    let eu = rx!(r"e\d*\.pcloud\.(com|link)$").is_match(u.host_str().ok_or(Error::InvalidUrl)?);
    let mut api = parse(if eu {
        "https://eapi.pcloud.com/showpublink"
    } else {
        "https://api.pcloud.com/showpublink"
    })?;
    api.query_pairs_mut().append_pair("code", &code);
    if let Some(pw) = &out.options.password {
        api.query_pairs_mut().append_pair("linkpassword", pw);
    }
    let v = data(web, &api)?;
    match number(&v["result"]) {
        Some(2258 | 1125) => return Err(Error::PasswordRequired),
        Some(7002 | 7003) => return Err(Error::NotFound),
        Some(0) | None => (),
        _ => return Err(Error::Protocol),
    }
    let wanted = param(u, "folder");
    let mut pending = vec![(&v["metadata"], String::new(), wanted.is_none())];
    while let Some((item, path, active)) = pending.pop() {
        if !out.more() {
            break;
        }
        web.check()?;
        let name = id(&item["name"])?;
        if item["isfolder"] == true {
            let selected = active || string(&item["folderid"]) == wanted;
            let dir = if selected {
                out.title.get_or_insert_with(|| name.clone());
                format!("{path}/{name}")
            } else {
                String::new()
            };
            for child in rows(&item["contents"])?.iter().rev() {
                pending.push((child, dir.clone(), selected));
            }
        } else if active {
            let mut file = u.clone();
            file.query_pairs_mut()
                .append_pair("fileid", &id(&item["fileid"])?);
            out.add(file, Some(name), number(&item["size"]), Some(path));
        }
    }
    Ok(())
}

fn drive_params(u: &Url) -> Option<(String, String)> {
    Some((
        param(u, "cid")?,
        param(u, "resid").or_else(|| param(u, "id"))?,
    ))
}
pub(super) fn drive(web: &mut Web<'_>, mut u: Url, out: &mut List<'_>) -> Result<()> {
    if drive_params(&u).is_none() {
        u = get(web, &u)?.url;
    }
    let (cid, rid) = drive_params(&u).ok_or(Error::Unsupported)?;
    let mut api = parse("https://api.onedrive.com/v1.0/drives")?;
    api.path_segments_mut()
        .map_err(|()| Error::Protocol)?
        .extend([&cid.to_ascii_lowercase(), "items", &rid]);
    if let Some(key) = param(&u, "authkey") {
        api.query_pairs_mut().append_pair("authKey", &key);
    }
    let root = data(web, &api)?;
    if !root["error"].is_null() {
        return Err(Error::NotFound);
    }
    if root["folder"].is_null() {
        return drive_item(&root, &u, out);
    }
    out.title = string(&root["pathFromRoot"]).or_else(|| string(&root["name"]));
    api.path_segments_mut()
        .map_err(|()| Error::Protocol)?
        .push("children");
    api.query_pairs_mut()
        .append_pair("$top", "100")
        .append_pair("$count", "true");
    while out.page() {
        let v = data(web, &api)?;
        for item in rows(&v["value"])? {
            if !out.more() {
                break;
            }
            drive_item(item, &u, out)?;
        }
        let Some(next) = v["@odata.nextLink"].as_str() else {
            break;
        };
        api = api.join(next).map_err(|_| Error::Protocol)?;
        if api.host_str() != Some("api.onedrive.com") {
            return Err(Error::Protocol);
        }
    }
    Ok(())
}
fn drive_item(item: &Value, u: &Url, out: &mut List<'_>) -> Result<()> {
    let target = if item["folder"].is_object() {
        let mut folder = parse("https://onedrive.live.com/")?;
        folder
            .query_pairs_mut()
            .append_pair("cid", &param(u, "cid").ok_or(Error::Protocol)?)
            .append_pair("id", &id(&item["id"])?);
        if let Some(key) = param(u, "authkey") {
            folder.query_pairs_mut().append_pair("authkey", &key);
        }
        folder
    } else {
        parse(&id(&item["webUrl"])?)?
    };
    let dir = item["pathFromRoot"]
        .as_str()
        .and_then(|s| s.rsplit_once('/'))
        .map(|(p, _)| p.to_owned())
        .or_else(|| out.title.clone());
    out.add(target, string(&item["name"]), number(&item["size"]), dir);
    Ok(())
}

fn yandex_key(u: &Url) -> Result<(String, String)> {
    if u.path().starts_with("/d/") || u.path().starts_with("/i/") {
        let mut key = u.clone();
        key.set_query(None);
        key.set_fragment(None);
        let (base, tail) = u.path()[3..]
            .split_once('/')
            .unwrap_or_else(|| (&u.path()[3..], ""));
        key.set_path(&format!("{}{base}", &u.path()[..3]));
        return Ok((key.into(), format!("/{}", unescape(tail))));
    }
    let raw = param(u, "hash")
        .or_else(|| param(u, "url").map(|s| s.trim_start_matches("ya-disk-public://").to_owned()))
        .or_else(|| u.fragment().map(unescape))
        .ok_or(Error::InvalidUrl)?;
    Ok(raw.split_once(":/").map_or_else(
        || (raw.clone(), "/".to_owned()),
        |(k, p)| (k.to_owned(), format!("/{p}")),
    ))
}
pub(super) fn yandex(web: &mut Web<'_>, u: &Url, out: &mut List<'_>) -> Result<()> {
    let (key, path) = yandex_key(u)?;
    let mut offset = 0;
    while out.page() {
        let mut api = parse("https://cloud-api.yandex.com/v1/disk/public/resources")?;
        api.query_pairs_mut()
            .append_pair("limit", "200")
            .append_pair("public_key", &key)
            .append_pair("path", &path)
            .append_pair("offset", &offset.to_string());
        let v = data(web, &api)?;
        if v["type"] == "file" {
            out.add(u.clone(), string(&v["name"]), number(&v["size"]), None);
            break;
        }
        out.title = string(&v["name"]);
        let embedded = &v["_embedded"];
        let entries = rows(&embedded["items"])?;
        for entry in entries {
            if !out.more() {
                break;
            }
            let mut link = parse("https://disk.yandex.com/public")?;
            let hash = v["public_key"].as_str().unwrap_or(&key);
            link.query_pairs_mut()
                .append_pair("hash", &format!("{hash}:{}", id(&entry["path"])?));
            out.add(
                link,
                string(&entry["name"]),
                number(&entry["size"]),
                out.title.clone(),
            );
        }
        offset += entries.len() as u64;
        if entries.is_empty()
            || number(&embedded["total"]).map_or(entries.len() < 200, |n| offset >= n)
        {
            break;
        }
    }
    Ok(())
}

pub(super) fn mail(web: &mut Web<'_>, u: &Url, out: &mut List<'_>) -> Result<()> {
    let path = unescape(u.path());
    let mut api = parse("https://cloud.mail.ru/api/v2/folder")?;
    let mut fields = url::form_urlencoded::Serializer::new(String::new());
    fields
        .append_pair("sort", r#"{"type":"name","order":"asc"}"#)
        .append_pair("api", "2")
        .append_pair("build", "cloudweb-11674-72-8-0.202012151755");
    let v = if let Some(key) = path.strip_prefix("/public/") {
        fields
            .append_pair("weblink", key.trim_end_matches('/'))
            .append_pair("offset", "0");
        let q = fields.finish();
        api.set_query(Some(&format!("{q}&limit=0")));
        let root = data(web, &api)?;
        let count = &root["body"]["count"];
        let total = number(&count["files"])
            .unwrap_or_default()
            .saturating_add(number(&count["folders"]).unwrap_or_default());
        if total == 0 {
            root
        } else {
            api.set_query(Some(&format!(
                "{q}&limit={}",
                total.min(out.options.max_items as u64)
            )));
            data(web, &api)?
        }
    } else {
        api.set_path("/api/v2/batch");
        fields
            .append_pair("files", path.rsplit('/').next().ok_or(Error::InvalidUrl)?)
            .append_pair("batch", r#"[{"method":"folder/tree"},{"method":"folder"}]"#);
        json(&checked(web.page(Method::Post(fields.finish()), &api)?)?.body)?
    };
    if matches!(number(&v["status"]), Some(400 | 404)) {
        return Err(Error::NotFound);
    }
    let body = &v["body"];
    out.title = string(&body["name"]).filter(|s| s != "/");
    for item in rows(&body["list"])?.iter().take(out.options.max_items) {
        if item["uflr"] == "illegal" {
            continue;
        }
        let mut file = parse("https://cloud.mail.ru/public")?;
        let key = id(&item["weblink"])?;
        file.path_segments_mut()
            .map_err(|()| Error::Protocol)?
            .extend(key.trim_start_matches('/').split('/'));
        let name = string(&item["name"]);
        let dir = if item["kind"] == "folder" {
            file.path_segments_mut()
                .map_err(|()| Error::Protocol)?
                .pop_if_empty()
                .push("");
            Some(format!(
                "{}/{}",
                out.title.as_deref().unwrap_or_default(),
                name.as_deref().unwrap_or_default()
            ))
        } else {
            out.title.clone()
        };
        out.add(file, name, number(&item["size"]), dir);
    }
    Ok(())
}

fn verify(web: &mut Web<'_>, surl: &str, out: &List<'_>) -> Result<()> {
    let pass = out
        .options
        .password
        .as_ref()
        .ok_or(Error::PasswordRequired)?;
    let mut api = parse(
        "https://www.terabox.com/share/verify?app_id=250528&web=1&channel=dubox&clienttype=0",
    )?;
    api.query_pairs_mut().append_pair("surl", surl);
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("pwd", pass)
        .append_pair("vcode", "")
        .append_pair("vcode_str", "")
        .finish();
    let v = json(&checked(web.page(Method::Post(body), &api)?)?.body)?;
    match v["errno"].as_i64() {
        Some(0) => Ok(()),
        Some(-62) => Err(Error::CaptchaRequired),
        _ => Err(Error::PasswordRequired),
    }
}
pub(super) fn tera(web: &mut Web<'_>, u: &Url, out: &mut List<'_>) -> Result<()> {
    if u.path().starts_with("/sl/") {
        let page = get(web, u)?;
        if site_host(&page.url) != Some("terabox.com") || page.url == *u {
            return Err(Error::NotFound);
        }
        out.add(page.url, None, None, None);
        return Ok(());
    }
    let surl = param(u, "surl")
        .or_else(|| u.path().strip_prefix("/s/").map(str::to_owned))
        .ok_or(Error::InvalidUrl)?;
    let dir = param(u, "dir").or_else(|| param(u, "path"));
    out.title = dir.clone().or_else(|| Some(surl.clone()));
    while out.page() {
        let mut api = parse(
            "https://www.terabox.com/share/list?app_id=250528&web=1&channel=dubox&clienttype=0&jsToken=&num=20",
        )?;
        api.query_pairs_mut()
            .append_pair("shorturl", &surl)
            .append_pair("page", &out.pages.to_string());
        if let Some(d) = &dir {
            api.query_pairs_mut().append_pair("dir", d);
        } else {
            api.query_pairs_mut().append_pair("root", "1");
        }
        let mut v = data(web, &api)?;
        if v["errno"] == -9 {
            verify(web, &surl, out)?;
            v = data(web, &api)?;
        }
        match v["errno"].as_i64() {
            Some(0) => (),
            Some(-9) => return Err(Error::PasswordRequired),
            Some(-62 | 400_210) => return Err(Error::CaptchaRequired),
            Some(-6) => return Err(Error::AccountRequired),
            Some(-20) => return Err(Error::RateLimited(None)),
            _ => return Err(Error::NotFound),
        }
        let entries = rows(&v["list"])?;
        for item in entries {
            if !out.more() {
                break;
            }
            let folder = number(&item["isdir"]) == Some(1);
            let mut url = parse(if folder {
                "https://www.terabox.com/web/share/link"
            } else {
                "https://www.terabox.com/sharing/link"
            })?;
            url.query_pairs_mut().append_pair("surl", &surl);
            let path = id(&item["path"])?;
            let parent = path.rsplit_once('/').map(|(p, _)| p.to_owned());
            if folder {
                url.query_pairs_mut().append_pair("path", &path);
            } else {
                if let Some(p) = &parent {
                    url.query_pairs_mut().append_pair("dir", p);
                }
                url.query_pairs_mut()
                    .append_pair("fsid", &id(&item["fs_id"])?)
                    .append_pair("fileName", &id(&item["server_filename"])?);
            }
            out.add(
                url,
                string(&item["server_filename"]),
                number(&item["size"]),
                parent,
            );
        }
        if entries.len() < 20 || v["has_more"] == false {
            break;
        }
    }
    Ok(())
}
