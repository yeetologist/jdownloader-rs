use std::time::UNIX_EPOCH;

fn trim(text: &str) -> &str {
    text.trim_matches(|c| c <= ' ')
}

fn absolute(value: Option<&str>) -> Option<i64> {
    let text = trim(value?);
    if !text.contains(',') {
        return None;
    }
    let time = httpdate::parse_http_date(text).ok()?;
    let millis = time.duration_since(UNIX_EPOCH).ok()?.as_millis();
    i64::try_from(millis).ok()
}

fn relative(value: Option<&str>, now_ms: i64) -> Option<i64> {
    let age = value?.parse::<i64>().ok()?.max(0);
    let now = i128::from(now_ms);
    let cap = (i128::from(i64::MAX) - now) / 1000;
    Some(i64::try_from(now + i128::from(age).min(cap) * 1000 - 1).unwrap_or(i64::MIN))
}

#[must_use]
pub fn cookie_expiry(header: &str, now_ms: i64) -> Option<Option<i64>> {
    let mut tokens = header
        .split(';')
        .map(trim)
        .filter(|token| !token.is_empty())
        .map(|token| match token.split_once('=') {
            Some((key, value)) => (trim(key), Some(trim(value))),
            None => (token, None),
        });
    let (name, _) = tokens.next()?;
    if name.is_empty() {
        return None;
    }
    let mut expiry = None;
    let mut max_age = false;
    for (key, value) in tokens {
        if key.eq_ignore_ascii_case("expires") {
            if !max_age {
                expiry = absolute(value);
            }
        } else if key.eq_ignore_ascii_case("max-age")
            && let Some(at) = relative(value, now_ms)
        {
            expiry = Some(at);
            max_age = true;
        }
    }
    Some(expiry)
}

#[must_use]
pub fn expires(header: &str, now_ms: i64) -> Option<i64> {
    cookie_expiry(header, now_ms).flatten()
}
