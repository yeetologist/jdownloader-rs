use crate::direct::{Inbox, InboxError};
use reqwest::Url;
use std::{collections::HashSet, fmt};
use turso::{Connection, transaction::TransactionBehavior};

const MAX_SPEC_BYTES: usize = 8192;
const MAX_IDS: usize = 65_536;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidSpec,
    UnknownLink,
    LimitExceeded,
    Inbox(InboxError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSpec => f.write_str("invalid inbox selection"),
            Self::UnknownLink => f.write_str("unknown inbox position"),
            Self::LimitExceeded => f.write_str("inbox selection limit exceeded"),
            Self::Inbox(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<turso::Error> for Error {
    fn from(error: turso::Error) -> Self {
        Self::Inbox(error.into())
    }
}

pub fn select(urls: &[Url], spec: &str) -> Result<Vec<u64>, Error> {
    if spec.len() > MAX_SPEC_BYTES {
        return Err(Error::LimitExceeded);
    }
    let spec = spec.trim();
    if spec == "all" {
        return matching(urls, |_| true);
    }
    if let Some(host) = spec.strip_prefix("host:") {
        if host.is_empty()
            || host.contains(['/', '?', '#', '@'])
            || host.contains(char::is_whitespace)
        {
            return Err(Error::InvalidSpec);
        }
        return matching(urls, |url| {
            url.host_str()
                .is_some_and(|name| name.eq_ignore_ascii_case(host))
        });
    }
    if let Some(text) = spec.strip_prefix("text:") {
        if text.is_empty() {
            return Err(Error::InvalidSpec);
        }
        let pattern = text.to_ascii_lowercase();
        return matching(urls, |url| {
            url.as_str().to_ascii_lowercase().contains(&pattern)
        });
    }
    positions(urls.len(), spec)
}

fn matching(urls: &[Url], matches: impl Fn(&Url) -> bool) -> Result<Vec<u64>, Error> {
    let mut ids = Vec::new();
    for (id, url) in (1..).zip(urls) {
        if matches(url) {
            if ids.len() == MAX_IDS {
                return Err(Error::LimitExceeded);
            }
            ids.push(id);
        }
    }
    Ok(ids)
}

fn position(raw: &str, len: usize) -> Result<usize, Error> {
    let raw = raw.trim();
    if !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Error::InvalidSpec);
    }
    let id = raw.parse().map_err(|_| Error::InvalidSpec)?;
    if !(1..=len).contains(&id) {
        return Err(Error::UnknownLink);
    }
    Ok(id)
}

fn positions(len: usize, spec: &str) -> Result<Vec<u64>, Error> {
    let mut remaining = MAX_IDS;
    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    for part in spec.split(',') {
        let (first, last) = if let Some((a, b)) = part.split_once('-') {
            (position(a, len)?, position(b, len)?)
        } else {
            let id = position(part, len)?;
            (id, id)
        };
        if first > last {
            return Err(Error::InvalidSpec);
        }
        remaining = remaining
            .checked_sub(last - first + 1)
            .ok_or(Error::LimitExceeded)?;
        for id in first..=last {
            if seen.insert(id) {
                ids.push(id as u64);
            }
        }
    }
    Ok(ids)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Host,
    Url,
}

pub fn sort(urls: &[Url], ids: &mut [u64], by: Sort) -> Result<(), Error> {
    if ids.len() > MAX_IDS {
        return Err(Error::LimitExceeded);
    }
    let link = |id: &u64| urls.get(usize::try_from(id.checked_sub(1)?).ok()?);
    if ids.iter().any(|id| link(id).is_none()) {
        return Err(Error::UnknownLink);
    }
    ids.sort_by_key(|id| match by {
        Sort::Host => link(id).and_then(Url::host_str),
        Sort::Url => link(id).map(Url::as_str),
    });
    Ok(())
}

pub async fn remove(inbox: &Inbox, ids: &[u64]) -> Result<(), Error> {
    if ids.len() > MAX_IDS {
        return Err(Error::LimitExceeded);
    }
    if ids.is_empty() {
        return Ok(());
    }
    if ids.contains(&0) {
        return Err(Error::UnknownLink);
    }
    let mut positions = ids.to_vec();
    positions.sort_unstable();
    positions.dedup();
    let mut conn = inbox.connect().await.map_err(Error::Inbox)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .await?;
    if let Err(error) = remove_positions(&tx, &positions).await {
        tx.finish().await?;
        return Err(error);
    }
    tx.commit().await?;
    Ok(())
}

async fn remove_positions(conn: &Connection, positions: &[u64]) -> Result<(), Error> {
    let mut rows = conn
        .query("SELECT id FROM inbox_links ORDER BY id", ())
        .await?;
    let mut keys = Vec::with_capacity(positions.len());
    let mut index = 0;
    for &position in positions {
        loop {
            let row = rows.next().await?.ok_or(Error::UnknownLink)?;
            index += 1;
            if index == position {
                keys.push(row.get::<i64>(0)?);
                break;
            }
        }
    }
    drop(rows);
    let mut delete = conn.prepare("DELETE FROM inbox_links WHERE id = ?").await?;
    let mut folder = conn
        .prepare("DELETE FROM inbox_folders WHERE link = ?")
        .await?;
    for key in keys {
        if delete.execute([key]).await? != 1 {
            return Err(Error::UnknownLink);
        }
        folder.execute([key]).await?;
    }
    Ok(())
}
