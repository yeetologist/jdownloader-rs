use jd_form::{
    chain::Chain,
    forward,
    headers::Headers,
    inherit,
    jar::Jar,
    redirect::Method,
    response,
    responseheaders::ResponseHeaders,
    setcookie::{self, Cookie},
};
use url::Url;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Pairs = Vec<(String, String)>;
type Snapshot = (String, String, Pairs, Option<String>);
type Step = (String, Pairs, bool, Snapshot);

fn headers(pairs: Pairs) -> Headers {
    let mut headers = Headers::default();
    for (name, value) in pairs {
        headers.put(&name, &value);
    }
    headers
}

fn outgoing(cookies: &[Cookie], url: &Url) -> Result<Option<String>> {
    let host = url.host_str().ok_or("missing host")?;
    let pairs: Vec<_> = cookies
        .iter()
        .filter(|c| c.matches(host, url.path(), url.scheme() == "https"))
        .map(|c| format!("{}={}", c.key, c.value.as_deref().unwrap_or_default()))
        .collect();
    Ok((!pairs.is_empty()).then(|| pairs.join("; ")))
}

fn update(jar: &mut Jar, source: &Url, fields: &ResponseHeaders) -> Result<Vec<Cookie>> {
    let host = source.host_str().ok_or("missing host")?;
    let https = source.scheme() == "https";
    let mut java = jar.cookies().to_vec();
    let mut protected = None;
    for header in fields.all("Set-Cookie") {
        let Some(cookie) = setcookie::parse(host, source.path(), https, header) else {
            continue;
        };
        let previous = java.iter_mut().find(|c| c.key == cookie.key);
        jar.add(cookie.clone());
        if let Some(old) = previous {
            assert_eq!(old.domain, cookie.domain);
            assert_eq!(old.path, cookie.path);
            assert_eq!(old.host_only, cookie.host_only);
            if old.secure && !cookie.secure {
                assert!(https);
                assert!(jar.cookies().contains(old));
                assert!(!jar.cookies().contains(&cookie));
                protected = Some(cookie.clone());
            } else {
                assert!(jar.cookies().contains(&cookie));
            }
            *old = cookie;
        } else {
            java.push(cookie);
            assert_eq!(jar.cookies(), java);
        }
    }
    let mut snapshot = jar.cookies().to_vec();
    if let Some(replacement) = protected {
        let slot = snapshot
            .iter_mut()
            .find(|c| c.key == replacement.key)
            .ok_or("missing protected cookie")?;
        *slot = replacement;
    }
    assert_eq!(snapshot, java);
    Ok(snapshot)
}

fn check(line: &str) -> Result<()> {
    let (verb, start, initial, steps): (String, String, Pairs, [Step; 2]) =
        serde_json::from_str(line)?;
    let method = match verb.as_str() {
        "GET" => Method::Get,
        "HEAD" => Method::Head,
        "POST" => Method::Post,
        _ => return Err("unknown method".into()),
    };
    let mut chain = Chain::new(method, &start)?;
    let mut request = headers(initial);
    let mut jar = Jar::default();
    for (message, overrides, dominant, expected) in steps {
        let source = Url::parse(chain.url())?;
        let old = chain.method();
        let response = response::parse(message.as_bytes())?;
        let fields = ResponseHeaders::parse(&response.header_block);
        let cookies = update(&mut jar, &source, &fields)?;
        let location = fields.get("Location").ok_or("missing location")?;
        let (method, url) = chain
            .follow(response.status, location)?
            .ok_or("no redirect")?;
        let target = Url::parse(&url)?;
        request = forward::headers(&source, &target, &request, old, method)
            .map_err(|e| format!("{e:?}"))?;
        inherit::merge(&mut request, Some(&headers(overrides)), dominant);
        let pairs = request
            .iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        let name = match method {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Head => "HEAD",
        };
        let actual = (name.to_owned(), url, pairs, outgoing(&cookies, &target)?);
        assert_eq!(actual, expected, "{line}");
    }
    Ok(())
}

#[test]
fn replay_java_browser_flows() -> Result<()> {
    let fixed = include_str!("../../../fixtures/browserflow.jsonl");
    assert_eq!(fixed.lines().count(), 18);
    let fresh = std::env::var_os("JD_BROWSERFLOW_CASES")
        .map(std::fs::read_to_string)
        .transpose()?;
    if let Some(rows) = &fresh {
        assert_eq!(rows.lines().count(), 256);
    }
    for line in fixed
        .lines()
        .chain(fresh.as_deref().unwrap_or_default().lines())
    {
        check(line)?;
    }
    Ok(())
}
