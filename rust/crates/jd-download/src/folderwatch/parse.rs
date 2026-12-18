use super::{Error, ImportJob, JobPriority, ParsedFile, Result, TriState, UnsupportedOption};
use crate::publish::validate_name;
use std::{
    collections::HashSet,
    path::{Component, Path, PathBuf},
};
use url::Url;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileFormat {
    Text,
    Urls,
    Json,
    CrawlJob,
}

impl FileFormat {
    #[must_use]
    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "txt" => Some(Self::Text),
            "urls" => Some(Self::Urls),
            "json" => Some(Self::Json),
            "crawljob" => Some(Self::CrawlJob),
            _ => None,
        }
    }
}

pub fn parse_content(format: FileFormat, content: &str, max_entries: usize) -> Result<ParsedFile> {
    let parsed = match format {
        FileFormat::Text | FileFormat::Urls => parse_line_urls(format, content, max_entries)?,
        FileFormat::Json => parse_json_file(content, max_entries)?,
        FileFormat::CrawlJob => parse_crawljob(content, max_entries)?,
    };
    if parsed.jobs.is_empty() {
        return Err(Error::ParseFailed(
            "no valid HTTP/HTTPS URLs found in input".to_owned(),
        ));
    }
    Ok(parsed)
}

fn sanitize_raw_url(raw: &str) -> String {
    if let Ok(parsed) = Url::parse(raw) {
        let mut out = format!("{}://", parsed.scheme());
        if let Some(host) = parsed.host_str() {
            out.push_str(host);
        }
        if let Some(port) = parsed.port() {
            out.push(':');
            out.push_str(&port.to_string());
        }
        out.push_str(parsed.path());
        return out;
    }
    let no_frag = raw.split('#').next().unwrap_or(raw);
    let no_query = no_frag.split('?').next().unwrap_or(no_frag);
    let stripped = if let Some((scheme, rest)) = no_query.split_once("://") {
        let tail = match rest.split_once('/') {
            Some((auth, path)) => {
                let host = auth.rsplit_once('@').map_or(auth, |(_, h)| h);
                format!("{host}/{path}")
            }
            None => rest.rsplit_once('@').map_or(rest, |(_, h)| h).to_owned(),
        };
        format!("{scheme}://{tail}")
    } else {
        no_query.to_owned()
    };
    stripped
        .chars()
        .filter(char::is_ascii_graphic)
        .take(96)
        .collect()
}

fn validate_http_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    let parsed = Url::parse(trimmed)
        .map_err(|_| Error::ParseFailed(format!("invalid URL: {}", sanitize_raw_url(trimmed))))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.host_str().is_none()
    {
        return Err(Error::ParseFailed(format!(
            "unsupported or credentialed URL: {}",
            sanitize_raw_url(trimmed)
        )));
    }
    Ok(parsed.to_string())
}

fn extract_urls_from_text(text: &str, max_urls: usize) -> Result<Vec<String>> {
    let mut urls = Vec::new();
    let mut seen = HashSet::new();
    for token in text.split_whitespace() {
        let candidate = token.trim_matches(|c| matches!(c, ',' | ';' | '"' | '\'' | '<' | '>'));
        if candidate.is_empty() {
            continue;
        }
        if candidate.starts_with("http://") || candidate.starts_with("https://") {
            let valid = validate_http_url(candidate)?;
            if seen.insert(valid.clone()) {
                urls.push(valid);
                if urls.len() > max_urls {
                    return Err(Error::TooManyEntries);
                }
            }
        }
    }
    Ok(urls)
}

fn parse_line_urls(format: FileFormat, content: &str, max_entries: usize) -> Result<ParsedFile> {
    let mut urls = Vec::new();
    let mut seen = HashSet::new();
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let valid = validate_http_url(line)?;
        if seen.insert(valid.clone()) {
            urls.push(valid);
            if urls.len() > max_entries {
                return Err(Error::TooManyEntries);
            }
        }
    }
    let jobs = if urls.is_empty() {
        Vec::new()
    } else {
        vec![empty_job(urls)]
    };
    Ok(ParsedFile {
        format,
        jobs,
        unsupported: Vec::new(),
    })
}

