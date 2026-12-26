use super::super::{size, url_name};
use super::{Error, Item, Link, Page, decode, first, rx};

pub(super) fn read(link: &Link, page: &Page) -> Result<Item, Error> {
    let b = &page.body;
    let (name, raw) = match link.host {
        "upstore.net" | "mountfile.net" => {
            if link.host == "upstore.net"
                && !b.contains(&format!("value=\"{}", link.fid))
                && !rx!(r#"class=["']features (?:minus|plus)"#).is_match(b)
            {
                return Err(Error::Missing);
            }
            let name = first(rx!(r#"<h2\s+style\s*=\s*["']margin:0["']\s*>([^<]+)"#), b)
                .or_else(|| first(rx!("<title>Download file ([^<]+?) &mdash;"), b));
            let raw = first(rx!(r#"class\s*=\s*["']comment["']\s*>([^<]+)"#), b);
            if link.host == "mountfile.net"
                && (page.url.path() == "/" || name.is_none() || raw.is_none())
            {
                return Err(Error::Missing);
            }
            (name, raw)
        }
        "uploadgig.com" => (
            first(rx!(r#"class=["']filename["']>([^<]+)"#), b)
                .or_else(|| first(rx!(r#"id=["']pg_title["']>Download "([^"]+)"#), b)),
            first(rx!(r#"class=["']filesize["']>\[([^\]]+)"#), b),
        ),
        "file4go.net" => (
            first(rx!(r#"(?:Nome:</b>|id=["']titulo_a["']>)\s*([^<]*)"#), b),
            first(rx!(r"(?:Tamanho|File size)\s*:\s*</b>\s*([^<]+)"), b),
        ),
        "uploader.jp" => (
            first(
                rx!(r#"オリジナル(?:</span>\s*<span class=["']right["']>|</th>\s*<td>)([^<]+)"#),
                b,
            ),
            first(rx!(r"(?:download \(|容量</th>\s*<td>)([^<)]+)"), b),
        ),
        "upfile.vn" => {
            if matches!(page.url.path(), "/error.html" | "/index.html")
                || !rx!(r#"class=["'](?:downloadPageTable(?:V2)?|Download)["']"#).is_match(b)
            {
                return Err(Error::Missing);
            }
            (
                first(rx!(r"<h1>(.*?) \([\d.,]+\s*[kmg]b\)</h1>"), b),
                first(rx!(r"\(([\d.,]+\s*[kmg]b)\)</h1>"), b),
            )
        }
        "file-upload.net" => {
            if link.url.path().contains("view") && !page.url.path().contains("view") {
                return Err(Error::Missing);
            }
            (
                first(
                    rx!(
                        r#"(?:<title>File-Upload\.net - |<h1 class=['"]dateiname['"]>|<h1>Bildeigenschaften von ")([^<"]+)"#
                    ),
                    b,
                ),
                first(rx!(r"Dateigröße:</label>\s*<span>([^<]+)"), b)
                    .or_else(|| first(rx!(r"(\d+(?:\.\d+)?\s*(?:Kbyte|[KMG]?B(?:ytes)?))\b"), b)),
            )
        }
        "androidfilehost.com" => (
            first(rx!(r#"id=["']filename["'][^>]*value=["']([^"']+)"#), b),
            first(rx!(r#"id=["']file_size["'][^>]*value=["'](\d+)"#), b),
        ),
        "fast2share.com" => (
            first(rx!(r#"class=["']fb-dl__name["'][^>]*>([^<]+)"#), b),
            first(
                rx!(r#"class=["']fb-dl__meta["'][^>]*>\s*<span><b>([^<]+)"#),
                b,
            ),
        ),
        _ => return Err(Error::Invalid),
    };
    finish(link, name, raw)
}

fn finish(link: &Link, name: Option<&str>, raw: Option<&str>) -> Result<Item, Error> {
    let bytes = raw.and_then(|s| {
        size(
            s,
            if s.to_ascii_lowercase().contains("kbyte") {
                Some(true)
            } else {
                None
            },
        )
    });
    if link.host == "androidfilehost.com" && bytes.is_none() {
        return Err(Error::Invalid);
    }
    if link.host == "file4go.net" && name == Some("") && bytes == Some(0) {
        return Err(Error::Missing);
    }
    let filename = match name {
        Some(n) => decode(n),
        None if matches!(link.host, "upstore.net" | "uploadgig.com") => link
            .url
            .path_segments()
            .and_then(|mut segments| segments.next_back())
            .and_then(url_name)
            .unwrap_or_else(|| link.fid.clone()),
        None if matches!(link.host, "uploader.jp" | "fast2share.com") => link.fid.clone(),
        None => return Err(Error::Invalid),
    };
    Item::new(&filename, bytes)
}
