#![forbid(unsafe_code)]

pub fn host_of(url: Option<String>) -> Result<Option<String>, String> {
    Ok(url.as_deref().and_then(jd_webview_hosts::host_of))
}