fn empty_job(urls: Vec<String>) -> ImportJob {
    ImportJob {
        urls,
        package_name: None,
        download_folder: None,
        filename: None,
        chunks: None,
        priority: None,
        enabled: TriState::Unset,
        auto_start: TriState::Unset,
        auto_confirm: TriState::Unset,
        forced_start: TriState::Unset,
        comment: None,
    }
}

fn parse_json_file(content: &str, max_entries: usize) -> Result<ParsedFile> {
    let root: serde_json::Value = serde_json::from_str(content)
        .map_err(|e| Error::ParseFailed(format!("invalid JSON: {e}")))?;
    let items = match &root {
        serde_json::Value::Array(arr) => arr.as_slice(),
        serde_json::Value::Object(map) => match map.get("jobs") {
            Some(serde_json::Value::Array(arr)) => arr.as_slice(),
            _ => {
                return Err(Error::ParseFailed(
                    "JSON root must be an array or an object with a \"jobs\" array".to_owned(),
                ));
            }
        },
        _ => {
            return Err(Error::ParseFailed(
                "JSON root must be an array or object".to_owned(),
            ));
        }
    };
    parse_json_entries(FileFormat::Json, items, max_entries)
}

fn parse_crawljob(content: &str, max_entries: usize) -> Result<ParsedFile> {
    if content.trim_start().starts_with('[') {
        let items: Vec<serde_json::Value> = serde_json::from_str(content)
            .map_err(|e| Error::ParseFailed(format!("invalid crawljob JSON: {e}")))?;
        return parse_json_entries(FileFormat::CrawlJob, &items, max_entries);
    }
    parse_crawljob_properties(content, max_entries)
}

fn parse_json_entries(
    format: FileFormat,
    items: &[serde_json::Value],
    max_entries: usize,
) -> Result<ParsedFile> {
    if items.len() > max_entries {
        return Err(Error::TooManyEntries);
    }
    let mut jobs = Vec::new();
    let mut unsupported = Vec::new();
    for item in items {
        let map = item
            .as_object()
            .ok_or_else(|| Error::ParseFailed("each job entry must be a JSON object".to_owned()))?;
        let mut draft = CrawlDraft::default();
        for (key, value) in map {
            apply_json_field(&mut draft, key, value, &mut unsupported)?;
        }
        if let Some(job) = draft.finish(max_entries)? {
            jobs.push(job);
            if jobs.len() > max_entries {
                return Err(Error::TooManyEntries);
            }
        }
    }
    Ok(ParsedFile {
        format,
        jobs,
        unsupported,
    })
}

#[derive(Default)]
struct CrawlDraft {
    text: String,
    urls: Vec<String>,
    package_name: Option<String>,
    download_folder: Option<PathBuf>,
    filename: Option<String>,
    chunks: Option<u16>,
    priority: Option<JobPriority>,
    enabled: TriState,
    auto_start: TriState,
    auto_confirm: TriState,
    forced_start: TriState,
    comment: Option<String>,
}

impl CrawlDraft {
    fn finish(mut self, max_urls: usize) -> Result<Option<ImportJob>> {
        if !self.text.trim().is_empty() {
            let extracted = extract_urls_from_text(&self.text, max_urls)?;
            for u in extracted {
                if !self.urls.contains(&u) {
                    self.urls.push(u);
                }
            }
        }
        if self.urls.is_empty() {
            return Ok(None);
        }
        if self.urls.len() > max_urls {
            return Err(Error::TooManyEntries);
        }
        if let Some(ref name) = self.filename {
            validate_name(name)
                .map_err(|_| Error::ParseFailed(format!("invalid filename: {name}")))?;
        }
        if let Some(ref folder) = self.download_folder {
            validate_download_folder(folder)?;
        }
        Ok(Some(ImportJob {
            urls: self.urls,
            package_name: self.package_name,
            download_folder: self.download_folder,
            filename: self.filename,
            chunks: self.chunks,
            priority: self.priority,
            enabled: self.enabled,
            auto_start: self.auto_start,
            auto_confirm: self.auto_confirm,
            forced_start: self.forced_start,
            comment: self.comment,
        }))
    }
}

