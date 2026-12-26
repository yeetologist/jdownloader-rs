use super::{Api, fixture::media_bytes};
use crate::probe::Response;
use base64::Engine as _;
use http::{HeaderMap, HeaderName, HeaderValue, header};
use reqwest::Url;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

const JD_DEFAULT_ACCEPTS: [&str; 2] = [
    "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
    "video/*;q=0.9,*/*;q=0.5",
];

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct TapeFile {
    pub(crate) version: u32,
    pub(crate) operation: String,
    pub(crate) environment: String,
    pub(crate) input: String,
    pub(crate) steps: Vec<TapeStep>,
    pub(crate) waits_ms: Vec<TapeWait>,
    pub(crate) outcome: serde_json::Value,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct TapeStep {
    pub(crate) request: TapeRequest,
    pub(crate) response: TapeResponse,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct TapeRequest {
    pub(crate) method: String,
    pub(crate) url: String,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct TapeResponse {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body_file: Option<String>,
    pub(crate) body_media_len: Option<usize>,
    pub(crate) body_base64: Option<String>,
    pub(crate) body_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct TapeWait {
    pub(crate) after_step: usize,
    pub(crate) ms: u64,
}

#[derive(Default)]
struct State {
    cursor: usize,
    first_error: Option<String>,
    waits: Vec<TapeWait>,
    dynamic_uuids: HashMap<String, String>,
}

pub(crate) struct Tape {
    fixture_dir: PathBuf,
    case_name: String,
    pub(crate) file: TapeFile,
    steps: Vec<TapeStep>,
    expected_waits: Vec<TapeWait>,
    state: Mutex<State>,
}

impl Tape {
    pub(crate) fn load(fixture_dir: PathBuf, case_name: &str) -> Result<Self, String> {
        let path = fixture_dir.join("cases").join(format!("{case_name}.json"));
        let raw =
            std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        let file: TapeFile =
            serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", path.display()))?;
        if file.version != 1 {
            return Err(format!(
                "{case_name}: unsupported tape version {}",
                file.version
            ));
        }
        Ok(Self::from_file(fixture_dir, case_name.to_owned(), file))
    }

    pub(crate) fn from_file(fixture_dir: PathBuf, case_name: String, file: TapeFile) -> Self {
        let steps = file.steps.clone();
        let expected_waits = file.waits_ms.clone();
        Self {
            fixture_dir,
            case_name,
            file,
            steps,
            expected_waits,
            state: Mutex::new(State::default()),
        }
    }

    pub(crate) fn skip_identical_duplicate_get(
        mut self,
        index: usize,
        url: &str,
    ) -> Result<Self, String> {
        if index == 0 || index >= self.steps.len() {
            return Err(format!("{}: invalid skip index {index}", self.case_name));
        }
        let prev = &self.steps[index - 1];
        let curr = &self.steps[index];
        if prev.request.method != "GET"
            || prev.request.url != url
            || curr.request != prev.request
            || curr.response != prev.response
        {
            return Err(format!(
                "{}: step {index} is not an identical adjacent duplicate GET {url}",
                self.case_name
            ));
        }
        if self.expected_waits.iter().any(|w| w.after_step == index) {
            return Err(format!(
                "{}: cannot skip step {index} because a wait separates the duplicate GET",
                self.case_name
            ));
        }
        let _ = build_response(&self.fixture_dir, &self.case_name, index, &curr.response)?;
        self.steps.remove(index);
        for wait in &mut self.expected_waits {
            if wait.after_step > index {
                wait.after_step -= 1;
            }
        }
        Ok(self)
    }

    pub(crate) fn verify(&self) -> Result<(), String> {
        let state = self
            .state
            .lock()
            .map_err(|_| format!("{}: tape state poisoned", self.case_name))?;
        if let Some(err) = &state.first_error {
            return Err(err.clone());
        }
        if state.cursor != self.steps.len() {
            return Err(format!(
                "{}: unused tape steps (consumed {} of {})",
                self.case_name,
                state.cursor,
                self.steps.len()
            ));
        }
        if state.waits != self.expected_waits {
            return Err(format!(
                "{}: wait mismatch: expected {:?}, got {:?}",
                self.case_name, self.expected_waits, state.waits
            ));
        }
        Ok(())
    }

    fn record_error(state: &mut State, msg: String) -> io::Error {
        if state.first_error.is_none() {
            state.first_error = Some(msg.clone());
        }
        io::Error::other(msg)
    }

    fn dispatch(
        &self,
        method: &str,
        url: &Url,
        headers: &HeaderMap,
        body: Option<&str>,
        cookie: Option<&HeaderValue>,
    ) -> io::Result<Response> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| io::Error::other("tape state poisoned"))?;
        let index = state.cursor;
        let Some(step) = self.steps.get(index) else {
            return Err(Self::record_error(
                &mut state,
                format!(
                    "{}: unexpected extra request at step {index}: {method} {url}",
                    self.case_name
                ),
            ));
        };
        if let Err(err) = check_step(
            &self.case_name,
            index,
            step,
            method,
            url,
            headers,
            body,
            cookie,
            &mut state.dynamic_uuids,
        ) {
            return Err(Self::record_error(&mut state, err));
        }
        state.cursor += 1;
        build_response(&self.fixture_dir, &self.case_name, index, &step.response)
            .map_err(|err| Self::record_error(&mut state, err))
    }
}

impl Api for Tape {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.dispatch("GET", url, headers, None, cookie.as_ref())
    }

    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.dispatch("POST", url, headers, Some(&body), cookie.as_ref())
    }

    fn pause(&self, wait: Duration) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let ms = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX);
        if ms == 0 {
            return;
        }
        let step = state.cursor;
        if let Some(last) = state.waits.last_mut().filter(|w| w.after_step == step) {
            last.ms = last.ms.saturating_add(ms);
        } else {
            state.waits.push(TapeWait {
                after_step: step,
                ms,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn check_step(
    case_name: &str,
    index: usize,
    step: &TapeStep,
    method: &str,
    url: &Url,
    headers: &HeaderMap,
    body: Option<&str>,
    cookie: Option<&HeaderValue>,
    uuids: &mut HashMap<String, String>,
) -> Result<(), String> {
    let ctx = format!("{case_name} step {index}");
    if step.request.method != method {
        return Err(format!(
            "{ctx}: method mismatch: expected {}, got {method}",
            step.request.method
        ));
    }
    let exp_url = normalize_url(&step.request.url)
        .ok_or_else(|| format!("{ctx}: invalid expected url {}", step.request.url))?;
    let got_url =
        normalize_url(url.as_str()).ok_or_else(|| format!("{ctx}: invalid actual url {url}"))?;
    if exp_url != got_url {
        return Err(format!(
            "{ctx}: url mismatch: expected {exp_url}, got {got_url}"
        ));
    }
    check_headers(&ctx, step, headers, cookie)?;
    check_body(&ctx, &step.request, body, uuids)
}

fn normalize_url(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    let scheme = url.scheme().to_ascii_lowercase();
    let host = url.host_str()?.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "https" => Some(443),
        "http" => Some(80),
        _ => None,
    };
    let port = match url.port() {
        Some(p) if Some(p) != default_port => format!(":{p}"),
        _ => String::new(),
    };
    let mut out = format!("{scheme}://{host}{port}{}", url.path());
    if let Some(q) = url.query() {
        out.push('?');
        out.push_str(q);
    }
    Some(out)
}

fn expected_header<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
    headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
        .collect()
}

fn actual_header<'a>(headers: &'a HeaderMap, name: &str) -> Vec<&'a str> {
    headers
        .get_all(name)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect()
}

