use super::{
    Api, Crawler, Error, Method, Url,
    api::{field, json},
    decode, first, last, rx,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use http::{HeaderMap, HeaderValue, header};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use turso::core::{CipherMode, EncryptionContext, EncryptionKey};

const AAD: &[u8] = b"htv-insecure-v1";
fn cipher() -> Result<EncryptionContext, Error> {
    let key = EncryptionKey::new_256(Sha256::digest(b"htv-insecure-handshake-v1").into());
    EncryptionContext::new(CipherMode::Aes256Gcm, &key, 4096).map_err(|_| Error::Protocol)
}
pub(super) fn encode(obj: &Value) -> Result<String, Error> {
    let (bytes, iv) = cipher()?
        .encrypt_chunk(obj.to_string().as_bytes(), AAD)
        .map_err(|_| Error::Protocol)?;
    let (data, tag) = bytes.split_at(bytes.len().checked_sub(16).ok_or(Error::Protocol)?);
    Ok(B64.encode(json!({"v":1,"alg":"AES-256-GCM","iv":B64.encode(iv),"tag":B64.encode(tag),"data":B64.encode(data)}).to_string()))
}
pub(super) fn token(raw: &str) -> Result<Value, Error> {
    let envelope: Value = serde_json::from_slice(&B64.decode(raw).map_err(|_| Error::Protocol)?)
        .map_err(|_| Error::Protocol)?;
    let part = |k: &str| {
        B64.decode(field(&envelope[k])?)
            .map_err(|_| Error::Protocol)
    };
    let mut data = part("data")?;
    let iv = part("iv")?;
    let tag = part("tag")?;
    if iv.len() != 12 || tag.len() != 16 || envelope["alg"] != "AES-256-GCM" || envelope["v"] != 1 {
        return Err(Error::Protocol);
    }
    data.extend(tag);
    let bytes = cipher()?
        .decrypt_chunk(&data, &iv, AAD)
        .map_err(|_| Error::Protocol)?;
    serde_json::from_slice(&bytes).map_err(|_| Error::Protocol)
}
fn endpoint(s: &str) -> Result<Url, Error> {
    Url::parse(s).map_err(|_| Error::Protocol)
}
impl<A: Api> Crawler<'_, A> {
    pub(super) fn hanime(&mut self, html: &str) -> Result<(), Error> {
        let slug = last(self.root.path()).to_owned();
        let id = rx!(r#"data-video-id="(\d+)"\s+data-video-slug="([^"]+)""#)
            .captures_iter(html)
            .find(|c| c[2] == slug)
            .and_then(|c| c[1].parse::<u64>().ok())
            .ok_or(Error::Protocol)?;
        let name = first(rx!(r#""@type":"VideoObject","name":"([^"]+)"#), html)
            .map_or_else(|| slug.replace('-', " "), |s| decode(s.trim()));
        self.package(&name);
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://hanime.tv"),
        );
        headers.insert(
            header::REFERER,
            HeaderValue::from_static("https://hanime.tv/"),
        );
        headers.insert(header::ACCEPT, HeaderValue::from_static("application/json"));
        let csrf = self.web.page_with_headers(
            Method::Get,
            &endpoint("https://ct.hanime.tv/csrf-token")?,
            &headers,
        )?;
        let data = json(&csrf.body)?;
        headers.insert(
            "x-csrf-token",
            HeaderValue::from_str(field(&data["csrf_token"])?).map_err(|_| Error::Protocol)?,
        );
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        headers.insert("x-signature-version", HeaderValue::from_static("web2"));
        for (directive, key, link) in [
            ("get_download_links", "download_links", "url"),
            ("htv_player_handshake", "sources", "src"),
        ] {
            let mut obj = json!({"directive":directive,"slug":slug});
            if link == "url" {
                obj["hentai_video_id"] = id.into();
            }
            let response = self.handshake(&mut headers, &mut obj)?;
            if let Some(best) = response[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|v| field(&v[link]).is_ok())
                .max_by_key(|v| v["height"].as_u64())
            {
                let url = field(&best[link])?;
                let label = field(&best["label"])?;
                self.add(url, Some(format!("{name}_{label}.mp4")));
                return Ok(());
            }
        }
        Err(Error::Empty)
    }
    fn handshake(&mut self, headers: &mut HeaderMap, obj: &mut Value) -> Result<Value, Error> {
        self.web.check()?;
        let now = chrono::Utc::now().timestamp();
        obj["timestamp_unix"] = now.into();
        let signature = Sha256::digest(format!("{now},Xkdi29,https://hanime.tv,mn2,{now}"));
        headers.insert("x-time", HeaderValue::from(now));
        headers.insert(
            "x-signature",
            HeaderValue::from_str(&format!("{:x}", bytes::Bytes::copy_from_slice(&signature)))
                .map_err(|_| Error::Protocol)?,
        );
        let url = endpoint("https://auth.hanime.tv/api/v11/handshake")?;
        let cookie = self.web.cookies().header_for(&url);
        let response = self
            .web
            .api
            .post(
                &url,
                headers,
                json!({"token":encode(obj)?}).to_string(),
                cookie,
            )
            .map_err(|_| Error::Network)?;
        match response.status().as_u16() {
            200 => (),
            401 => return Err(Error::AccountRequired),
            403 => return Err(Error::Restricted),
            404 => return Err(Error::NotFound),
            429 => return Err(Error::RateLimited(None)),
            _ => return Err(Error::Protocol),
        }
        if obj["directive"] == "htv_player_handshake" {
            return token(
                response
                    .headers()
                    .get("x-token")
                    .and_then(|v| v.to_str().ok())
                    .ok_or(Error::Protocol)?,
            );
        }
        let data = json(&crate::hostweb::read_text(response)?)?;
        data["token"].as_str().map_or(Ok(Value::Null), token)
    }
}