fn validate_download_folder(path: &Path) -> Result<()> {
    let raw = path
        .to_str()
        .ok_or_else(|| Error::ParseFailed("downloadFolder must be valid UTF-8".to_owned()))?;
    if raw.contains('\0') {
        return Err(Error::ParseFailed(
            "downloadFolder contains NUL byte".to_owned(),
        ));
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(Error::ParseFailed(
            "downloadFolder must not contain parent traversal (..)".to_owned(),
        ));
    }
    if let Ok(meta) = std::fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(Error::SymlinkRejected);
    }
    Ok(())
}

fn parse_tristate(raw: &str) -> Result<TriState> {
    match raw.trim().to_ascii_uppercase().as_str() {
        "TRUE" | "1" => Ok(TriState::True),
        "FALSE" | "0" => Ok(TriState::False),
        "UNSET" | "NULL" | "" => Ok(TriState::Unset),
        other => Err(Error::ParseFailed(format!(
            "invalid boolean status: {other}"
        ))),
    }
}

fn unquote_property_string(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("null") {
        return String::new();
    }
    if trimmed.starts_with('"')
        && trimmed.ends_with('"')
        && let Ok(parsed) = serde_json::from_str::<String>(trimmed)
    {
        return parsed;
    }
    trimmed.replace("\\\\", "\\")
}

