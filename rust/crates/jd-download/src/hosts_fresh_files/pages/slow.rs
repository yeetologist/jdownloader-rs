use super::{
    Error, HeaderValue, Link, Method, Page, Web, decode, errors, first, form, rest, rx, wait,
};

pub(super) fn resolve(
    link: &Link,
    web: &mut Web<'_>,
    mut page: Page,
    token: Option<&str>,
) -> Result<String, Error> {
    if link.host == "mountfile.net" {
        page = web.page(
            Method::Post(format!("free=Slow+download&hash={}", link.fid)),
            &page.url,
        )?;
        errors(&page)?;
        let hcaptcha = rx!("h-captcha|hcaptcha.com").is_match(&page.body);
        if hcaptcha || rx!("grecaptcha.render|g-recaptcha").is_match(&page.body) {
            let token = token.ok_or(Error::Captcha)?;
            countdown(web, &page, 60)?;
            let mut body = url::form_urlencoded::Serializer::new(format!(
                "free=Get+download+link&hash={}",
                link.fid
            ));
            body.append_pair("g-recaptcha-response", token);
            if hcaptcha {
                body.append_pair("h-captcha-response", token);
            }
            page = web.page(Method::Post(body.finish()), &page.url)?;
            errors(&page)?;
        }
    } else {
        page = upstore(web, page, token)?;
    }
    first(
        rx!(r#"class=["']center["']>\s*<a href=["'](https://[^"']+)"#),
        &page.body,
    )
    .or_else(|| first(rx!(r#"["'](https://d\d+\.[^/"']+/[^"']+)"#), &page.body))
    .map(decode)
    .ok_or(Error::Invalid)
}

fn countdown(web: &Web<'_>, page: &Page, default: u64) -> Result<(), Error> {
    let seconds = first(rx!(r"var sec\s*=\s*(\d+)"), &page.body)
        .map_or(Ok(default), |v| v.parse().map_err(|_| Error::Invalid))?;
    wait(web, seconds.saturating_mul(1000))
}

fn upstore(web: &mut Web<'_>, mut page: Page, token: Option<&str>) -> Result<Page, Error> {
    if let Some(mut slow) = form(
        &page,
        r#"form:has(input[value="Slow download"]),form:has(input[value="Slow+download"])"#,
    )? {
        let mut url = page
            .url
            .join("/main/acceptterms/")
            .map_err(|_| Error::Invalid)?;
        url.query_pairs_mut()
            .append_pair("s", slow.field("s").ok_or(Error::Invalid)?)
            .append_pair("ajax", "1");
        wait(web, 6000)?;
        let terms = web.page(Method::Get, &url)?;
        errors(&terms)?;
        let t = first(rx!(r"name=t\]'\)\.val\('(\d+)"), &terms.body).ok_or(Error::Invalid)?;
        let suffix = first(rx!(r"\+'([^']*)'"), &terms.body).ok_or(Error::Invalid)?;
        let mut h: String = slow
            .field("h")
            .ok_or(Error::Invalid)?
            .chars()
            .take(10)
            .collect();
        h.push_str(suffix);
        slow.put("h", &h);
        slow.put("t", t);
        wait(web, 6000)?;
        web.set_last_url(Some(page.url));
        page = slow.submit(web, false)?;
    }
    if let Some(mut get) = form(
        &page,
        r#"form:has(input[value="Get download link"]),form:has(input[value="Get+download+link"])"#,
    )? {
        if rx!("h-captcha|hcaptcha.com").is_match(&page.body) {
            let token = token.ok_or(Error::Captcha)?;
            for (k, v) in [
                ("kpw", "spam"),
                ("antispam", "spam"),
                ("g-recaptcha-response", token),
                ("h-captcha-response", token),
            ] {
                get.put(k, v);
            }
        }
        countdown(web, &page, 0)?;
        page = get.submit(web, false)?;
    }
    Ok(page)
}

pub(super) fn gig(
    link: &Link,
    web: &mut Web<'_>,
    page: &Page,
    token: Option<&str>,
) -> Result<String, Error> {
    let token = token.ok_or(Error::Captcha)?;
    let cookies = web.cookies().header_for(&page.url);
    let csrf = cookies
        .as_ref()
        .and_then(|v| first(rx!("(?:^|; )firewall=([^;]+)"), v.to_str().ok()?))
        .or_else(|| {
            first(
                rx!(r#"name=["']csrf_tester["']\s+value=["']([^"']+)"#),
                &page.body,
            )
        });
    let mut body = url::form_urlencoded::Serializer::new(String::new());
    body.append_pair("file_id", &link.fid)
        .append_pair("g-recaptcha-response", token);
    if let Some(value) = csrf {
        web.seed_domain(link.host, "firewall", value);
        body.append_pair("csrf_tester", value);
    }
    web.seed_domain(link.host, "last_file_code", &link.fid);
    let mut headers = rest::xhr();
    headers.insert("direct", HeaderValue::from_static("1"));
    let url = page.url.join("/file/free_dl").map_err(|_| Error::Invalid)?;
    let response = web.page_with_headers(Method::Post(body.finish()), &url, &headers)?;
    match response.body.trim() {
        "b" => return Err(Error::Unavailable(3600)),
        "m" => return Err(Error::RateLimited(3600)),
        "0" => return Err(Error::Unavailable(300)),
        "fl" | "rfd" => return Err(Error::Account),
        _ => {}
    }
    let result = rest::json_body(&response)?;
    let calc = first(
        rx!(r"<script>\s*window\[[^<>]*\]\s*=\s*([^;]+);\s*</script>"),
        &page.body,
    )
    .ok_or(Error::Invalid)?;
    let mut input = calc.as_bytes();
    let offset = expression(&mut input, 0, 0).ok_or(Error::Invalid)?;
    if !input.is_empty() {
        return Err(Error::Invalid);
    }
    let id = rest::number(&result["id"])
        .and_then(|v| v.checked_sub(offset))
        .ok_or(Error::Invalid)?;
    let raw = format!(
        "{}id={id}&{}",
        rest::string(&result["sp"])?,
        rest::string(&result["q"])?
    );
    wait(
        web,
        rest::number(&result["cd"])
            .ok_or(Error::Invalid)?
            .saturating_mul(1001),
    )?;
    Ok(raw)
}

fn expression(input: &mut &[u8], min: u8, depth: u8) -> Option<u64> {
    if depth > 32 {
        return None;
    }
    *input = input.trim_ascii_start();
    let mut value = if let Some(rest) = input.strip_prefix(b"(") {
        *input = rest;
        let value = expression(input, 0, depth + 1)?;
        *input = input.strip_prefix(b")")?;
        value
    } else {
        let digits = input.iter().take_while(|c| c.is_ascii_digit()).count();
        let value = std::str::from_utf8(&input[..digits])
            .ok()?
            .parse::<u64>()
            .ok()?;
        *input = &input[digits..];
        value
    };
    loop {
        *input = input.trim_ascii_start();
        let Some(&op) = input.first() else { break };
        let precedence = match op {
            b'+' | b'-' => 1,
            b'*' | b'/' => 2,
            _ => break,
        };
        if precedence < min {
            break;
        }
        *input = &input[1..];
        let right = expression(input, precedence + 1, depth + 1)?;
        value = match op {
            b'+' => value.checked_add(right)?,
            b'-' => value.checked_sub(right)?,
            b'*' => value.checked_mul(right)?,
            _ if value.checked_rem(right)? == 0 => value.checked_div(right)?,
            _ => return None,
        };
    }
    Some(value)
}
