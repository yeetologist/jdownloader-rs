use super::{
    Engine, Error, HeaderMap, HeaderValue, List, Method, Result, STANDARD, Value, Web, data,
    decoded, field, first, get, header, json, parse, parse_http_url, request, rows, rx,
    safe_component, site_host,
};

fn id(v: &Value) -> Result<String> {
    if let Some(n) = v.as_u64() {
        return Ok(n.to_string());
    }
    let s = field(v)?;
    if !rx!(r"^[a-z0-9_-]+$").is_match(s) {
        return Err(Error::Protocol);
    }
    Ok(s.to_owned())
}
fn password(e: Error) -> Error {
    if e == Error::Restricted {
        Error::PasswordRequired
    } else {
        e
    }
}
pub(super) fn hide(w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let key = out.last().to_owned();
    if key.replace('-', "").len() != 32 {
        return Err(Error::NotFound);
    }
    let root = format!("https://api.hide.cx/containers/{key}");
    let mut headers = HeaderMap::new();
    headers.insert(
        header::ACCEPT,
        HeaderValue::from_static("application/json, text/plain, */*"),
    );
    let response = if let Some(pass) = &out.options.password {
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        request(
            w,
            &format!("{root}/unlock"),
            Method::Post(json!({"password":pass}).to_string()),
            &headers,
        )
    } else {
        request(w, &root, Method::Get, &headers)
    };
    let v = data(&response.map_err(password)?)?;
    out.title(Some(
        v["name"].as_str().filter(|s| !s.is_empty()).unwrap_or(&key),
    ));
    let mut offline = false;
    for f in rows(&v["links"]) {
        if out.full() {
            break;
        }
        if matches!(f["link_status"].as_str(), Some("offline" | "deleted")) {
            offline = true;
            continue;
        }
        let details;
        let raw = if let Some(s) = f["hoster_url"].as_str() {
            s
        } else {
            details = data(&request(
                w,
                &format!("{root}/links/{}", id(&f["id"])?),
                Method::Get,
                &headers,
            )?)?;
            field(&details["url"])?
        };
        let name = f["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| f["file"].as_str());
        if let Some(e) = out.add(parse(raw)?.as_str(), name) {
            e.size = f["link_size"].as_u64();
        }
    }
    if offline && out.items.is_empty() {
        return Err(Error::NotFound);
    }
    Ok(())
}
pub(super) fn drive(w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let root = "https://my.hidrive.com/api";
    let source = out.source;
    let rest = source
        .path()
        .strip_prefix("/share/")
        .ok_or(Error::InvalidUrl)?;
    let (key, suffix) = rest.split_once('/').unwrap_or((rest, ""));
    if key.is_empty() {
        return Err(Error::InvalidUrl);
    }
    let path = source
        .fragment()
        .and_then(|s| s.strip_prefix('$'))
        .map_or_else(|| format!("/{suffix}"), str::to_owned);
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    form.append_pair("id", &decoded(key));
    let info = data(&get(w, &format!("{root}/share/info?{}", form.finish()))?)?;
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    form.append_pair("id", &decoded(key));
    if let Some(p) = &out.options.password {
        form.append_pair("password", p);
    } else if info["has_password"] == true {
        return Err(Error::PasswordRequired);
    }
    let token = data(
        &request(
            w,
            &format!("{root}/share/token"),
            Method::Post(form.finish()),
            &HeaderMap::new(),
        )
        .map_err(password)?,
    )?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {}", field(&token["access_token"])?))
            .map_err(|_| Error::Protocol)?,
    );
    let mut dir = parse(&format!("{root}/dir"))?;
    dir.query_pairs_mut().append_pair("path",&decoded(&path)).append_pair("fields","id,path,readable,writable,members.id,members.parent_id,members.name,members.mtime,members.mime_type,members.path,members.readable,members.writable,members.type,members.image.width,members.image.height,members.image.exif.Orientation,members.size").append_pair("members","all").append_pair("limit","0,5000").append_pair("sort","none");
    let v = data(&request(w, dir.as_str(), Method::Get, &headers)?)?;
    let title = field(&token["root_name"])?;
    out.title(Some(title));
    let base = format!("https://my.hidrive.com/share/{key}");
    let pass = &out.options.password;
    for m in rows(&v["members"]) {
        if out.full() {
            break;
        }
        let (url, folder) = match m["type"].as_str() {
            Some("dir") => {
                let sub = field(&m["path"])?;
                (format!("{base}#${sub}"), sub)
            }
            Some("file") => (format!("{base}#file_id={}", id(&m["id"])?), path.as_str()),
            _ => continue,
        };
        if let Some(e) = out.add(&url, m["name"].as_str().map(decoded).as_deref()) {
            e.size = m["size"].as_u64();
            e.password.clone_from(pass);
            e.subdir = crate::crawl::sanitize_subdir(&format!(
                "{title}/{}",
                decoded(folder).trim_matches('/')
            ));
        }
    }
    Ok(())
}
pub(super) fn tail(w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let root = "https://api.spaces.hightail.com/api/v1";
    let now = chrono::Utc::now().timestamp_millis();
    let session = data(&get(
        w,
        &format!("{root}/auth/sessionInfo?cacheBuster={now}"),
    )?)?;
    w.seed_domain(
        "spaces.hightail.com",
        "sessionId",
        field(&session["sessionId"])?,
    );
    let space = if out.source.path().starts_with("/download/") {
        let v = data(&get(
            w,
            &format!("{root}/link/{}", STANDARD.encode(out.source.path())),
        )?)?;
        id(&v["spaceUrl"])?
    } else {
        out.last().to_owned()
    };
    let info = data(&get(w, &format!("{root}/spaces/url/{space}?status=SEND"))?)?;
    if info["errorMessage"].as_str().is_some_and(|s| !s.is_empty()) {
        return Err(Error::NotFound);
    }
    let long = id(&info["id"])?;
    let v = data(&get(
        w,
        &format!("{root}/files/{long}?cacheBuster={now}&depth=1&limit=10000&offset=0&sort=custom"),
    )?)?;
    out.title(v["name"].as_str());
    for f in rows(&v["children"]) {
        if out.full() {
            break;
        }
        let file = id(&f["fileId"])?;
        let url = if f["isDirectory"] == true {
            format!(
                "https://de.hightail.com/sharedFolder?phi_action=app/orchestrateSharedFolder&id={space}&folderid={file}"
            )
        } else {
            format!(
                "https://download.spaces.hightail.com/api/v1/download/{long}/{file}/{}",
                id(&f["versionId"])?
            )
        };
        if let Some(e) = out.add(&url, f["name"].as_str()) {
            e.size = f["size"].as_u64();
        }
    }
    Ok(())
}
pub(super) fn gopro(w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    if out.source.path().starts_with("/media-library/") {
        return Err(Error::AccountRequired);
    }
    let s = get(w, out.source.as_str())?;
    let v = data(
        s.split_once("window.__reflectData=")
            .ok_or(Error::Protocol)?
            .1,
    )?;
    let selected = out
        .source
        .path()
        .split('/')
        .nth(3)
        .filter(|s| !s.is_empty());
    let title = field(&v["collection"]["title"])?;
    out.title(Some(&format!("GoPro Collection {title}")));
    for m in rows(&v["collectionMedia"]) {
        if out.full() {
            break;
        }
        let key = id(&m["id"])?;
        if selected.is_some_and(|s| s != key) {
            continue;
        }
        let root = format!("https://gopro.com/downloadfree/{key}");
        let count = m["item_count"].as_u64().unwrap_or(1);
        match m["type"].as_str() {
            Some("Burst" | "TimeLapse") => burst(w, out, &key, &root, count)?,
            Some("Photo") if count > 1 => return Err(Error::Protocol),
            _ if count > 1 => {
                for part in 1..=count {
                    if out.full() {
                        break;
                    }
                    out.add(
                        &format!("{root}/source/part_{part}"),
                        m["filename"].as_str(),
                    );
                }
            }
            _ => {
                if let Some(e) = out.add(&format!("{root}/source"), m["filename"].as_str()) {
                    e.size = m["file_size"].as_u64();
                }
            }
        }
    }
    if out.items.is_empty() {
        return Err(Error::NotFound);
    }
    Ok(())
}
pub(super) fn released(w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let root = "https://www.girlsreleased.com/api/0.3";
    let path = out.source.as_str();
    if let Some(key) = first(rx!(r"[/#]set/(\d+)"), path) {
        let v = data(&get(w, &format!("{root}/set/{key}"))?)?;
        let set = &v["set"];
        let extra = set[1]
            .as_str()
            .map_or_else(String::new, |s| format!(" - {s}"));
        out.title(Some(&format!(
            "{} - {} - Set {key}{extra}",
            field(&set[3])?,
            field(&set[5][0][1])?
        )));
        for img in rows(&set[4]) {
            if out.full() {
                break;
            }
            if let Some(u) = parse_http_url(field(&img[3])?, Some(&parse(root)?))
                && site_host(&u) != Some("girlsreleased.com")
            {
                out.add(u.as_str(), img[5].as_str());
            }
        }
        return Ok(());
    }
    let Some(site) = first(rx!(r"[/#]site/([\w.-]+)"), path) else {
        return directories(w, out);
    };
    let model = first(rx!(r"[/#]model/(\d+)"), path);
    let suffix = model.map_or_else(
        || "sort/date".to_owned(),
        |m| format!("model/{m}/sort/date{m}"),
    );
    let v = data(&get(w, &format!("{root}/sets/site/{site}/{suffix}"))?)?;
    for set in rows(&v["sets"]) {
        if out.full() {
            break;
        }
        out.add(
            &format!("https://girlsreleased.com/set/{}", id(&set[0])?),
            None,
        );
        if model.is_none()
            && let Some(raw) = set[2].as_str().filter(|s| !s.is_empty())
            && let Some(e) = out.add(raw, None)
        {
            e.package = safe_component(&format!("{site} - filehoster links"));
        }
    }
    if out.items.is_empty() {
        return Err(Error::NotFound);
    }
    Ok(())
}
fn directories(w: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let models = out.source.as_str().contains("models/");
    let body = if models {
        json!({"tasks":["getmodels"],"models":{"page":0,"count":999_999_999,"site":null,"sort":null,"search":null}})
    } else if out.source.as_str().contains("sites/") {
        json!({"tasks":["getsites"],"sites":{"page":0,"count":999_999_999,"model":0,"modelname":null,"search":null,"modelid":null}})
    } else {
        return Err(Error::Unsupported);
    };
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    let s = request(
        w,
        "https://girlsreleased.com/",
        Method::Post(body.to_string()),
        &headers,
    )?;
    for c in rx!(r#"\[(\d+),"([^",\]]+)""#).captures_iter(&s) {
        if out.full() {
            break;
        }
        let path = if models {
            format!("model/{}/{}", &c[1], &c[2])
        } else {
            format!("set/{}", &c[2])
        };
        out.add(&format!("https://girlsreleased.com/#{path}"), None);
    }
    Ok(())
}

fn burst(w: &mut Web<'_>, out: &mut List<'_>, key: &str, root: &str, count: u64) -> Result<()> {
    let v = data(&get(
        w,
        &format!("https://api.gopro.com/media/{key}/download"),
    )?)?;
    let embedded = &v["_embedded"];
    let mut seen = std::collections::HashSet::new();
    for f in rows(&embedded["sidecar_files"]).chain(rows(&embedded["files"])) {
        if out.full() {
            break;
        }
        if f["label"] == "raw_photo" || f["url"].as_str().is_some_and(|u| !seen.insert(u)) {
            continue;
        }
        let label = if f["label"].as_str().is_none_or(str::is_empty) {
            let width = count.to_string().len();
            format!(
                "{:0width$}",
                f["item_number"].as_u64().ok_or(Error::Protocol)?
            )
        } else {
            id(&f["label"])?
        };
        out.add(&format!("{root}/{label}"), f["filename"].as_str());
    }
    Ok(())
}
