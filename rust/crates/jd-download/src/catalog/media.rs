use super::{Connection, Error, JobId, Result, Row, Value, job_id};
use reqwest::Url;

pub(super) const TABLE: &str = "CREATE TABLE catalog_media (job INTEGER PRIMARY KEY CHECK (job > 0), \
    extractor TEXT NOT NULL, media_id TEXT NOT NULL, public_url TEXT NOT NULL, \
    title TEXT NOT NULL, duration_secs INTEGER, variant_key TEXT NOT NULL, \
    playlist_id TEXT, playlist_index INTEGER, preferences_json TEXT NOT NULL) STRICT";
pub(super) const DEDUP_INDEX: &str =
    "CREATE UNIQUE INDEX catalog_media_dedup ON catalog_media (extractor, media_id, variant_key)";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaJobSpec {
    pub extractor: String,
    pub media_id: String,
    pub public_url: String,
    pub title: String,
    pub duration_secs: Option<u64>,
    pub variant_key: String,
    pub playlist_id: Option<String>,
    pub playlist_index: Option<u32>,
    pub preferences_json: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaJobRecord {
    pub job: JobId,
    pub spec: MediaJobSpec,
}

pub(super) async fn migrate(conn: &Connection) -> Result<()> {
    conn.execute(TABLE, ()).await?;
    conn.execute(DEDUP_INDEX, ()).await?;
    conn.execute("PRAGMA user_version = 3", ()).await?;
    Ok(())
}

pub(super) fn validate_media_url(raw: &str) -> Result<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains(['\\', '\0']) || trimmed.chars().any(char::is_control)
    {
        return Err(Error::InvalidUrl);
    }
    let url = Url::parse(trimmed).map_err(|_| Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(Error::InvalidUrl);
    }
    Ok(url)
}

pub(super) fn placeholder_url(public_url: &Url, extractor: &str, media_id: &str) -> Result<String> {
    let host = public_url.host_str().ok_or(Error::InvalidUrl)?;
    let port_part = public_url
        .port()
        .map_or_else(String::new, |p| format!(":{p}"));
    let clean_ext: String = extractor
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(40)
        .collect();
    let clean_id: String = media_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect();
    let ext_part = if clean_ext.is_empty() {
        "media"
    } else {
        &clean_ext
    };
    let id_part = if clean_id.is_empty() {
        "item"
    } else {
        &clean_id
    };
    Ok(format!(
        "{}://{host}{port_part}/jd-media/{ext_part}/{id_part}",
        public_url.scheme()
    ))
}

pub(super) async fn insert(conn: &Connection, id: i64, spec: &MediaJobSpec) -> Result<()> {
    let existing = conn
        .query(
            "SELECT job FROM catalog_media WHERE extractor = ? AND media_id = ? AND variant_key = ?",
            (
                spec.extractor.as_str(),
                spec.media_id.as_str(),
                spec.variant_key.as_str(),
            ),
        )
        .await?
        .next()
        .await?;
    if existing.is_some() {
        return Err(Error::Duplicate);
    }
    let duration = spec
        .duration_secs
        .map(|d| i64::try_from(d).unwrap_or(i64::MAX));
    let pl_index = spec.playlist_index.map(i64::from);
    conn.execute(
        "INSERT INTO catalog_media \
         (job, extractor, media_id, public_url, title, duration_secs, variant_key, playlist_id, playlist_index, preferences_json) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        (
            id,
            spec.extractor.as_str(),
            spec.media_id.as_str(),
            spec.public_url.as_str(),
            spec.title.as_str(),
            duration,
            spec.variant_key.as_str(),
            spec.playlist_id.as_deref(),
            pl_index,
            spec.preferences_json.as_str(),
        ),
    )
    .await?;
    Ok(())
}

pub(super) async fn remove(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM catalog_media WHERE job = ?", [id])
        .await?;
    Ok(())
}

pub(super) async fn list(conn: &Connection) -> Result<Vec<MediaJobRecord>> {
    let mut rows = conn
        .query(
            "SELECT job, extractor, media_id, public_url, title, duration_secs, variant_key, \
             playlist_id, playlist_index, preferences_json FROM catalog_media ORDER BY job",
            (),
        )
        .await?;
    let mut out = Vec::new();
    while let Some(row) = rows.next().await? {
        out.push(decode_media(&row)?);
    }
    Ok(out)
}

pub(super) async fn get(conn: &Connection, id: i64) -> Result<Option<MediaJobRecord>> {
    let mut rows = conn
        .query(
            "SELECT job, extractor, media_id, public_url, title, duration_secs, variant_key, \
             playlist_id, playlist_index, preferences_json FROM catalog_media WHERE job = ?",
            [id],
        )
        .await?;
    match rows.next().await? {
        Some(row) => Ok(Some(decode_media(&row)?)),
        None => Ok(None),
    }
}

fn decode_media(row: &Row) -> Result<MediaJobRecord> {
    let job = job_id(row.get(0)?)?;
    let extractor = row.get::<String>(1)?;
    let media_id = row.get::<String>(2)?;
    let public_url = row.get::<String>(3)?;
    validate_media_url(&public_url)?;
    let title = row.get::<String>(4)?;
    let duration_secs = match row.get_value(5)? {
        Value::Null => None,
        Value::Integer(n) if n >= 0 => Some(n.cast_unsigned()),
        _ => return Err(Error::Corrupt),
    };
    let variant_key = row.get::<String>(6)?;
    let playlist_id = match row.get_value(7)? {
        Value::Null => None,
        Value::Text(s) => Some(s),
        _ => return Err(Error::Corrupt),
    };
    let playlist_index = match row.get_value(8)? {
        Value::Null => None,
        Value::Integer(n) if n >= 0 => u32::try_from(n).ok(),
        _ => return Err(Error::Corrupt),
    };
    let preferences_json = row.get::<String>(9)?;
    Ok(MediaJobRecord {
        job,
        spec: MediaJobSpec {
            extractor,
            media_id,
            public_url,
            title,
            duration_secs,
            variant_key,
            playlist_id,
            playlist_index,
            preferences_json,
        },
    })
}
