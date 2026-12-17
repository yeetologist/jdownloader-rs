use super::{
    identify::{
        canonicalize_url, classify_relationship, hashes_conflict, sizes_conflict,
        validate_manual_group,
    },
    model::{
        CandidateState, EquivalenceReason, Error, FailureKind, Group, GroupId, GroupingOrigin,
        Member, MirrorHistoryEntry, Relationship, SourceIdentity,
    },
    store_ops::{
        GROUPS_TABLE, HISTORY_GROUP_IDX, HISTORY_TABLE, MEMBERS_GROUP_IDX, MEMBERS_TABLE,
        encode_state, from_i64_u64, list_history, load_members, local_name, normalize_output,
        parse_group, parse_member, record_history, to_i64_u64,
    },
};
use crate::checkpoint::JobId;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use turso::{Builder, Connection, Database, transaction::TransactionBehavior};

const SCHEMA_VERSION: i64 = 1;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Registration {
    pub job: Option<JobId>,
    pub target_output: PathBuf,
    pub source: SourceIdentity,
    pub user_priority: i32,
    pub manual_group: Option<GroupId>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecoveryReport {
    pub completed_groups: Vec<(GroupId, JobId)>,
    pub requeued_jobs: Vec<(GroupId, JobId)>,
}

#[derive(Clone)]
pub struct MirrorStore(Database);

impl MirrorStore {
    pub async fn open(path: &Path) -> Result<Self, Error> {
        let name = local_name(path)?;
        let store = Self(Builder::new_local(&name).build().await?);
        store.write(initialize).await?;
        Ok(store)
    }

    fn connect(&self) -> Result<Connection, Error> {
        let conn = self.0.connect()?;
        conn.busy_timeout(Duration::from_secs(2))?;
        Ok(conn)
    }

    async fn write<T>(
        &self,
        apply: impl AsyncFnOnce(&Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut conn = self.connect()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        match apply(&tx).await {
            Ok(value) => {
                tx.commit().await?;
                Ok(value)
            }
            Err(error) => {
                tx.finish().await?;
                Err(error)
            }
        }
    }

    pub async fn register(&self, req: &Registration, now: u64) -> Result<(GroupId, JobId), Error> {
        if req.source.provider_flagged {
            return Err(Error::ProviderFlagged);
        }
        let (canonical_url, host) = canonicalize_url(&req.source.url)?;
        let output = normalize_output(&req.target_output)?;
        self.write(async |conn| {
            let job = resolve_job_id(conn, req.job).await?;
            if let Some(group_id) = req.manual_group {
                let group = fetch_group(conn, group_id)
                    .await?
                    .ok_or(Error::GroupNotFound)?;
                if group.winner.is_some() {
                    return Err(Error::AlreadyCompleted);
                }
                for existing in &group.members {
                    validate_manual_group(&member_identity(existing), &req.source)?;
                }
                insert_member(conn, group_id, job, req, &canonical_url, &host).await?;
                backfill_group_metadata(conn, &group, &req.source).await?;
                record_history(
                    conn,
                    group_id,
                    job,
                    "grouped_manual",
                    Some(&req.source.url),
                    now,
                )
                .await?;
                return Ok((group_id, job));
            }
            if let Some((group_id, reason)) = find_auto_group(conn, &output, &req.source).await? {
                let group = fetch_group(conn, group_id)
                    .await?
                    .ok_or(Error::GroupNotFound)?;
                if group.winner.is_some() {
                    return Err(Error::AlreadyCompleted);
                }
                insert_member(conn, group_id, job, req, &canonical_url, &host).await?;
                backfill_group_metadata(conn, &group, &req.source).await?;
                record_history(
                    conn,
                    group_id,
                    job,
                    "registered",
                    Some(reason.as_str()),
                    now,
                )
                .await?;
                return Ok((group_id, job));
            }
            let reason = if req.source.provider_mirror_id.is_some() {
                EquivalenceReason::ProviderMirrorId
            } else if req
                .source
                .hash
                .as_ref()
                .is_some_and(|h| h.kind.is_cryptographic())
            {
                EquivalenceReason::VerifiedDigest
            } else {
                EquivalenceReason::Manual
            };
            let group_id = create_group(
                conn,
                &output,
                GroupingOrigin::Automatic,
                reason,
                &req.source,
            )
            .await?;
            insert_member(conn, group_id, job, req, &canonical_url, &host).await?;
            record_history(conn, group_id, job, "registered", Some("new_group"), now).await?;
            Ok((group_id, job))
        })
        .await
    }

    pub async fn group_manual(
        &self,
        target_group: GroupId,
        member_job: JobId,
        now: u64,
    ) -> Result<(), Error> {
        self.write(async |conn| {
            let group = fetch_group(conn, target_group)
                .await?
                .ok_or(Error::GroupNotFound)?;
            if group.winner.is_some() {
                return Err(Error::AlreadyCompleted);
            }
            let member = fetch_member(conn, member_job)
                .await?
                .ok_or(Error::MemberNotFound)?;
            if member.group == target_group {
                return Ok(());
            }
            if matches!(
                member.state,
                CandidateState::Active | CandidateState::Completed
            ) {
                return Err(Error::AlreadyActive);
            }
            let incoming = member_identity(&member);
            for existing in &group.members {
                validate_manual_group(&member_identity(existing), &incoming)?;
            }
            let old_group = member.group;
            conn.execute(
                "UPDATE mirror_members SET group_id = ?, preferred = 0 WHERE job = ?",
                (to_i64_u64(target_group.0)?, to_i64_u64(member_job.0)?),
            )
            .await?;
            conn.execute(
                "UPDATE mirror_groups SET origin = 'manual' WHERE id = ?",
                [to_i64_u64(target_group.0)?],
            )
            .await?;
            backfill_group_metadata(conn, &group, &incoming).await?;
            prune_empty_group(conn, old_group).await?;
            record_history(
                conn,
                target_group,
                member_job,
                "grouped_manual",
                Some(&format!("from_group={}", old_group.0)),
                now,
            )
            .await?;
            Ok(())
        })
        .await
    }

    pub async fn ungroup(&self, job: JobId, new_output: &Path, now: u64) -> Result<GroupId, Error> {
        let output = normalize_output(new_output)?;
        self.write(async |conn| {
            let member = fetch_member(conn, job)
                .await?
                .ok_or(Error::MemberNotFound)?;
            if matches!(member.state, CandidateState::Active) {
                return Err(Error::AlreadyActive);
            }
            let old_group = member.group;
            let identity = member_identity(&member);
            let new_group = create_group(
                conn,
                &output,
                GroupingOrigin::Manual,
                EquivalenceReason::Manual,
                &identity,
            )
            .await?;
            conn.execute(
                "UPDATE mirror_members SET group_id = ?, preferred = 0, \
                 state = CASE WHEN state = 'mirror_loading' THEN 'queued' ELSE state END, \
                 active_ref = CASE WHEN state = 'mirror_loading' THEN NULL ELSE active_ref END \
                 WHERE job = ?",
                (to_i64_u64(new_group.0)?, to_i64_u64(job.0)?),
            )
            .await?;
            prune_empty_group(conn, old_group).await?;
            record_history(
                conn,
                new_group,
                job,
                "ungrouped",
                Some(&format!("from_group={}", old_group.0)),
                now,
            )
            .await?;
            Ok(new_group)
        })
        .await
    }

    pub async fn set_preferred(
        &self,
        group_id: GroupId,
        job: JobId,
        now: u64,
    ) -> Result<(), Error> {
        self.write(async |conn| {
            let member = fetch_member(conn, job)
                .await?
                .ok_or(Error::MemberNotFound)?;
            if member.group != group_id {
                return Err(Error::MemberNotFound);
            }
            conn.execute(
                "UPDATE mirror_members SET preferred = 0 WHERE group_id = ?",
                [to_i64_u64(group_id.0)?],
            )
            .await?;
            conn.execute(
                "UPDATE mirror_members SET preferred = 1 WHERE job = ?",
                [to_i64_u64(job.0)?],
            )
            .await?;
            record_history(conn, group_id, job, "preferred", None, now).await?;
            Ok(())
        })
        .await
    }

    pub async fn set_priority(&self, job: JobId, priority: i32, now: u64) -> Result<(), Error> {
        self.write(async |conn| {
            let member = fetch_member(conn, job)
                .await?
                .ok_or(Error::MemberNotFound)?;
            conn.execute(
                "UPDATE mirror_members SET user_priority = ? WHERE job = ?",
                (i64::from(priority), to_i64_u64(job.0)?),
            )
            .await?;
            record_history(
                conn,
                member.group,
                job,
                "priority",
                Some(&priority.to_string()),
                now,
            )
            .await?;
            Ok(())
        })
        .await
    }

    pub async fn set_member_control(
        &self,
        job: JobId,
        target: CandidateState,
        now: u64,
    ) -> Result<(), Error> {
        if !matches!(
            target,
            CandidateState::Paused | CandidateState::Cancelled | CandidateState::Queued
        ) {
            return Err(Error::Corrupt);
        }
        self.write(async |conn| {
            let member = fetch_member(conn, job)
                .await?
                .ok_or(Error::MemberNotFound)?;
            if member.provider_flagged && matches!(target, CandidateState::Queued) {
                return Err(Error::ProviderFlagged);
            }
            if matches!(
                member.state,
                CandidateState::Completed | CandidateState::FinishedMirror { .. }
            ) {
                return Err(Error::AlreadyCompleted);
            }
            let (label, active_ref, cooldown, err) = encode_state(&target);
            conn.execute(
                "UPDATE mirror_members SET state = ?, active_ref = ?, cooldown_until = ?, \
                 last_error = ? WHERE job = ?",
                (label, active_ref, cooldown, err, to_i64_u64(job.0)?),
            )
            .await?;
            record_history(conn, member.group, job, label, None, now).await?;
            Ok(())
        })
        .await
    }

    pub async fn claim_next_for_group(
        &self,
        group_id: GroupId,
        now: u64,
    ) -> Result<Option<Member>, Error> {
        self.write(async |conn| claim_in_tx(conn, group_id, now).await)
            .await
    }

    pub async fn claim_next_ready(&self, now: u64) -> Result<Option<(Group, Member)>, Error> {
        self.write(async |conn| {
            let groups = load_all_groups(conn).await?;
            for group in groups {
                if let Some(member) = claim_in_tx(conn, group.id, now).await? {
                    let refreshed = fetch_group(conn, group.id).await?.ok_or(Error::Corrupt)?;
                    return Ok(Some((refreshed, member)));
                }
            }
            Ok(None)
        })
        .await
    }

    pub async fn complete_active(&self, job: JobId, now: u64) -> Result<Vec<JobId>, Error> {
        self.write(async |conn| {
            let member = fetch_member(conn, job)
                .await?
                .ok_or(Error::MemberNotFound)?;
            if !matches!(member.state, CandidateState::Active) {
                return Err(Error::Corrupt);
            }
            let group_id = member.group;
            let job_i64 = to_i64_u64(job.0)?;
            let group_i64 = to_i64_u64(group_id.0)?;
            conn.execute(
                "UPDATE mirror_groups SET winner = ? WHERE id = ?",
                (job_i64, group_i64),
            )
            .await?;
            conn.execute(
                "UPDATE mirror_members SET state = 'completed', active_ref = NULL, \
                 cooldown_until = NULL, last_error = NULL WHERE job = ?",
                [job_i64],
            )
            .await?;
            record_history(conn, group_id, job, "completed", None, now).await?;
            let siblings = load_members(conn, group_id).await?;
            let mut finished_siblings = Vec::new();
            for sibling in siblings {
                if sibling.job == job {
                    continue;
                }
                if matches!(
                    sibling.state,
                    CandidateState::MirrorLoading { .. }
                        | CandidateState::Queued
                        | CandidateState::Cooldown { .. }
                ) {
                    conn.execute(
                        "UPDATE mirror_members SET state = 'finished_mirror', active_ref = ?, \
                         cooldown_until = NULL WHERE job = ?",
                        (job_i64, to_i64_u64(sibling.job.0)?),
                    )
                    .await?;
                    record_history(
                        conn,
                        group_id,
                        sibling.job,
                        "finished_mirror",
                        Some(&format!("winner={}", job.0)),
                        now,
                    )
                    .await?;
                    finished_siblings.push(sibling.job);
                }
            }
            Ok(finished_siblings)
        })
        .await
    }

    pub async fn fail_active(
        &self,
        job: JobId,
        failure: &FailureKind,
        now: u64,
    ) -> Result<bool, Error> {
        self.write(async |conn| {
            let member = fetch_member(conn, job)
                .await?
                .ok_or(Error::MemberNotFound)?;
            if !matches!(member.state, CandidateState::Active) {
                return Err(Error::Corrupt);
            }
            let next_state = match failure {
                FailureKind::Transient {
                    cooldown_secs,
                    reason,
                } => CandidateState::Cooldown {
                    until_epoch_secs: now.saturating_add(*cooldown_secs),
                    reason: reason.clone(),
                },
                FailureKind::Unavailable { .. } => CandidateState::Unavailable,
                FailureKind::Permanent { reason } => CandidateState::FailedPermanent {
                    reason: reason.clone(),
                },
                FailureKind::IntegrityMismatch { reason } => CandidateState::IntegrityMismatch {
                    reason: reason.clone(),
                },
                FailureKind::UserPaused => CandidateState::Paused,
                FailureKind::UserCancelled => CandidateState::Cancelled,
            };
            let detail = match failure {
                FailureKind::Transient { reason, .. }
                | FailureKind::Unavailable { reason }
                | FailureKind::Permanent { reason }
                | FailureKind::IntegrityMismatch { reason } => Some(reason.as_str()),
                FailureKind::UserPaused | FailureKind::UserCancelled => None,
            };
            let (label, active_ref, cooldown, err) = encode_state(&next_state);
            let stored_err = err.or_else(|| detail.map(ToOwned::to_owned));
            conn.execute(
                "UPDATE mirror_members SET state = ?, active_ref = ?, cooldown_until = ?, \
                 last_error = ? WHERE job = ?",
                (label, active_ref, cooldown, stored_err, to_i64_u64(job.0)?),
            )
            .await?;
            record_history(conn, member.group, job, label, detail, now).await?;
            let user_stopped = matches!(
                failure,
                FailureKind::UserPaused | FailureKind::UserCancelled
            );
            let sibling_target = match failure {
                FailureKind::UserPaused => "paused",
                FailureKind::UserCancelled => "cancelled",
                _ => "queued",
            };
            conn.execute(
                "UPDATE mirror_members SET state = ?, active_ref = NULL \
                 WHERE group_id = ? AND state = 'mirror_loading' AND active_ref = ?",
                (
                    sibling_target,
                    to_i64_u64(member.group.0)?,
                    to_i64_u64(job.0)?,
                ),
            )
            .await?;
            Ok(!user_stopped)
        })
        .await
    }

    pub async fn recover_after_restart<F>(
        &self,
        now: u64,
        verify_output: F,
    ) -> Result<RecoveryReport, Error>
    where
        F: Fn(&Group) -> bool,
    {
        self.write(async |conn| {
            let groups = load_all_groups(conn).await?;
            let mut report = RecoveryReport {
                completed_groups: Vec::new(),
                requeued_jobs: Vec::new(),
            };
            for group in groups {
                let Some(active) = group
                    .members
                    .iter()
                    .find(|m| matches!(m.state, CandidateState::Active))
                else {
                    continue;
                };
                let job_i64 = to_i64_u64(active.job.0)?;
                let group_i64 = to_i64_u64(group.id.0)?;
                if verify_output(&group) {
                    conn.execute(
                        "UPDATE mirror_groups SET winner = ? WHERE id = ?",
                        (job_i64, group_i64),
                    )
                    .await?;
                    conn.execute(
                        "UPDATE mirror_members SET state = 'completed', active_ref = NULL \
                         WHERE job = ?",
                        [job_i64],
                    )
                    .await?;
                    conn.execute(
                        "UPDATE mirror_members SET state = 'finished_mirror', active_ref = ? \
                         WHERE group_id = ? AND job != ? AND state IN ('mirror_loading', 'queued', 'cooldown')",
                        (job_i64, group_i64, job_i64),
                    )
                    .await?;
                    record_history(conn, group.id, active.job, "recovered_completed", None, now)
                        .await?;
                    report.completed_groups.push((group.id, active.job));
                } else {
                    conn.execute(
                        "UPDATE mirror_members SET state = 'queued', active_ref = NULL \
                         WHERE group_id = ? AND (job = ? OR (state = 'mirror_loading' AND active_ref = ?))",
                        (group_i64, job_i64, job_i64),
                    )
                    .await?;
                    record_history(conn, group.id, active.job, "recovered_requeued", None, now)
                        .await?;
                    report.requeued_jobs.push((group.id, active.job));
                }
            }
            Ok(report)
        })
        .await
    }

    pub async fn list_groups(&self) -> Result<Vec<Group>, Error> {
        let conn = self.connect()?;
        load_all_groups(&conn).await
    }

    pub async fn group(&self, id: GroupId) -> Result<Option<Group>, Error> {
        let conn = self.connect()?;
        fetch_group(&conn, id).await
    }

    pub async fn group_for_job(&self, job: JobId) -> Result<Option<Group>, Error> {
        let conn = self.connect()?;
        let Some(member) = fetch_member(&conn, job).await? else {
            return Ok(None);
        };
        fetch_group(&conn, member.group).await
    }

    pub async fn history(&self, group: Option<GroupId>) -> Result<Vec<MirrorHistoryEntry>, Error> {
        let conn = self.connect()?;
        list_history(&conn, group).await
    }
}

async fn initialize(conn: &Connection) -> Result<(), Error> {
    let mut rows = conn.query("PRAGMA user_version", ()).await?;
    let version = rows
        .next()
        .await?
        .ok_or(Error::InvalidSchema)?
        .get::<i64>(0)?;
    match version {
        0 => {
            conn.execute(GROUPS_TABLE, ()).await?;
            conn.execute(MEMBERS_TABLE, ()).await?;
            conn.execute(MEMBERS_GROUP_IDX, ()).await?;
            conn.execute(HISTORY_TABLE, ()).await?;
            conn.execute(HISTORY_GROUP_IDX, ()).await?;
            conn.execute(&format!("PRAGMA user_version = {SCHEMA_VERSION}"), ())
                .await?;
            Ok(())
        }
        SCHEMA_VERSION => Ok(()),
        other => Err(Error::UnsupportedVersion(other)),
    }
}

async fn resolve_job_id(conn: &Connection, requested: Option<JobId>) -> Result<JobId, Error> {
    if let Some(job) = requested {
        if job.0 == 0 {
            return Err(Error::Corrupt);
        }
        if fetch_member(conn, job).await?.is_some() {
            return Err(Error::DuplicateMember);
        }
        return Ok(job);
    }
    let mut rows = conn
        .query("SELECT coalesce(max(job), 0) FROM mirror_members", ())
        .await?;
    let max_id = rows.next().await?.ok_or(Error::Corrupt)?.get::<i64>(0)?;
    let next = from_i64_u64(max_id)?.checked_add(1).ok_or(Error::Corrupt)?;
    Ok(JobId(next))
}

async fn create_group(
    conn: &Connection,
    output: &str,
    origin: GroupingOrigin,
    reason: EquivalenceReason,
    source: &SourceIdentity,
) -> Result<GroupId, Error> {
    let mut rows = conn
        .query("SELECT coalesce(max(id), 0) FROM mirror_groups", ())
        .await?;
    let max_id = rows.next().await?.ok_or(Error::Corrupt)?.get::<i64>(0)?;
    let id = from_i64_u64(max_id)?.checked_add(1).ok_or(Error::Corrupt)?;
    let verified = source.verified_size.map(to_i64_u64).transpose()?;
    let hash_kind = source.hash.as_ref().map(|h| h.kind.as_str().to_owned());
    let hash_hex = source.hash.as_ref().map(|h| h.hex.clone());
    conn.execute(
        "INSERT INTO mirror_groups (id, target_output, origin, reason, package, verified_size, \
         hash_kind, hash_hex, provider_mirror_id, winner) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, NULL)",
        (
            to_i64_u64(id)?,
            output,
            origin.as_str(),
            reason.as_str(),
            source.package.as_deref(),
            verified,
            hash_kind.as_deref(),
            hash_hex.as_deref(),
            source.provider_mirror_id.as_deref(),
        ),
    )
    .await?;
    Ok(GroupId(id))
}

async fn insert_member(
    conn: &Connection,
    group_id: GroupId,
    job: JobId,
    req: &Registration,
    canonical_url: &str,
    host: &str,
) -> Result<(), Error> {
    let verified = req.source.verified_size.map(to_i64_u64).transpose()?;
    let hash_kind = req.source.hash.as_ref().map(|h| h.kind.as_str().to_owned());
    let hash_hex = req.source.hash.as_ref().map(|h| h.hex.clone());
    conn.execute(
        "INSERT INTO mirror_members (job, group_id, url, canonical_url, host, package, filename, \
         verified_size, hash_kind, hash_hex, provider_mirror_id, provider_flagged, user_priority, \
         preferred, state, active_ref, cooldown_until, attempts, last_error) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, 'queued', NULL, NULL, 0, NULL)",
        (
            to_i64_u64(job.0)?,
            to_i64_u64(group_id.0)?,
            req.source.url.as_str(),
            canonical_url,
            host,
            req.source.package.as_deref(),
            req.source.filename.as_str(),
            verified,
            hash_kind.as_deref(),
            hash_hex.as_deref(),
            req.source.provider_mirror_id.as_deref(),
            i64::from(req.source.provider_flagged),
            i64::from(req.user_priority),
        ),
    )
    .await?;
    Ok(())
}

async fn backfill_group_metadata(
    conn: &Connection,
    group: &Group,
    source: &SourceIdentity,
) -> Result<(), Error> {
    if group.verified_size.is_none()
        && let Some(size) = source.verified_size
    {
        conn.execute(
            "UPDATE mirror_groups SET verified_size = ? WHERE id = ?",
            (to_i64_u64(size)?, to_i64_u64(group.id.0)?),
        )
        .await?;
    }
    if group.hash.is_none()
        && let Some(hash) = &source.hash
    {
        conn.execute(
            "UPDATE mirror_groups SET hash_kind = ?, hash_hex = ? WHERE id = ?",
            (
                hash.kind.as_str(),
                hash.hex.as_str(),
                to_i64_u64(group.id.0)?,
            ),
        )
        .await?;
    }
    Ok(())
}

async fn find_auto_group(
    conn: &Connection,
    output: &str,
    source: &SourceIdentity,
) -> Result<Option<(GroupId, EquivalenceReason)>, Error> {
    let groups = load_all_groups(conn).await?;
    if let Some(same_output) = groups
        .iter()
        .find(|g| g.target_output.to_str() == Some(output))
    {
        let mut matched_reason = None;
        for existing in &same_output.members {
            let ident = member_identity(existing);
            if sizes_conflict(ident.verified_size, source.verified_size) {
                return Err(Error::ConflictingSize);
            }
            if hashes_conflict(ident.hash.as_ref(), source.hash.as_ref()) {
                return Err(Error::ConflictingHash);
            }
            match classify_relationship(&ident, source)? {
                (Relationship::UrlAlias, _) => return Err(Error::UrlAliasDuplicate),
                (Relationship::Mirror, Some(reason)) => matched_reason = Some(reason),
                _ => (),
            }
        }
        return match matched_reason {
            Some(reason) => Ok(Some((same_output.id, reason))),
            None => Err(Error::InsufficientIdentity),
        };
    }
    for group in &groups {
        if group.package != source.package || group.winner.is_some() {
            continue;
        }
        let mut matched_reason = None;
        let mut conflict = false;
        for existing in &group.members {
            let ident = member_identity(existing);
            if sizes_conflict(ident.verified_size, source.verified_size)
                || hashes_conflict(ident.hash.as_ref(), source.hash.as_ref())
            {
                conflict = true;
                break;
            }
            match classify_relationship(&ident, source)? {
                (Relationship::UrlAlias, _) => return Err(Error::UrlAliasDuplicate),
                (Relationship::Mirror, Some(reason)) => matched_reason = Some(reason),
                _ => (),
            }
        }
        if !conflict && let Some(reason) = matched_reason {
            return Ok(Some((group.id, reason)));
        }
    }
    Ok(None)
}

async fn claim_in_tx(
    conn: &Connection,
    group_id: GroupId,
    now: u64,
) -> Result<Option<Member>, Error> {
    let Some(group) = fetch_group(conn, group_id).await? else {
        return Err(Error::GroupNotFound);
    };
    if group.winner.is_some() {
        return Ok(None);
    }
    if group
        .members
        .iter()
        .any(|m| matches!(m.state, CandidateState::Active))
    {
        return Ok(None);
    }
    let mut eligible: Vec<&Member> = group
        .members
        .iter()
        .filter(|m| !m.provider_flagged && m.state.is_eligible_at(now))
        .collect();
    eligible.sort_by(|a, b| {
        b.preferred
            .cmp(&a.preferred)
            .then_with(|| b.user_priority.cmp(&a.user_priority))
            .then_with(|| a.attempts.cmp(&b.attempts))
            .then_with(|| a.job.0.cmp(&b.job.0))
    });
    let Some(chosen) = eligible.first().copied() else {
        return Ok(None);
    };
    let chosen_i64 = to_i64_u64(chosen.job.0)?;
    let group_i64 = to_i64_u64(group_id.0)?;
    conn.execute(
        "UPDATE mirror_members SET state = 'active', active_ref = NULL, cooldown_until = NULL, \
         attempts = attempts + 1 WHERE job = ?",
        [chosen_i64],
    )
    .await?;
    conn.execute(
        "UPDATE mirror_members SET state = 'mirror_loading', active_ref = ? \
         WHERE group_id = ? AND job != ? AND state IN ('queued', 'cooldown') \
         AND (cooldown_until IS NULL OR cooldown_until <= ?)",
        (chosen_i64, group_i64, chosen_i64, to_i64_u64(now)?),
    )
    .await?;
    record_history(
        conn,
        group_id,
        chosen.job,
        "dispatched",
        Some(&chosen.url),
        now,
    )
    .await?;
    fetch_member(conn, chosen.job).await
}

async fn prune_empty_group(conn: &Connection, group_id: GroupId) -> Result<(), Error> {
    let members = load_members(conn, group_id).await?;
    if members.is_empty() {
        conn.execute(
            "DELETE FROM mirror_groups WHERE id = ?",
            [to_i64_u64(group_id.0)?],
        )
        .await?;
    }
    Ok(())
}

async fn fetch_group(conn: &Connection, id: GroupId) -> Result<Option<Group>, Error> {
    let mut rows = conn
        .query(
            "SELECT id, target_output, origin, reason, package, verified_size, hash_kind, \
             hash_hex, provider_mirror_id, winner FROM mirror_groups WHERE id = ?",
            [to_i64_u64(id.0)?],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    Ok(Some(parse_group(conn, &row).await?))
}

async fn load_all_groups(conn: &Connection) -> Result<Vec<Group>, Error> {
    let mut rows = conn
        .query(
            "SELECT id, target_output, origin, reason, package, verified_size, hash_kind, \
             hash_hex, provider_mirror_id, winner FROM mirror_groups ORDER BY id",
            (),
        )
        .await?;
    let mut groups = Vec::new();
    while let Some(row) = rows.next().await? {
        groups.push(parse_group(conn, &row).await?);
    }
    Ok(groups)
}

async fn fetch_member(conn: &Connection, job: JobId) -> Result<Option<Member>, Error> {
    let mut rows = conn
        .query(
            "SELECT job, group_id, url, canonical_url, host, package, filename, verified_size, \
             hash_kind, hash_hex, provider_mirror_id, provider_flagged, user_priority, preferred, \
             state, active_ref, cooldown_until, attempts, last_error \
             FROM mirror_members WHERE job = ?",
            [to_i64_u64(job.0)?],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    Ok(Some(parse_member(&row)?))
}

fn member_identity(member: &Member) -> SourceIdentity {
    SourceIdentity {
        url: member.url.clone(),
        package: member.package.clone(),
        filename: member.filename.clone(),
        verified_size: member.verified_size,
        unverified_size: None,
        hash: member.hash.clone(),
        provider_mirror_id: member.provider_mirror_id.clone(),
        provider_flagged: member.provider_flagged,
    }
}