fn parse_cookies(values: &[&str]) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for raw in values {
        for part in raw.split(';') {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                pairs.push((k.trim().to_owned(), v.trim().to_owned()));
            } else {
                pairs.push((trimmed.to_owned(), String::new()));
            }
        }
    }
    pairs.sort();
    pairs
}

fn normalize_content_type(raw: &str) -> String {
    let mut parts = raw.split(';');
    let mime = parts.next().unwrap_or("").trim().to_ascii_lowercase();
    let mut params: Vec<String> = parts
        .filter_map(|p| {
            let trimmed = p.trim();
            if trimmed.is_empty() {
                return None;
            }
            Some(match trimmed.split_once('=') {
                Some((k, v)) => format!(
                    "{}={}",
                    k.trim().to_ascii_lowercase(),
                    v.trim().trim_matches('"').to_ascii_lowercase()
                ),
                None => trimmed.to_ascii_lowercase(),
            })
        })
        .collect();
    params.sort();
    if params.is_empty() {
        mime
    } else {
        format!("{mime}; {}", params.join("; "))
    }
}

fn check_headers(
    ctx: &str,
    step: &TapeStep,
    actual: &HeaderMap,
    cookie: Option<&HeaderValue>,
) -> Result<(), String> {
    let exp_cookies = parse_cookies(&expected_header(&step.request.headers, "cookie"));
    let mut got_cookie_raw = actual_header(actual, "cookie");
    if let Some(v) = cookie.and_then(|v| v.to_str().ok()) {
        got_cookie_raw.push(v);
    }
    let got_cookies = parse_cookies(&got_cookie_raw);
    if exp_cookies != got_cookies {
        return Err(format!(
            "{ctx}: cookie mismatch: expected {exp_cookies:?}, got {got_cookies:?}"
        ));
    }
    for name in ["referer", "origin", "x-requested-with", "range", "if-range"] {
        let exp = expected_header(&step.request.headers, name);
        let got = actual_header(actual, name);
        if exp != got {
            return Err(format!(
                "{ctx}: header {name} mismatch: expected {exp:?}, got {got:?}"
            ));
        }
    }
    let exp_ct: Vec<String> = expected_header(&step.request.headers, "content-type")
        .into_iter()
        .map(normalize_content_type)
        .collect();
    let got_ct: Vec<String> = actual_header(actual, "content-type")
        .into_iter()
        .map(normalize_content_type)
        .collect();
    if exp_ct != got_ct {
        return Err(format!(
            "{ctx}: header content-type mismatch: expected {exp_ct:?}, got {got_ct:?}"
        ));
    }
    check_accept(ctx, &step.request.headers, actual)?;
    check_accept_encoding(ctx, step, actual)
}