fn parse_crawljob_properties(content: &str, max_entries: usize) -> Result<ParsedFile> {
    let mut jobs = Vec::new();
    let mut unsupported = Vec::new();
    let mut entry: Option<CrawlDraft> = None;
    let mut seen_keys = HashSet::new();
    let mut rest_text: Option<String> = None;
    let mut raw_urls = String::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if let Some(rest) = rest_text.as_mut() {
            if !line.is_empty() {
                rest.push_str(line);
                rest.push('\n');
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with("http://") || line.starts_with("https://") {
            raw_urls.push_str(line);
            raw_urls.push('\n');
            continue;
        }
        let Some(eq) = line.find('=') else {
            flush_draft(&mut entry, &mut jobs, max_entries)?;
            seen_keys.clear();
            continue;
        };
        if eq == 0 {
            flush_draft(&mut entry, &mut jobs, max_entries)?;
            seen_keys.clear();
            continue;
        }
        let key = line[..eq].trim();
        let val = line[eq + 1..].trim();
        if key.eq_ignore_ascii_case("resttext") {
            let mut buf = String::new();
            if !val.is_empty() {
                buf.push_str(val);
                buf.push('\n');
            }
            rest_text = Some(buf);
            continue;
        }
        let norm = key.to_ascii_lowercase();
        if seen_keys.contains(&norm) {
            flush_draft(&mut entry, &mut jobs, max_entries)?;
            seen_keys.clear();
        }
        seen_keys.insert(norm);
        if val.is_empty() {
            continue;
        }
        let draft = entry.get_or_insert_with(CrawlDraft::default);
        apply_property_field(draft, key, val, &mut unsupported)?;
    }

    if let Some(rest) = rest_text
        && !rest.is_empty()
    {
        let draft = entry.get_or_insert_with(CrawlDraft::default);
        draft.text.push('\n');
        draft.text.push_str(&rest);
    }
    if !raw_urls.is_empty() {
        let draft = entry.get_or_insert_with(CrawlDraft::default);
        draft.text.push('\n');
        draft.text.push_str(&raw_urls);
    }
    flush_draft(&mut entry, &mut jobs, max_entries)?;
    Ok(ParsedFile {
        format: FileFormat::CrawlJob,
        jobs,
        unsupported,
    })
}

fn flush_draft(
    entry: &mut Option<CrawlDraft>,
    jobs: &mut Vec<ImportJob>,
    max_entries: usize,
) -> Result<()> {
    if let Some(draft) = entry.take()
        && let Some(job) = draft.finish(max_entries)?
    {
        jobs.push(job);
        if jobs.len() > max_entries {
            return Err(Error::TooManyEntries);
        }
    }
    Ok(())
}

fn apply_property_field(
    draft: &mut CrawlDraft,
    key: &str,
    val: &str,
    unsupported: &mut Vec<UnsupportedOption>,
) -> Result<()> {
    match key.to_ascii_lowercase().as_str() {
        "text" => {
            let s = unquote_property_string(val);
            if !s.is_empty() {
                if !draft.text.is_empty() {
                    draft.text.push('\n');
                }
                draft.text.push_str(&s);
            }
        }
        "packagename" | "package_name" => {
            let s = unquote_property_string(val);
            if !s.is_empty() {
                draft.package_name = Some(s);
            }
        }
        "downloadfolder" | "download_folder" => {
            let s = unquote_property_string(val);
            if !s.is_empty() {
                draft.download_folder = Some(PathBuf::from(s));
            }
        }
        "filename" => {
            let s = unquote_property_string(val);
            if !s.is_empty() {
                draft.filename = Some(s);
            }
        }
        "chunks" => {
            let parsed = val
                .parse::<u16>()
                .map_err(|_| Error::ParseFailed(format!("invalid chunks: {val}")))?;
            if parsed > 0 {
                draft.chunks = Some(parsed.min(16));
            }
        }
        "priority" => {
            if !val.eq_ignore_ascii_case("null") {
                let p = JobPriority::parse_name(&unquote_property_string(val))
                    .ok_or_else(|| Error::ParseFailed(format!("invalid priority: {val}")))?;
                draft.priority = Some(p);
            }
        }
        "enabled" => draft.enabled = parse_tristate(val)?,
        "autostart" | "auto_start" => draft.auto_start = parse_tristate(val)?,
        "autoconfirm" | "auto_confirm" => draft.auto_confirm = parse_tristate(val)?,
        "forcedstart" | "forced_start" => draft.forced_start = parse_tristate(val)?,
        "comment" => {
            let s = unquote_property_string(val);
            if !s.is_empty() {
                draft.comment = Some(s);
            }
        }
        "type" => {
            if !unquote_property_string(val).eq_ignore_ascii_case("normal") {
                unsupported.push(UnsupportedOption {
                    key: key.to_owned(),
                    value: val.to_owned(),
                    reason: "only NORMAL crawljob type is supported".to_owned(),
                });
            }
        }
        _ => record_unsupported(key, val, unsupported),
    }
    Ok(())
}

fn apply_json_field(
    draft: &mut CrawlDraft,
    key: &str,
    value: &serde_json::Value,
    unsupported: &mut Vec<UnsupportedOption>,
) -> Result<()> {
    if value.is_null() {
        return Ok(());
    }
    match key.to_ascii_lowercase().as_str() {
        "urls" => {
            let arr = value
                .as_array()
                .ok_or_else(|| Error::ParseFailed("urls must be a JSON array".to_owned()))?;
            for item in arr {
                let raw = item
                    .as_str()
                    .ok_or_else(|| Error::ParseFailed("urls entries must be strings".to_owned()))?;
                let valid = validate_http_url(raw)?;
                if !draft.urls.contains(&valid) {
                    draft.urls.push(valid);
                }
            }
        }
        "url" => {
            let raw = value
                .as_str()
                .ok_or_else(|| Error::ParseFailed("url must be a string".to_owned()))?;
            let valid = validate_http_url(raw)?;
            if !draft.urls.contains(&valid) {
                draft.urls.push(valid);
            }
        }
        "text" => {
            if let Some(s) = value.as_str() {
                draft.text.push_str(s);
            } else {
                return Err(Error::ParseFailed("text must be a string".to_owned()));
            }
        }
        "packagename" | "package_name" => {
            let s = json_nonempty_str(key, value)?;
            draft.package_name = Some(s);
        }
        "downloadfolder" | "download_folder" => {
            let s = json_nonempty_str(key, value)?;
            draft.download_folder = Some(PathBuf::from(s));
        }
        "filename" => {
            let s = json_nonempty_str(key, value)?;
            draft.filename = Some(s);
        }
        "chunks" => {
            let n = value
                .as_u64()
                .and_then(|v| u16::try_from(v).ok())
                .ok_or_else(|| Error::ParseFailed("chunks must be an integer".to_owned()))?;
            if n > 0 {
                draft.chunks = Some(n.min(16));
            }
        }
        "priority" => {
            let s = value
                .as_str()
                .ok_or_else(|| Error::ParseFailed("priority must be a string".to_owned()))?;
            let p = JobPriority::parse_name(s)
                .ok_or_else(|| Error::ParseFailed(format!("invalid priority: {s}")))?;
            draft.priority = Some(p);
        }
        "enabled" => draft.enabled = json_tristate(value)?,
        "autostart" | "auto_start" => draft.auto_start = json_tristate(value)?,
        "autoconfirm" | "auto_confirm" => draft.auto_confirm = json_tristate(value)?,
        "forcedstart" | "forced_start" => draft.forced_start = json_tristate(value)?,
        "comment" => {
            if let Some(s) = value.as_str()
                && !s.is_empty()
            {
                draft.comment = Some(s.to_owned());
            }
        }
        "type" => {
            if value
                .as_str()
                .is_none_or(|s| !s.eq_ignore_ascii_case("normal"))
            {
                unsupported.push(UnsupportedOption {
                    key: key.to_owned(),
                    value: value.to_string(),
                    reason: "only NORMAL crawljob type is supported".to_owned(),
                });
            }
        }
        _ => record_unsupported(key, &value.to_string(), unsupported),
    }
    Ok(())
}

fn json_nonempty_str(key: &str, value: &serde_json::Value) -> Result<String> {
    let s = value
        .as_str()
        .ok_or_else(|| Error::ParseFailed(format!("{key} must be a string")))?;
    Ok(s.to_owned())
}

fn json_tristate(value: &serde_json::Value) -> Result<TriState> {
    match value {
        serde_json::Value::Bool(true) => Ok(TriState::True),
        serde_json::Value::Bool(false) => Ok(TriState::False),
        serde_json::Value::String(s) => parse_tristate(s),
        _ => Err(Error::ParseFailed(
            "expected boolean or status string".to_owned(),
        )),
    }
}

fn record_unsupported(key: &str, val: &str, unsupported: &mut Vec<UnsupportedOption>) {
    let reason = match key.to_ascii_lowercase().as_str() {
        "extractafterdownload" | "extractpasswords" => {
            "automatic post-download archive extraction options are not wired in folder watch"
        }
        "downloadpassword" => "plaintext password options are not accepted by folder watch",
        "overwritepackagizerenabled" | "setbeforepackagizerenabled" => {
            "packagizer override flags belong to the link collection pipeline"
        }
        "deepanalyseenabled" | "addofflinelink" => {
            "crawler deep-analysis and offline-link flags are not supported in folder watch"
        }
        _ => "unsupported or unrecognized option",
    };
    unsupported.push(UnsupportedOption {
        key: key.to_owned(),
        value: val.to_owned(),
        reason: reason.to_owned(),
    });
}
