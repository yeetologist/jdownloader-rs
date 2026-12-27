use super::{
    Entry, Error, HashSet, Page, Payload, Result, STANDARD, State, Url, containers, decode,
    extract_plaintext_urls, first, is_container, join, param, parse_http_url, rx, size,
};
use base64::Engine as _;
use scraper::{ElementRef, Html, Selector};

pub(super) fn check(site: &str, url: &Url, status: u16, body: &str) -> Result<()> {
    match status {
        422 if site == "safelinking.net" => return Ok(()),
        401 => return Err(Error::AccountRequired),
        404 if site == "protect-mylinks.com"
            && url.path() == "/f"
            && body.contains("window.location") => {}
        404 | 410 => return Err(Error::NotFound),
        403 if site == "link.tl" => return Err(Error::NotFound),
        500 if site == "uploadmagnet.com" => return Err(Error::NotFound),
        _ => {}
    }
    if rx!(concat!(
        r#"^Page not found\s*$|>(?:File )?Not Found</|>404 ERROR<|"#,
        r#"This link does not exist|alert alert-danger text-center|"#,
        r#"Dieser Ordner enthält keine Mirror|deactivated all hosts|alle Hoster .*"#,
        r#"? deaktiviert|404 Page/File not found"#
    ))
    .is_match(body)
        || matches!(url.path(), "/404.html" | "/404")
        || (site == "lnk.snahp.eu" && rx!(r#"class=["']error["']"#).is_match(body))
    {
        return Err(Error::NotFound);
    }
    if rx!(concat!(
        r#"g-recaptcha|h-captcha|cf-turnstile|cutcaptcha|/captcha/|circle\.php|"#,
        r#"captcha-verify|ajax-fc-container|security prompt|security check|"#,
        r#"Sicherheitsüberprüfung|Captcha-Klick war falsch|display_go_form|inapp_go_form|"#,
        r#"name\s*=\s*["']?(?:cc_x|security_code|captcha_code|captcha|cap_token)\b|"#,
        r#"solvemedia\.com|/simplecaptcha/|/basiccaptcha/|QapTcha"#
    ))
    .is_match(body)
    {
        return Err(Error::CaptchaRequired);
    }
    if url.path().starts_with("/login") {
        return Err(Error::AccountRequired);
    }
    if status == 403 {
        return Err(Error::Restricted);
    }
    if status >= 400 && status != 404 {
        return Err(Error::Protocol);
    }
    Ok(())
}

fn selector(raw: &str) -> Result<Selector> {
    Selector::parse(raw).map_err(|_| Error::Protocol)
}
fn form_data(state: &State<'_>, url: &Url, form: ElementRef<'_>) -> Result<Option<String>> {
    let mut data = url::form_urlencoded::Serializer::new(String::new());
    let mut submit = matches!(state.site, "keeplinks.org" | "kprotector.com")
        && form
            .text()
            .any(|t| t.trim().eq_ignore_ascii_case("Click To Proceed"));
    for input in form.select(&selector("input[name]:not([disabled])")?) {
        let name = input.attr("name").ok_or(Error::Protocol)?;
        let value = input.attr("value").map_or("", |v| v);
        let password = match state.site {
            "filecrypt.cc" => matches!(name, "password" | "pssw" | "password__"),
            "lnk.snahp.eu" => name == "Pass1",
            "linkhub.icu" => name == "pass",
            "linkguard.org" | "locknex.com" | "keeplinks.org" | "kprotector.com" => {
                matches!(name, "password" | "link-password")
            }
            _ => false,
        };
        if password {
            submit = true;
            data.append_pair(name, state.password(url)?);
        } else {
            if state.site == "protect-mylinks.com" && name == "_token" {
                submit = true;
                data.append_pair("Submit", "");
            }
            if state.site == "uploadmagnet.com" && value == "Download" {
                submit = true;
            }
            data.append_pair(name, value);
        }
    }
    Ok(submit.then(|| data.finish()))
}

pub(super) fn unlock(state: &mut State<'_>, page: Page) -> Result<Option<Page>> {
    let forms = selector("form")?;
    let doc = Html::parse_document(&page.body);
    for form in doc.select(&forms) {
        let Some(data) = form_data(state, &page.url, form)? else {
            continue;
        };
        let action = form
            .attr("action")
            .filter(|s| !s.is_empty())
            .map_or_else(|| Ok(page.url.clone()), |s| join(&page.url, s))?;
        if action.origin() != page.url.origin() {
            return Err(Error::Restricted);
        }
        let next = state.fetch(action, Some(page.url), Some(Payload::Form(data)))?;
        if let Some(p) = &next
            && rx!(concat!(
                r#"Passwort ist falsch|Password required|Passwort erforderlich|name\s*=\s*"#,
                r#"["']?(?:password__|password|pssw|pass1|pass|link-password)\b"#
            ))
            .is_match(&p.body)
        {
            return Err(Error::PasswordRequired);
        }
        state.unlocked = true;
        return Ok(next);
    }
    if rx!(r#">\s*(?:Passwort erforderlich|Password required|Passwort ist falsch)\s*<"#)
        .is_match(&page.body)
    {
        return Err(Error::PasswordRequired);
    }
    Ok(Some(page))
}

fn next_page(state: &State<'_>, page: &Page) -> Option<String> {
    let b = &page.body;
    match state.site {
        "hubcloud.foo" => first(rx!(r#"var\s+url\s*=\s*['"]([^'"]+)"#), b).map(str::to_owned),
        "linkhub.icu" if page.url.path().starts_with("/get/") => {
            first(rx!(r"(/view/[a-z0-9]+)"), b).map(str::to_owned)
        }
        "link.tl" if !rx!(r"top\.location|goToUrl|get_link_btn|redirectPage").is_match(b) => {
            Some(format!("/d{}", page.url.path()))
        }
        _ => None,
    }
}

pub(super) fn visit(state: &mut State<'_>, url: Url) -> Result<()> {
    if state.site == "safelinkconverter.com" && converter(state, &url)? {
        return Ok(());
    }
    if state.site == "protect-mylinks.com"
        && let (Some(id), Some(auth)) = (param(&url, "i"), param(&url, "auth"))
    {
        state.cookies.set_domain(state.site, &id, &auth);
    }
    if state.site == "filecrypt.cc" {
        state.cookies.set_domain(
            url.host_str().ok_or(Error::InvalidUrl)?,
            "BetterJsPopCount",
            "1",
        );
        state
            .cookies
            .set_domain(url.host_str().ok_or(Error::InvalidUrl)?, "lang_v2", "en_US");
    }
    let Some(mut page) = state.fetch(url, None, None)? else {
        return Ok(());
    };
    if state.site == "hubcloud.foo" && next_page(state, &page).is_none() {
        return Err(Error::NotFound);
    }
    if let Some(raw) = next_page(state, &page) {
        let target = join(&page.url, &raw)?;
        if !state.internal(&target) {
            return Err(Error::Unsupported);
        }
        let Some(next) = state.fetch(target, Some(page.url), None)? else {
            return Ok(());
        };
        page = next;
    }
    if state.site == "safelinking.net" && !page.url.path().starts_with("/d/") {
        return containers::safe(state, &page);
    }
    let Some(page) = unlock(state, page)? else {
        return Ok(());
    };
    state.title = title(state.site, &page);
    match state.site {
        "filecrypt.cc" => containers::filecrypt(state, &page),
        "uploadmagnet.com" => mirrors(state, &page),
        "downl.ink" => downlink(state, &page.body),
        "locknex.com" => {
            let raw = first(rx!(r"window\.CNL_LINKS\s*=\s*(\[[^\]]*\])"), &page.body)
                .ok_or(Error::Unsupported)?;
            for link in serde_json::from_str::<Vec<String>>(raw).map_err(|_| Error::Protocol)? {
                if let Some(u) = parse_http_url(&link, None) {
                    state.add(u);
                }
            }
            Ok(())
        }
        _ => extract(state, &page),
    }
}

fn title(site: &str, page: &Page) -> Option<String> {
    let b = &page.body;
    let name = match site {
        "filecrypt.cc" | "linkcrypter.xyz" => first(rx!(r"<h2[^>]*>([^<]+)"), b),
        "linkguard.org" => first(rx!(r"Folder name</h2>\s*<h3>([^<]+)"), b),
        "locknex.com" => first(rx!(r"fa-folder-open[^>]*>\s*</i>([^<]+)"), b),
        "lnk.snahp.eu" => page.url.path().strip_prefix('/'),
        "protect-mylinks.com" => first(rx!(r#"value=["']Title\s*:\s*([^"']+)"#), b),
        "uploadmagnet.com" => first(rx!(r"File:</b>\s*([^<(]+)"), b),
        "get-to.link" => first(rx!(r"entry-title[^>]*>\s*<strong>([^<]+)"), b),
        "linkhub.icu" => first(rx!(r"<title>([^<]+?) - LinkHub"), b),
        "hubcloud.foo" => first(rx!(r"<title>([^<]+)"), b),
        _ => None,
    }?;
    Some(decode(name.trim()))
}

fn extract(state: &mut State<'_>, page: &Page) -> Result<()> {
    let b = &page.body;
    let doc = Html::parse_document(b);
    let mut links = Vec::new();
    let css = match state.site {
        "lnk.snahp.eu" => "p > a[href]",
        "linkcrypter.xyz" | "linkhub.icu" => "a[target='_blank'][href]",
        "rapidcrypt.net" => ".push_button.blue[href]",
        "link.tl" => "a[id^='get_link_btn'][href]",
        "hubcloud.foo" => {
            "a#fsl[href],a[href^='https://gpdl.hubcdn.fans/'],a[href^='http://gpdl.hubcdn.fans/']"
        }
        "safelinkconverter.com" => ".redirect_url a[href]",
        "protect-mylinks.com" => "a[href]",
        _ => "",
    };
    if !css.is_empty() {
        for el in doc.select(&selector(css)?) {
            if let Some(target) = el
                .attr("href")
                .and_then(|s| parse_http_url(s, Some(&page.url)))
            {
                if state.site == "protect-mylinks.com"
                    && !(state.internal(&target)
                        && is_container(&target)
                        && target.path().starts_with("/v"))
                {
                    continue;
                }
                links.push(target);
            }
        }
    }
    let script = match state.site {
        "link.tl" => first(
            rx!(r#"(?:top\.location\.href\s*=|goToUrl\s*\(|redirectPage\s*=)\s*['"]([^'"]+)"#),
            b,
        ),
        "hubcloud.foo" => first(rx!(r#"var\s+pxl\s*=\s*['"]([^'"]+)"#), b),
        "safelinkconverter.com" => first(rx!(r#"window\.open\(\s*['"]([^'"]+)"#), b),
        "protect-mylinks.com" | "keeplinks.org" | "kprotector.com" | "safelinking.net" => {
            first(rx!(r#"location\s*=\s*['"]([^'"]+)"#), b)
        }
        _ => None,
    };
    if let Some(raw) = script {
        links.push(join(&page.url, raw)?);
    }
    match state.site {
        "keeplinks.org" | "kprotector.com" | "linkguard.org" => {
            let areas = selector("textarea")?;
            let mut text = doc.select(&areas).peekable();
            if text.peek().is_none() && state.site != "linkguard.org" {
                links.extend(extract_plaintext_urls(b, None));
            }
            for area in text {
                links.extend(extract_plaintext_urls(&area.inner_html(), None));
            }
            links.retain(|u| !state.internal(u));
        }
        "get-to.link" if b.contains("404 - This link is expired") => {
            if param(&page.url, "id").is_some() {
                return Err(Error::NotFound);
            }
            let raw = first(rx!(r#"URL=(https?://ouo\.io/[^"']+)"#), b).ok_or(Error::NotFound)?;
            links.push(join(&page.url, raw)?);
        }
        "get-to.link" => {
            let block = first(rx!(r"<div> </p>(.*?)</div>\s+</div>"), b).map_or(b.as_str(), |v| v);
            links.extend(extract_plaintext_urls(block, None));
        }
        "protect-mylinks.com" if links.is_empty() && page.url.path().starts_with("/decrypt") => {
            return Err(Error::CaptchaRequired);
        }
        "protect-mylinks.com" if links.is_empty() && page.url.path().starts_with("/v") => {
            return Err(Error::NotFound);
        }
        "rapidcrypt.net" if links.is_empty() && b.contains("Click To Continue") => {
            return Err(Error::NotFound);
        }
        _ => {}
    }
    for target in links {
        if target == page.url {
            continue;
        }
        let mut entry = Entry::new(target);
        if state.site == "hubcloud.foo" {
            entry = entry.with_name(state.title.clone()).with_size(
                first(rx!(r"File Size\s*<i[^>]*>([^<]+)"), b).and_then(|s| size(s, None)),
            );
        }
        state.push(entry);
    }
    Ok(())
}

fn mirrors(state: &mut State<'_>, page: &Page) -> Result<()> {
    let doc = Html::parse_document(&page.body);
    let links = selector("a[href]")?;
    let mut seen = HashSet::new();
    mirror_target(state, page)?;
    for el in doc.select(&links) {
        let Some(u) = el
            .attr("href")
            .and_then(|h| parse_http_url(h, Some(&page.url)))
        else {
            continue;
        };
        if !state.internal(&u) && el.value().classes().any(|c| c == "btn-large") {
            state.add(u);
            continue;
        }
        if !state.internal(&u)
            || !rx!(r"^/(?:en/)?[a-z0-9]{1,2}_(?:[a-z0-9]{12}|[a-z0-9]{16})$").is_match(u.path())
            || !seen.insert(u.clone())
        {
            continue;
        }
        if state.full() {
            break;
        }
        if let Some(next) = state.fetch(
            u,
            Some(page.url.join("/r_counter").map_err(|_| Error::Protocol)?),
            None,
        )? && let Some(open) = unlock(state, next)?
        {
            mirror_target(state, &open)?;
        }
    }
    Ok(())
}

fn mirror_target(state: &mut State<'_>, page: &Page) -> Result<()> {
    let doc = Html::parse_document(&page.body);
    let before = state.items.len();
    for el in doc.select(&selector("input[name=shturl][value]")?) {
        if let Some(url) = el.attr("value").and_then(|v| parse_http_url(v, None)) {
            state.add(url);
        }
    }
    if before == state.items.len() && page.url.path().contains('_') {
        for url in extract_plaintext_urls(&page.body, None) {
            if !state.internal(&url) {
                state.add(url);
            }
        }
    }
    Ok(())
}

fn decode64(raw: &str) -> Option<String> {
    let mut encoded = raw.replace([' ', '-'], "+").replace('_', "/");
    while !encoded.len().is_multiple_of(4) {
        encoded.push('=');
    }
    String::from_utf8(STANDARD.decode(encoded).ok()?).ok()
}
fn converter(state: &mut State<'_>, url: &Url) -> Result<bool> {
    let mut id = param(url, "id").ok_or(Error::InvalidUrl)?;
    for _ in 0..4 {
        let Some(decoded) = decode64(&id) else { break };
        for target in extract_plaintext_urls(&decoded, None) {
            state.add(target);
        }
        if !state.items.is_empty() {
            return Ok(true);
        }
        id = decoded;
    }
    if param(url, "user").is_none() {
        return Err(Error::Unsupported);
    }
    Ok(false)
}

fn downlink(state: &mut State<'_>, html: &str) -> Result<()> {
    let mut script = html.to_owned();
    for _ in 0..3 {
        if let Some(raw) = first(
            rx!(r#"window\.location\.replace\(\s*["'](https?://[^"']+)["']\s*\)"#),
            &script,
        ) {
            state.add(parse_http_url(raw, None).ok_or(Error::Protocol)?);
            return Ok(());
        }
        script = first(rx!(r#"atob\(\s*['"]([^'"]+)['"]"#), &script)
            .and_then(decode64)
            .ok_or(Error::Unsupported)?;
    }
    Err(Error::Unsupported)
}