fn check_accept(
    ctx: &str,
    expected: &[(String, String)],
    actual: &HeaderMap,
) -> Result<(), String> {
    let exp = expected_header(expected, "accept");
    let got = actual_header(actual, "accept");
    let exp_is_default = exp.len() == 1 && JD_DEFAULT_ACCEPTS.contains(&exp[0]);
    if got.is_empty() && exp_is_default {
        return Ok(());
    }
    if exp != got {
        return Err(format!(
            "{ctx}: header accept mismatch: expected {exp:?}, got {got:?}"
        ));
    }
    Ok(())
}

fn check_accept_encoding(ctx: &str, step: &TapeStep, actual: &HeaderMap) -> Result<(), String> {
    let exp = expected_header(&step.request.headers, "accept-encoding");
    let got = actual_header(actual, "accept-encoding");
    if step.response.body_media_len.is_some()
        && exp.iter().any(|v| v.eq_ignore_ascii_case("identity"))
        && !got.iter().any(|v| v.eq_ignore_ascii_case("identity"))
    {
        return Err(format!(
            "{ctx}: media request must send accept-encoding: identity (got {got:?})"
        ));
    }
    if !got.is_empty() && exp.iter().any(|v| v.eq_ignore_ascii_case("identity")) && got != exp {
        return Err(format!(
            "{ctx}: header accept-encoding mismatch: expected {exp:?}, got {got:?}"
        ));
    }
    Ok(())
}

fn check_body(
    ctx: &str,
    expected: &TapeRequest,
    actual: Option<&str>,
    uuids: &mut HashMap<String, String>,
) -> Result<(), String> {
    let Some(exp_body) = expected.body.as_deref() else {
        if actual.is_some_and(|b| !b.is_empty()) {
            return Err(format!("{ctx}: unexpected request body {actual:?}"));
        }
        return Ok(());
    };
    let got_body = actual.unwrap_or("");
    let is_form = expected_header(&expected.headers, "content-type")
        .iter()
        .any(|ct| normalize_content_type(ct).starts_with("application/x-www-form-urlencoded"));
    if !is_form {
        if exp_body != got_body {
            return Err(format!(
                "{ctx}: body mismatch: expected {exp_body:?}, got {got_body:?}"
            ));
        }
        return Ok(());
    }
    let exp_pairs: Vec<(String, String)> = url::form_urlencoded::parse(exp_body.as_bytes())
        .into_owned()
        .collect();
    let got_pairs: Vec<(String, String)> = url::form_urlencoded::parse(got_body.as_bytes())
        .into_owned()
        .collect();
    if exp_pairs.len() != got_pairs.len() {
        return Err(format!(
            "{ctx}: form field count mismatch: expected {exp_pairs:?}, got {got_pairs:?}"
        ));
    }
    for ((ek, ev), (gk, gv)) in exp_pairs.iter().zip(got_pairs.iter()) {
        if ek != gk {
            return Err(format!(
                "{ctx}: form key mismatch: expected {ek:?}={ev:?}, got {gk:?}={gv:?}"
            ));
        }
        if ek == "device_id" && is_uuid_placeholder(ev) {
            check_dynamic_uuid(ctx, ev, gv, uuids)?;
            continue;
        }
        if ev != gv {
            return Err(format!(
                "{ctx}: form value mismatch for {ek:?}: expected {ev:?}, got {gv:?}"
            ));
        }
    }
    Ok(())
}

