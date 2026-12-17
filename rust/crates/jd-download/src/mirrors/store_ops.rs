use super::model::{
    CandidateState, EquivalenceReason, Error, Group, GroupId, GroupingOrigin, HashKind, Member,
    MirrorHash, MirrorHistoryEntry,
};
use crate::checkpoint::JobId;
use std::path::{Component, Path, PathBuf};
use turso::{Connection, Row, Value};

pub(super) const GROUPS_TABLE: &str = "CREATE TABLE mirror_groups (\
    id INTEGER PRIMARY KEY CHECK (id > 0), \
    target_output TEXT NOT NULL UNIQUE, \
    origin TEXT NOT NULL, \
    reason TEXT NOT NULL, \
    package TEXT, \
    verified_size INTEGER CHECK (verified_size IS NULL OR verified_size >= 0), \
    hash_kind TEXT, \
    hash_hex TEXT, \
    provider_mirror_id TEXT, \
    winner INTEGER CHECK (winner IS NULL OR winner > 0)\
) STRICT";

pub(super) const MEMBERS_TABLE: &str = "CREATE TABLE mirror_members (\
    job INTEGER PRIMARY KEY CHECK (job > 0), \
    group_id INTEGER NOT NULL CHECK (group_id > 0), \
    url TEXT NOT NULL, \
    canonical_url TEXT NOT NULL, \
    host TEXT NOT NULL, \
    package TEXT, \
    filename TEXT NOT NULL, \
    verified_size INTEGER CHECK (verified_size IS NULL OR verified_size >= 0), \
    hash_kind TEXT, \
    hash_hex TEXT, \
    provider_mirror_id TEXT, \
    provider_flagged INTEGER NOT NULL CHECK (provider_flagged IN (0, 1)), \
    user_priority INTEGER NOT NULL CHECK (user_priority BETWEEN -2147483648 AND 2147483647), \
    preferred INTEGER NOT NULL CHECK (preferred IN (0, 1)), \
    state TEXT NOT NULL, \
    active_ref INTEGER, \
    cooldown_until INTEGER, \
    attempts INTEGER NOT NULL CHECK (attempts >= 0), \
    last_error TEXT, \
    UNIQUE(group_id, canonical_url)\
) STRICT";

pub(super) const MEMBERS_GROUP_IDX: &str =
    "CREATE INDEX mirror_members_group ON mirror_members (group_id)";

pub(super) const HISTORY_TABLE: &str = "CREATE TABLE mirror_history (\
    sequence INTEGER PRIMARY KEY, \
    group_id INTEGER NOT NULL CHECK (group_id > 0), \
    job INTEGER NOT NULL CHECK (job > 0), \
    event TEXT NOT NULL, \
    detail TEXT, \
    recorded_at INTEGER NOT NULL CHECK (recorded_at >= 0)\
) STRICT";

pub(super) const HISTORY_GROUP_IDX: &str =
    "CREATE INDEX mirror_history_group ON mirror_history (group_id, sequence)";

pub(super) fn local_name(path: &Path) -> Result<String, Error> {
    let raw = path.to_str().ok_or(Error::InvalidPath)?;
    if raw.is_empty() || raw == ":memory:" || raw.starts_with("file:") || raw.contains('?') {
        return Err(Error::InvalidPath);
    }
    if path.exists() && !path.symlink_metadata()?.is_file() {
        return Err(Error::InvalidPath);
    }
    Ok(raw.to_owned())
}

pub(super) fn normalize_output(path: &Path) -> Result<String, Error> {
    if !path.is_absolute() || path.file_name().is_none() {
        return Err(Error::InvalidOutput);
    }
    if path
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err(Error::InvalidOutput);
    }
    let text = path.to_str().ok_or(Error::InvalidOutput)?;
    if text.is_empty() {
        return Err(Error::InvalidOutput);
    }
    Ok(text.to_owned())
}

pub(super) fn to_i64_u64(value: u64) -> Result<i64, Error> {
    i64::try_from(value).map_err(|_| Error::Corrupt)
}

pub(super) fn from_i64_u64(value: i64) -> Result<u64, Error> {
    u64::try_from(value).map_err(|_| Error::Corrupt)
}

pub(super) fn opt_text(row: &Row, idx: usize) -> Result<Option<String>, Error> {
    match row.get_value(idx)? {
        Value::Null => Ok(None),
        Value::Text(s) => Ok(Some(s)),
        _ => Err(Error::Corrupt),
    }
}