fn is_uuid_placeholder(val: &str) -> bool {
    val.strip_prefix("00000000-0000-4000-8000-")
        .is_some_and(|tail| tail.len() == 12 && tail.bytes().all(|b| b.is_ascii_digit()))
}

fn is_uuid_v4(val: &str) -> bool {
    let bytes = val.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (idx, &b) in bytes.iter().enumerate() {
        if matches!(idx, 8 | 13 | 18 | 23) {
            if b != b'-' {
                return false;
            }
        } else if !b.is_ascii_hexdigit() {
            return false;
        }
    }
    bytes[14] == b'4' && matches!(bytes[19].to_ascii_lowercase(), b'8' | b'9' | b'a' | b'b')
}

fn check_dynamic_uuid(
    ctx: &str,
    placeholder: &str,
    actual: &str,
    uuids: &mut HashMap<String, String>,
) -> Result<(), String> {
    if !is_uuid_v4(actual) {
        return Err(format!(
            "{ctx}: device_id must be a valid UUID-v4, got {actual:?}"
        ));
    }
    let normalized = actual.to_ascii_lowercase();
    if let Some(prev) = uuids.get(placeholder) {
        if prev != &normalized {
            return Err(format!(
                "{ctx}: device_id reuse mismatch for {placeholder}: expected {prev}, got {normalized}"
            ));
        }
    } else {
        if uuids.values().any(|used| used == &normalized) {
            return Err(format!(
                "{ctx}: device_id collision for {placeholder}: {normalized} already bound to another placeholder"
            ));
        }
        uuids.insert(placeholder.to_owned(), normalized);
    }
    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn build_response(
    fixture_dir: &Path,
    case_name: &str,
    index: usize,
    resp: &TapeResponse,
) -> Result<Response, String> {
    let bytes = if let Some(file) = &resp.body_file {
        let path = fixture_dir.join(file);
        std::fs::read(&path)
            .map_err(|e| format!("{case_name} step {index}: read {}: {e}", path.display()))?
    } else if let Some(len) = resp.body_media_len {
        media_bytes(len)
    } else if let Some(encoded) = &resp.body_base64 {
        base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|e| format!("{case_name} step {index}: decode body_base64: {e}"))?
    } else {
        Vec::new()
    };
    let actual_sha = sha256_hex(&bytes);
    if actual_sha != resp.body_sha256 {
        return Err(format!(
            "{case_name} step {index}: response body sha256 mismatch: expected {}, got {actual_sha}",
            resp.body_sha256
        ));
    }
    let mut builder = http::Response::builder().status(resp.status);
    for (k, v) in &resp.headers {
        let name = HeaderName::from_bytes(k.as_bytes())
            .map_err(|e| format!("{case_name} step {index}: bad header {k}: {e}"))?;
        let val = HeaderValue::from_str(v)
            .map_err(|e| format!("{case_name} step {index}: bad header value {k}: {e}"))?;
        builder = builder.header(name, val);
    }
    let body: Box<dyn Read + Send> = Box::new(Cursor::new(bytes));
    builder
        .body(body)
        .map_err(|e| format!("{case_name} step {index}: build response: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_step(
        method: &str,
        url: &str,
        req_headers: Vec<(&str, &str)>,
        body: Option<&str>,
    ) -> TapeStep {
        let empty_sha = sha256_hex(&[]);
        TapeStep {
            request: TapeRequest {
                method: method.to_owned(),
                url: url.to_owned(),
                headers: req_headers
                    .into_iter()
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
                    .collect(),
                body: body.map(str::to_owned),
            },
            response: TapeResponse {
                status: 200,
                headers: vec![("content-type".to_owned(), "text/html".to_owned())],
                body_file: None,
                body_media_len: None,
                body_base64: None,
                body_sha256: empty_sha,
            },
        }
    }

    fn make_tape(steps: Vec<TapeStep>, waits_ms: Vec<TapeWait>) -> Tape {
        Tape::from_file(
            PathBuf::new(),
            "synthetic".to_owned(),
            TapeFile {
                version: 1,
                operation: "resolve".to_owned(),
                environment: "DOWNLOAD".to_owned(),
                input: "https://example.test/a".to_owned(),
                steps,
                waits_ms,
                outcome: serde_json::json!({}),
            },
        )
    }

    #[test]
    fn rejects_missing_cookie_and_retains_first_mismatch() {
        let tape = make_tape(
            vec![sample_step(
                "GET",
                "https://example.test/a",
                vec![("cookie", "lang=english; xfss=u1")],
                None,
            )],
            vec![],
        );
        let url = Url::parse("https://example.test/a").unwrap();
        let err = tape
            .get(
                &url,
                &HeaderMap::new(),
                Some(HeaderValue::from_static("lang=english")),
            )
            .map(|_| ())
            .unwrap_err();
        assert!(err.to_string().contains("cookie mismatch"), "{err}");
        let verify_err = tape.verify().unwrap_err();
        assert!(verify_err.contains("cookie mismatch"), "{verify_err}");
    }

    #[test]
    fn rejects_wrong_post_field_and_bad_device_id() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/x-www-form-urlencoded"),
        );
        let url = Url::parse("https://katfile.com/kffile000001").unwrap();

        let tape = make_tape(
            vec![sample_step(
                "POST",
                "https://katfile.com/kffile000001",
                vec![("content-type", "application/x-www-form-urlencoded")],
                Some("op=download2&adblock_detected=0"),
            )],
            vec![],
        );
        assert!(
            tape.post(
                &url,
                &headers,
                "op=download2&adblock_detected=".to_owned(),
                None
            )
            .is_err()
        );
        assert!(tape.verify().unwrap_err().contains("adblock_detected"));

        let tape = make_tape(
            vec![sample_step(
                "POST",
                "https://katfile.com/kffile000001",
                vec![("content-type", "application/x-www-form-urlencoded")],
                Some("op=download2&device_id=00000000-0000-4000-8000-000000000001"),
            )],
            vec![],
        );
        assert!(
            tape.post(
                &url,
                &headers,
                "op=download2&device_id=not-a-uuid".to_owned(),
                None
            )
            .is_err()
        );
        assert!(tape.verify().unwrap_err().contains("UUID-v4"));

        let tape = make_tape(
            vec![
                sample_step(
                    "POST",
                    "https://katfile.com/kffile000001",
                    vec![("content-type", "application/x-www-form-urlencoded")],
                    Some("op=download2&device_id=00000000-0000-4000-8000-000000000001"),
                ),
                sample_step(
                    "POST",
                    "https://katfile.com/kffile000001",
                    vec![("content-type", "application/x-www-form-urlencoded")],
                    Some("op=download2&device_id=00000000-0000-4000-8000-000000000001"),
                ),
            ],
            vec![],
        );
        tape.post(
            &url,
            &headers,
            "op=download2&device_id=11111111-2222-4333-8444-555555555555".to_owned(),
            None,
        )
        .unwrap();
        assert!(
            tape.post(
                &url,
                &headers,
                "op=download2&device_id=aaaaaaaa-bbbb-4ccc-9ddd-eeeeeeeeeeee".to_owned(),
                None,
            )
            .is_err()
        );
        assert!(tape.verify().unwrap_err().contains("reuse mismatch"));
    }

    #[test]
    fn rejects_wrong_referer_missing_xhr_reordering_waits_and_unused_steps() {
        let url_a = Url::parse("https://example.test/a").unwrap();
        let url_b = Url::parse("https://example.test/b").unwrap();

        let tape = make_tape(
            vec![sample_step(
                "GET",
                "https://example.test/b",
                vec![("referer", "https://example.test/a")],
                None,
            )],
            vec![],
        );
        assert!(tape.get(&url_b, &HeaderMap::new(), None).is_err());
        assert!(tape.verify().unwrap_err().contains("referer"));

        let tape = make_tape(
            vec![sample_step(
                "POST",
                "https://example.test/a",
                vec![
                    ("x-requested-with", "XMLHttpRequest"),
                    ("accept", "*/*"),
                    (
                        "content-type",
                        "application/x-www-form-urlencoded; charset=UTF-8",
                    ),
                ],
                Some("page=2"),
            )],
            vec![],
        );
        let mut ct_only = HeaderMap::new();
        ct_only.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/x-www-form-urlencoded; charset=UTF-8"),
        );
        assert!(
            tape.post(&url_a, &ct_only, "page=2".to_owned(), None)
                .is_err()
        );
        assert!(tape.verify().unwrap_err().contains("x-requested-with"));

        let tape = make_tape(
            vec![
                sample_step("GET", "https://example.test/a", vec![], None),
                sample_step("GET", "https://example.test/b", vec![], None),
            ],
            vec![],
        );
        assert!(tape.get(&url_b, &HeaderMap::new(), None).is_err());
        assert!(tape.verify().unwrap_err().contains("url mismatch"));

        let tape = make_tape(
            vec![
                sample_step("GET", "https://example.test/a", vec![], None),
                sample_step("GET", "https://example.test/b", vec![], None),
            ],
            vec![TapeWait {
                after_step: 1,
                ms: 2000,
            }],
        );
        tape.get(&url_a, &HeaderMap::new(), None).unwrap();
        tape.get(&url_b, &HeaderMap::new(), None).unwrap();
        assert!(tape.verify().unwrap_err().contains("wait mismatch"));

        let tape = make_tape(
            vec![
                sample_step("GET", "https://example.test/a", vec![], None),
                sample_step("GET", "https://example.test/b", vec![], None),
            ],
            vec![],
        );
        tape.get(&url_a, &HeaderMap::new(), None).unwrap();
        assert!(tape.verify().unwrap_err().contains("unused tape steps"));
    }

    #[test]
    fn enforces_header_map_cookies_distinct_uuids_base64_and_identical_skip() {
        let url = Url::parse("https://example.test/a").unwrap();
        let tape = make_tape(
            vec![sample_step(
                "GET",
                "https://example.test/a",
                vec![("cookie", "a=1")],
                None,
            )],
            vec![],
        );
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, HeaderValue::from_static("a=2"));
        assert!(tape.get(&url, &h, None).is_err());
        assert!(tape.verify().unwrap_err().contains("cookie mismatch"));

        let mut post_h = HeaderMap::new();
        post_h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/x-www-form-urlencoded"),
        );
        let uuid_tape = make_tape(
            vec![
                sample_step(
                    "POST",
                    "https://example.test/a",
                    vec![("content-type", "application/x-www-form-urlencoded")],
                    Some("device_id=00000000-0000-4000-8000-000000000001"),
                ),
                sample_step(
                    "POST",
                    "https://example.test/a",
                    vec![("content-type", "application/x-www-form-urlencoded")],
                    Some("device_id=00000000-0000-4000-8000-000000000002"),
                ),
            ],
            vec![],
        );
        let same = "device_id=11111111-2222-4333-8444-555555555555";
        uuid_tape
            .post(&url, &post_h, same.to_owned(), None)
            .unwrap();
        assert!(
            uuid_tape
                .post(&url, &post_h, same.to_owned(), None)
                .is_err()
        );
        assert!(uuid_tape.verify().unwrap_err().contains("collision"));

        let payload = b"hello base64";
        let mut step = sample_step("GET", "https://example.test/a", vec![], None);
        step.response.body_base64 = Some(base64::engine::general_purpose::STANDARD.encode(payload));
        step.response.body_sha256 = sha256_hex(payload);
        let b64_tape = make_tape(vec![step], vec![]);
        let mut resp = b64_tape.get(&url, &HeaderMap::new(), None).unwrap();
        let mut got = Vec::new();
        resp.body_mut().read_to_end(&mut got).unwrap();
        assert_eq!(got, payload);
        b64_tape.verify().unwrap();

        let step0 = sample_step(
            "GET",
            "https://example.test/a",
            vec![("referer", "https://example.test/1")],
            None,
        );
        let step1 = sample_step(
            "GET",
            "https://example.test/a",
            vec![("referer", "https://example.test/2")],
            None,
        );
        let diff_tape = make_tape(vec![step0, step1], vec![]);
        assert!(
            diff_tape
                .skip_identical_duplicate_get(1, "https://example.test/a")
                .is_err()
        );
    }
}