pub(super) fn opt_i64(row: &Row, idx: usize) -> Result<Option<i64>, Error> {
    match row.get_value(idx)? {
        Value::Null => Ok(None),
        Value::Integer(n) => Ok(Some(n)),
        _ => Err(Error::Corrupt),
    }
}

pub(super) fn parse_hash_cols(
    kind: Option<String>,
    hex: Option<String>,
) -> Result<Option<MirrorHash>, Error> {
    match (kind, hex) {
        (None, None) => Ok(None),
        (Some(k), Some(h)) => Ok(Some(MirrorHash::new(HashKind::parse(&k)?, &h)?)),
        _ => Err(Error::Corrupt),
    }
}

pub(super) fn encode_state(
    state: &CandidateState,
) -> (&'static str, Option<i64>, Option<i64>, Option<String>) {
    match state {
        CandidateState::Queued => ("queued", None, None, None),
        CandidateState::Active => ("active", None, None, None),
        CandidateState::MirrorLoading { active_job } => (
            "mirror_loading",
            i64::try_from(active_job.0).ok(),
            None,
            None,
        ),
        CandidateState::Paused => ("paused", None, None, None),
        CandidateState::Cancelled => ("cancelled", None, None, None),
        CandidateState::Cooldown {
            until_epoch_secs,
            reason,
        } => (
            "cooldown",
            None,
            i64::try_from(*until_epoch_secs).ok(),
            Some(reason.clone()),
        ),
        CandidateState::Unavailable => ("unavailable", None, None, None),
        CandidateState::FailedPermanent { reason } => {
            ("failed_permanent", None, None, Some(reason.clone()))
        }
        CandidateState::IntegrityMismatch { reason } => {
            ("integrity_mismatch", None, None, Some(reason.clone()))
        }
        CandidateState::Completed => ("completed", None, None, None),
        CandidateState::FinishedMirror { winner } => {
            ("finished_mirror", i64::try_from(winner.0).ok(), None, None)
        }
    }
}

pub(super) fn decode_state(
    label: &str,
    active_ref: Option<i64>,
    cooldown_until: Option<i64>,
    last_error: Option<&str>,
) -> Result<CandidateState, Error> {
    match label {
        "queued" => Ok(CandidateState::Queued),
        "active" => Ok(CandidateState::Active),
        "mirror_loading" => Ok(CandidateState::MirrorLoading {
            active_job: JobId(from_i64_u64(active_ref.ok_or(Error::Corrupt)?)?),
        }),
        "paused" => Ok(CandidateState::Paused),
        "cancelled" => Ok(CandidateState::Cancelled),
        "cooldown" => Ok(CandidateState::Cooldown {
            until_epoch_secs: from_i64_u64(cooldown_until.ok_or(Error::Corrupt)?)?,
            reason: last_error.unwrap_or("provider cooldown").to_owned(),
        }),
        "unavailable" => Ok(CandidateState::Unavailable),
        "failed_permanent" => Ok(CandidateState::FailedPermanent {
            reason: last_error.unwrap_or("permanent failure").to_owned(),
        }),
        "integrity_mismatch" => Ok(CandidateState::IntegrityMismatch {
            reason: last_error.unwrap_or("integrity mismatch").to_owned(),
        }),
        "completed" => Ok(CandidateState::Completed),
        "finished_mirror" => Ok(CandidateState::FinishedMirror {
            winner: JobId(from_i64_u64(active_ref.ok_or(Error::Corrupt)?)?),
        }),
        _ => Err(Error::Corrupt),
    }
}

pub(super) fn parse_member(row: &Row) -> Result<Member, Error> {
    let job = JobId(from_i64_u64(row.get::<i64>(0)?)?);
    let group = GroupId(from_i64_u64(row.get::<i64>(1)?)?);
    let url = row.get::<String>(2)?;
    let canonical_url = row.get::<String>(3)?;
    let host = row.get::<String>(4)?;
    let package = opt_text(row, 5)?;
    let filename = row.get::<String>(6)?;
    let verified_size = opt_i64(row, 7)?.map(from_i64_u64).transpose()?;
    let hash = parse_hash_cols(opt_text(row, 8)?, opt_text(row, 9)?)?;
    let provider_mirror_id = opt_text(row, 10)?;
    let provider_flagged = row.get::<i64>(11)? != 0;
    let user_priority = i32::try_from(row.get::<i64>(12)?).map_err(|_| Error::Corrupt)?;
    let preferred = row.get::<i64>(13)? != 0;
    let state_label = row.get::<String>(14)?;
    let active_ref = opt_i64(row, 15)?;
    let cooldown_until = opt_i64(row, 16)?;
    let attempts = u32::try_from(row.get::<i64>(17)?).map_err(|_| Error::Corrupt)?;
    let last_error = opt_text(row, 18)?;
    let state = decode_state(
        &state_label,
        active_ref,
        cooldown_until,
        last_error.as_deref(),
    )?;
    Ok(Member {
        job,
        group,
        url,
        canonical_url,
        host,
        package,
        filename,
        verified_size,
        hash,
        provider_mirror_id,
        provider_flagged,
        user_priority,
        preferred,
        state,
        attempts,
        last_error,
    })
}

pub(super) async fn load_members(
    conn: &Connection,
    group_id: GroupId,
) -> Result<Vec<Member>, Error> {
    let mut rows = conn
        .query(
            "SELECT job, group_id, url, canonical_url, host, package, filename, verified_size, \
             hash_kind, hash_hex, provider_mirror_id, provider_flagged, user_priority, preferred, \
             state, active_ref, cooldown_until, attempts, last_error \
             FROM mirror_members WHERE group_id = ? ORDER BY job",
            [to_i64_u64(group_id.0)?],
        )
        .await?;
    let mut members = Vec::new();
    while let Some(row) = rows.next().await? {
        members.push(parse_member(&row)?);
    }
    Ok(members)
}

pub(super) async fn parse_group(conn: &Connection, row: &Row) -> Result<Group, Error> {
    let id = GroupId(from_i64_u64(row.get::<i64>(0)?)?);
    let target_output = PathBuf::from(row.get::<String>(1)?);
    let origin = GroupingOrigin::parse(&row.get::<String>(2)?)?;
    let reason = EquivalenceReason::parse(&row.get::<String>(3)?)?;
    let package = opt_text(row, 4)?;
    let verified_size = opt_i64(row, 5)?.map(from_i64_u64).transpose()?;
    let hash = parse_hash_cols(opt_text(row, 6)?, opt_text(row, 7)?)?;
    let provider_mirror_id = opt_text(row, 8)?;
    let winner = opt_i64(row, 9)?.map(from_i64_u64).transpose()?.map(JobId);
    let members = load_members(conn, id).await?;
    Ok(Group {
        id,
        target_output,
        origin,
        reason,
        package,
        verified_size,
        hash,
        provider_mirror_id,
        winner,
        members,
    })
}

pub(super) async fn record_history(
    conn: &Connection,
    group_id: GroupId,
    job: JobId,
    event: &str,
    detail: Option<&str>,
    recorded_at: u64,
) -> Result<(), Error> {
    conn.execute(
        "INSERT INTO mirror_history (group_id, job, event, detail, recorded_at) \
         VALUES (?, ?, ?, ?, ?)",
        (
            to_i64_u64(group_id.0)?,
            to_i64_u64(job.0)?,
            event,
            detail,
            to_i64_u64(recorded_at)?,
        ),
    )
    .await?;
    Ok(())
}

pub(super) async fn list_history(
    conn: &Connection,
    group: Option<GroupId>,
) -> Result<Vec<MirrorHistoryEntry>, Error> {
    let mut rows = match group {
        Some(id) => {
            conn.query(
                "SELECT sequence, group_id, job, event, detail, recorded_at \
                 FROM mirror_history WHERE group_id = ? ORDER BY sequence",
                [to_i64_u64(id.0)?],
            )
            .await?
        }
        None => {
            conn.query(
                "SELECT sequence, group_id, job, event, detail, recorded_at \
                 FROM mirror_history ORDER BY sequence",
                (),
            )
            .await?
        }
    };
    let mut entries = Vec::new();
    while let Some(row) = rows.next().await? {
        entries.push(MirrorHistoryEntry {
            sequence: from_i64_u64(row.get::<i64>(0)?)?,
            group: GroupId(from_i64_u64(row.get::<i64>(1)?)?),
            job: JobId(from_i64_u64(row.get::<i64>(2)?)?),
            event: row.get::<String>(3)?,
            detail: opt_text(&row, 4)?,
            recorded_at: from_i64_u64(row.get::<i64>(5)?)?,
        });
    }
    Ok(entries)
}
