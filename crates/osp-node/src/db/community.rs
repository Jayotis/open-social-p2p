//! The community store (ADR 0045 §2.3): every checked community record,
//! records waiting for one they depend on, and the views derived from the
//! records alone.
//!
//! Every record goes through one checking path, whether it came from a peer,
//! the node's own owner or the pending table: its signature (`verify`, the
//! caller's, which also checks the key's revocation), the kind's own rules
//! (checked with the signature), what it depends on, and whether its author
//! may write it, against the community as it stands.
//!
//! Times are passed in, so tests can run 20 minutes in a moment.

use std::collections::VecDeque;

use anyhow::{Context, Result, bail, ensure};
use iroh::EndpointId;
use osp_proto::{
    ObjectId, Payload, SignedObject,
    community::{CommunityBody, CommunityId, CommunityRecord, KindScope},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use tracing::debug;

use super::{COMMUNITY_VIEWS_SCHEMA, Db};
pub use crate::community::Received;

/// Most records waiting on the node, and in one community (ADR 0045,
/// choice 3). When either is full, a new record that would wait is dropped,
/// not an old one, so a burst can't push out records already waiting.
pub(crate) const MAX_PENDING: i64 = 1_000;
pub(crate) const MAX_PENDING_PER_COMMUNITY: i64 = 200;
/// Longest a record waits for what it depends on. One dropped or expired
/// isn't lost: it's offered again on the next sync.
pub(crate) const PENDING_FOR_MS: i64 = 20 * 60 * 1000;

const DELETE: &str = "delete";

/// A stored record's place in its community, as step 4 checks against.
struct Stored {
    community: String,
    kind: String,
    scope: Option<String>,
    actor: String,
}

impl Db {
    /// Runs `obj` through the checking path, as having arrived from `from`
    /// (none for the owner's own) at `now`. `verify` is step 1. If `obj` is
    /// stored, the records waiting only for it go through the same path, and
    /// so on for those.
    ///
    /// A record refused at any step is an error. One let through from the
    /// pending table and then refused is dropped, and only logged: whoever
    /// sent it is long gone.
    pub(crate) fn receive_community(
        &self,
        obj: &SignedObject,
        from: Option<EndpointId>,
        now: i64,
        verify: impl Fn(&SignedObject) -> Result<Payload>,
    ) -> Result<Received> {
        self.expire_community_pending(now)?;
        let received = self.check_and_store(obj, verify(obj)?, from, now, now)?;
        if received != (Received::Stored { woke: 0 }) {
            return Ok(received);
        }
        let mut stored = VecDeque::from([obj.id()]);
        let mut woke = 0;
        while let Some(id) = stored.pop_front() {
            for ready in self.take_ready(&id)? {
                let waiting = ready.obj.id();
                let result = verify(&ready.obj).and_then(|payload| {
                    self.check_and_store(&ready.obj, payload, ready.from, ready.arrived_ms, now)
                });
                match result {
                    Ok(Received::Stored { .. }) => {
                        woke += 1;
                        stored.push_back(waiting);
                    }
                    Ok(other) => {
                        debug!(id = %waiting.fmt_short(), ?other, "a waiting record waits on")
                    }
                    Err(e) => {
                        debug!(id = %waiting.fmt_short(), "a waiting record was refused: {e:#}")
                    }
                }
            }
        }
        Ok(Received::Stored { woke })
    }

    /// Steps 2 to 4 for a record whose signature checked out, then stores
    /// it, or has it wait. `arrived` is when it first came, which is what
    /// the 20 minutes count from.
    fn check_and_store(
        &self,
        obj: &SignedObject,
        payload: Payload,
        from: Option<EndpointId>,
        arrived: i64,
        now: i64,
    ) -> Result<Received> {
        let Payload::Community(record) = payload else {
            bail!("a {} isn't a community record", payload.kind());
        };
        let id = obj.id();
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        if has_record(&tx, &id)? || is_pending(&tx, &id)? {
            return Ok(Received::Had);
        }
        // Step 2: the kind's fields, size and limits were checked with the
        // signature; a kind this build doesn't know can't be parsed. The date
        // is read here, never later than its arrival.
        let published_ms = osp_proto::parse_rfc3339_ms(&record.published)
            .context("a community record's date can't be read")?
            .min(now);
        let community = record.community_of(id);

        // Step 3: what it depends on.
        let mut missing = Vec::new();
        for dependency in record.dependencies() {
            if !has_record(&tx, &dependency)? {
                missing.push(dependency);
            }
        }
        if !missing.is_empty() {
            let waiting: i64 =
                tx.query_row("SELECT COUNT(*) FROM community_pending", [], |r| r.get(0))?;
            let here: i64 = tx.query_row(
                "SELECT COUNT(*) FROM community_pending WHERE community = ?1",
                params![community.to_string()],
                |r| r.get(0),
            )?;
            if waiting >= MAX_PENDING || here >= MAX_PENDING_PER_COMMUNITY {
                return Ok(Received::Dropped);
            }
            tx.execute(
                "INSERT INTO community_pending (id, community, from_node, arrived_ms, signed)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    id.to_string(),
                    community.to_string(),
                    from.map(|f| f.to_string()),
                    arrived,
                    serde_json::to_string(obj)?
                ],
            )?;
            for m in &missing {
                tx.execute(
                    "INSERT INTO community_waits (missing, waiting) VALUES (?1, ?2)",
                    params![m.to_string(), id.to_string()],
                )?;
            }
            tx.commit()?;
            return Ok(Received::Waiting { missing });
        }

        // Step 4: whether its author may write it.
        if !record.body.is_founding() {
            let founding = stored(&tx, &community.founding())?.context("unreachable: checked")?;
            ensure!(
                founding.community == community.to_string(),
                "{} isn't a community's founding record",
                community.fmt_short()
            );
        }
        let target = record.deletes();
        let target_row = match target {
            Some(t) => stored(&tx, &t)?,
            None => None,
        };
        eligible(&tx, &record, &community, target_row.as_ref())?;

        let scope = match record.body.scope() {
            KindScope::Is(scope) => Some(scope.as_str().to_string()),
            KindScope::SameAs(_) => target_row.as_ref().and_then(|t| t.scope.clone()),
        };
        let seq = next_seq(&tx)?;
        tx.execute(
            "INSERT INTO community_records
             (id, seq, community, kind, scope, actor, target, published_ms, received_ms, signed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id.to_string(),
                seq,
                community.to_string(),
                record.body.kind(),
                scope,
                record.actor.to_string(),
                target.map(|t| t.to_string()),
                published_ms,
                arrived,
                serde_json::to_string(obj)?
            ],
        )?;
        // Its author's deletes that came before it now have a scope, and a
        // new `seq` in it, so a peer's cursor there doesn't pass them by.
        // Anyone else's count for nothing, keep none, and are never served.
        if record.deletes().is_none()
            && let Some(scope) = &scope
        {
            let early: Vec<String> = tx
                .prepare(
                    "SELECT id FROM community_records
                     WHERE target = ?1 AND actor = ?2 AND community = ?3 AND scope IS NULL
                     ORDER BY seq",
                )?
                .query_map(
                    params![
                        id.to_string(),
                        record.actor.to_string(),
                        community.to_string()
                    ],
                    |r| r.get(0),
                )?
                .collect::<rusqlite::Result<_>>()?;
            for delete in early {
                let seq = next_seq(&tx)?;
                tx.execute(
                    "UPDATE community_records SET scope = ?1, seq = ?2 WHERE id = ?3",
                    params![scope, seq, delete],
                )?;
            }
        }
        update_views(
            &tx,
            &id,
            &record,
            &community,
            scope.as_deref(),
            published_ms,
            seq,
        )?;
        tx.commit()?;
        Ok(Received::Stored { woke: 0 })
    }

    /// The records that were waiting only for `id`, taken out of the pending
    /// table to be checked again.
    fn take_ready(&self, id: &ObjectId) -> Result<Vec<Ready>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let waiting: Vec<String> = tx
            .prepare("DELETE FROM community_waits WHERE missing = ?1 RETURNING waiting")?
            .query_map(params![id.to_string()], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut ready = Vec::new();
        for w in waiting {
            let still: i64 = tx.query_row(
                "SELECT COUNT(*) FROM community_waits WHERE waiting = ?1",
                params![w],
                |r| r.get(0),
            )?;
            if still > 0 {
                continue;
            }
            let row: Option<(Option<String>, i64, String)> = tx
                .query_row(
                    "DELETE FROM community_pending WHERE id = ?1
                     RETURNING from_node, arrived_ms, signed",
                    params![w],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            if let Some((from, arrived_ms, signed)) = row {
                ready.push(Ready {
                    obj: serde_json::from_str(&signed).context("corrupt pending record")?,
                    from: from.map(|f| f.parse()).transpose()?,
                    arrived_ms,
                });
            }
        }
        tx.commit()?;
        Ok(ready)
    }

    /// Drops records that have waited 20 minutes. The periodic check calls
    /// this, and so does each record's arrival.
    pub(crate) fn expire_community_pending(&self, now: i64) -> Result<usize> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let expired = tx.execute(
            "DELETE FROM community_pending WHERE arrived_ms <= ?1",
            params![now - PENDING_FOR_MS],
        )?;
        if expired > 0 {
            tx.execute(
                "DELETE FROM community_waits
                 WHERE waiting NOT IN (SELECT id FROM community_pending)",
                [],
            )?;
        }
        tx.commit()?;
        Ok(expired)
    }

    /// A stored record, as it was signed.
    pub(crate) fn community_record(&self, id: &ObjectId) -> Result<Option<SignedObject>> {
        let json: Option<String> = self
            .conn()
            .query_row(
                "SELECT signed FROM community_records WHERE id = ?1",
                params![id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        json.map(|j| serde_json::from_str(&j).context("corrupt community record"))
            .transpose()
    }

    /// A community's live records, in this node's order of arrival.
    pub(crate) fn community_live(&self, community: &CommunityId) -> Result<Vec<ObjectId>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare("SELECT id FROM community_live WHERE community = ?1 ORDER BY seq")?;
        let ids = stmt
            .query_map(params![community.to_string()], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ids.into_iter().map(|id| id.parse()).collect()
    }
}

/// A record let through from the pending table.
struct Ready {
    obj: SignedObject,
    from: Option<EndpointId>,
    arrived_ms: i64,
}

fn has_record(conn: &Connection, id: &ObjectId) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM community_records WHERE id = ?1",
            params![id.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

fn is_pending(conn: &Connection, id: &ObjectId) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM community_pending WHERE id = ?1",
            params![id.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

fn stored(conn: &Connection, id: &ObjectId) -> Result<Option<Stored>> {
    Ok(conn
        .query_row(
            "SELECT community, kind, scope, actor FROM community_records WHERE id = ?1",
            params![id.to_string()],
            |r| {
                Ok(Stored {
                    community: r.get(0)?,
                    kind: r.get(1)?,
                    scope: r.get(2)?,
                    actor: r.get(3)?,
                })
            },
        )
        .optional()?)
}

fn next_seq(tx: &Transaction) -> Result<i64> {
    Ok(tx.query_row(
        "UPDATE community_state SET next_seq = next_seq + 1 RETURNING next_seq - 1",
        [],
        |r| r.get(0),
    )?)
}

/// Step 4 for each kind.
fn eligible(
    tx: &Transaction,
    record: &CommunityRecord,
    community: &CommunityId,
    target: Option<&Stored>,
) -> Result<()> {
    match &record.body {
        // Only its author may take a record back. A delete that comes before
        // its target is kept: when the target comes, it's never live if
        // they're by the same author, and the delete counts for nothing if
        // they aren't (`update_views`). Until then only the founder or a
        // member may send one, so a stranger's fresh keys can't fill the
        // store with deletes of records that never come.
        CommunityBody::Delete(d) => {
            if target.is_none() {
                ensure!(
                    is_founder(tx, community, &record.actor)?
                        || is_member(tx, community, &record.actor)?,
                    "{} can't delete a record not yet here: neither the \
                     founder nor a member",
                    record.actor.fmt_short()
                );
            }
            if let Some(target) = target {
                ensure!(
                    target.community == community.to_string(),
                    "the record it deletes is in another community"
                );
                ensure!(
                    target.actor == record.actor.to_string(),
                    "only a record's author can delete it"
                );
                // A founding record's community is its own ID.
                ensure!(
                    target.kind != DELETE && target.community != d.object.to_string(),
                    "a founding record or a delete can't be deleted"
                );
            }
        }
        #[cfg(feature = "community-fixtures")]
        CommunityBody::FixtureFounding(_) => {}
        #[cfg(feature = "community-fixtures")]
        CommunityBody::FixtureNote(_) => {
            ensure!(
                is_member(tx, community, &record.actor)?,
                "{} isn't one of the community's members",
                record.actor.fmt_short()
            );
        }
    }
    Ok(())
}

fn is_founder(conn: &Connection, community: &CommunityId, actor: &iroh::PublicKey) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM community_founding WHERE community = ?1 AND actor = ?2",
            params![community.to_string(), actor.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

fn is_member(conn: &Connection, community: &CommunityId, actor: &iroh::PublicKey) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM community_members WHERE community = ?1 AND member = ?2",
            params![community.to_string(), actor.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Keeps the views up to date with one record just stored. `rebuild_views`
/// derives the same from scratch, another way.
fn update_views(
    tx: &Transaction,
    id: &ObjectId,
    record: &CommunityRecord,
    community: &CommunityId,
    scope: Option<&str>,
    published_ms: i64,
    seq: i64,
) -> Result<()> {
    if let Some(target) = record.deletes() {
        // Taken out of the live records if it's here, and its author's.
        tx.execute(
            "DELETE FROM community_live WHERE id = ?1 AND actor = ?2 AND community = ?3",
            params![
                target.to_string(),
                record.actor.to_string(),
                community.to_string()
            ],
        )?;
        return Ok(());
    }
    add_founding(tx, id, record, published_ms)?;
    // A delete by its author that came first: it's never live.
    let deleted = tx
        .query_row(
            "SELECT 1 FROM community_records
             WHERE kind = ?1 AND target = ?2 AND actor = ?3 AND community = ?4",
            params![
                DELETE,
                id.to_string(),
                record.actor.to_string(),
                community.to_string()
            ],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !deleted {
        let scope = scope.context("a record other than a delete has a scope")?;
        tx.execute(
            "INSERT INTO community_live (id, community, kind, scope, actor, published_ms, seq)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id.to_string(),
                community.to_string(),
                record.body.kind(),
                scope,
                record.actor.to_string(),
                published_ms,
                seq
            ],
        )?;
    }
    Ok(())
}

/// A founding record's fields and members.
fn add_founding(
    tx: &Connection,
    id: &ObjectId,
    record: &CommunityRecord,
    published_ms: i64,
) -> Result<()> {
    match &record.body {
        #[cfg(feature = "community-fixtures")]
        CommunityBody::FixtureFounding(f) => {
            let community = CommunityId::of_founding(*id).to_string();
            tx.execute(
                "INSERT INTO community_founding (community, actor, kind, name, published_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    community,
                    record.actor.to_string(),
                    record.body.kind(),
                    f.name,
                    published_ms
                ],
            )?;
            for member in &f.members {
                tx.execute(
                    "INSERT INTO community_members (community, member) VALUES (?1, ?2)",
                    params![community, member.to_string()],
                )?;
            }
        }
        _ => {
            let _ = (tx, id, published_ms);
        }
    }
    Ok(())
}

/// Makes the view tables if they're missing, and fills them from the
/// records.
pub(super) fn build_views(conn: &Connection) -> Result<()> {
    let exists = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'community_live'",
            [],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if exists {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(COMMUNITY_VIEWS_SCHEMA)?;
    rebuild_views(&tx)?;
    tx.commit()?;
    Ok(())
}

/// Derives the views from `community_records` alone: the live records in
/// one query, the founding fields from the founding records' payloads.
fn rebuild_views(tx: &Connection) -> Result<()> {
    tx.execute_batch(
        "DELETE FROM community_live;
         DELETE FROM community_founding;
         DELETE FROM community_members;",
    )?;
    tx.execute(
        "INSERT INTO community_live (id, community, kind, scope, actor, published_ms, seq)
         SELECT r.id, r.community, r.kind, r.scope, r.actor, r.published_ms, r.seq
         FROM community_records r
         WHERE r.kind != ?1 AND NOT EXISTS (
             SELECT 1 FROM community_records d
             WHERE d.kind = ?1 AND d.target = r.id
               AND d.actor = r.actor AND d.community = r.community)",
        params![DELETE],
    )?;
    let foundings: Vec<(String, String, i64)> = tx
        .prepare("SELECT id, signed, published_ms FROM community_records WHERE community = id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, signed, published_ms) in foundings {
        let obj: SignedObject =
            serde_json::from_str(&signed).context("corrupt community record")?;
        // Checked when it was stored.
        let Payload::Community(record) = obj.stored_payload()? else {
            bail!("a stored community record isn't one");
        };
        add_founding(tx, &id.parse()?, &record, published_ms)?;
    }
    Ok(())
}

#[cfg(test)]
impl Db {
    /// Every row of every view, sorted, to compare.
    pub(crate) fn community_views(&self) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut rows = Vec::new();
        for (table, cols) in [
            (
                "community_founding",
                "community, actor, kind, name, published_ms",
            ),
            ("community_members", "community, member"),
            (
                "community_live",
                "id, community, kind, scope, actor, published_ms, seq",
            ),
        ] {
            let sql = format!("SELECT '{table}:' || json_array({cols}) FROM {table}");
            let mut stmt = conn.prepare(&sql)?;
            for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
                rows.push(row?);
            }
        }
        rows.sort();
        Ok(rows)
    }

    /// Whether `id` waits in the pending table.
    pub(crate) fn community_pending(&self, id: &ObjectId) -> Result<bool> {
        is_pending(&self.conn(), id)
    }

    /// This node's community epoch (§2.4).
    pub(crate) fn community_epoch(&self) -> Result<String> {
        Ok(self
            .conn()
            .query_row("SELECT epoch FROM community_state", [], |r| r.get(0))?)
    }

    /// A stored record's `seq` and scope.
    pub(crate) fn community_seq_scope(&self, id: &ObjectId) -> Result<(i64, Option<String>)> {
        Ok(self.conn().query_row(
            "SELECT seq, scope FROM community_records WHERE id = ?1",
            params![id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    }

    /// Derives the views from scratch.
    pub(crate) fn rebuild_community_views(&self) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        rebuild_views(&tx)?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(all(test, feature = "community-fixtures"))]
mod tests {
    use iroh::SecretKey;
    use osp_proto::community::{CommunityDelete, FixtureFounding, FixtureNote};
    use tempfile::TempDir;

    use super::*;

    /// 2027-01-15, in Unix milliseconds.
    const T0: i64 = 1_800_000_000_000;
    const MINUTE: i64 = 60_000;

    fn key(byte: u8) -> SecretKey {
        SecretKey::from_bytes(&[byte; 32])
    }

    fn sign(by: &SecretKey, community: Option<CommunityId>, body: CommunityBody) -> SignedObject {
        sign_dated(by, community, body, osp_proto::rfc3339_from_ms(T0 as u64))
    }

    fn sign_dated(
        by: &SecretKey,
        community: Option<CommunityId>,
        body: CommunityBody,
        published: String,
    ) -> SignedObject {
        let record = CommunityRecord {
            actor: by.public(),
            published,
            community,
            body,
        };
        SignedObject::sign(by, &Payload::Community(record)).unwrap()
    }

    /// A test community founded by `by`, with these members.
    fn founding(by: &SecretKey, name: &str, members: &[&SecretKey]) -> (SignedObject, CommunityId) {
        let body = CommunityBody::FixtureFounding(FixtureFounding {
            name: name.into(),
            members: members.iter().map(|m| m.public()).collect(),
            rules: String::new(),
        });
        let obj = sign(by, None, body);
        let id = CommunityId::of_founding(obj.id());
        (obj, id)
    }

    fn note(by: &SecretKey, community: CommunityId, text: &str) -> SignedObject {
        let body = CommunityBody::FixtureNote(FixtureNote {
            content: text.into(),
        });
        sign(by, Some(community), body)
    }

    fn delete(by: &SecretKey, community: CommunityId, target: &SignedObject) -> SignedObject {
        let body = CommunityBody::Delete(CommunityDelete {
            object: target.id(),
        });
        sign(by, Some(community), body)
    }

    fn open() -> (TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        (dir, db)
    }

    fn receive(db: &Db, obj: &SignedObject, now: i64) -> Result<Received> {
        db.receive_community(obj, None, now, |o| o.verify())
    }

    fn stored(woke: usize) -> Received {
        Received::Stored { woke }
    }

    /// Alice founds Gardeners with herself and Jimmy as members; Kim's node
    /// stores it, then a note of each, and a second copy is no news.
    #[test]
    fn a_community_and_its_notes_are_stored_and_live() {
        let (_dir, db) = open();
        let (alice, jimmy) = (key(1), key(2));
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice, &jimmy]);
        assert_eq!(receive(&db, &founded, T0).unwrap(), stored(0));
        let hers = note(&alice, gardeners, "Tomatoes are in");
        let his = note(&jimmy, gardeners, "Mine too");
        assert_eq!(receive(&db, &hers, T0).unwrap(), stored(0));
        assert_eq!(receive(&db, &his, T0).unwrap(), stored(0));
        assert_eq!(receive(&db, &his, T0).unwrap(), Received::Had);

        assert_eq!(db.community_record(&hers.id()).unwrap(), Some(hers.clone()));
        assert_eq!(
            db.community_live(&gardeners).unwrap(),
            vec![founded.id(), hers.id(), his.id()]
        );
        let (_, scope) = db.community_seq_scope(&hers.id()).unwrap();
        assert_eq!(scope.as_deref(), Some("content"));
        let (_, scope) = db.community_seq_scope(&founded.id()).unwrap();
        assert_eq!(scope.as_deref(), Some("administration"));
    }

    #[test]
    fn each_step_of_the_checking_path_refuses_what_it_should() {
        let (_dir, db) = open();
        let (alice, mallory) = (key(1), key(3));
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
        receive(&db, &founded, T0).unwrap();
        let refused = |obj: &SignedObject, expected: &str| {
            let err = format!("{:#}", receive(&db, obj, T0).unwrap_err());
            assert!(err.contains(expected), "{err:?}, not {expected:?}");
            assert!(db.community_record(&obj.id()).unwrap().is_none());
        };

        // 1. The signature: a record Mallory claims Alice signed.
        let mut json: serde_json::Value =
            serde_json::to_value(note(&alice, gardeners, "hello")).unwrap();
        json["signer"] = serde_json::to_value(mallory.public()).unwrap();
        let forged: SignedObject = serde_json::from_value(json).unwrap();
        refused(&forged, "");

        // 2. The kind's rules: a date nobody can read.
        let body = CommunityBody::FixtureNote(FixtureNote {
            content: "hello".into(),
        });
        let undated = sign_dated(&alice, Some(gardeners), body, "last Tuesday".into());
        refused(&undated, "date");

        // 3 is the waiting below. 4. Who may write it: Mallory isn't a member.
        refused(&note(&mallory, gardeners, "hi all"), "members");
        // Nor can she delete Alice's note, or anyone a founding record.
        let hers = note(&alice, gardeners, "Tomatoes are in");
        receive(&db, &hers, T0).unwrap();
        refused(&delete(&mallory, gardeners, &hers), "author");
        refused(&delete(&alice, gardeners, &founded), "can't be deleted");
        // And a "community" that is really a note isn't one.
        refused(
            &note(&alice, CommunityId::of_founding(hers.id()), "hi"),
            "founding record",
        );
        // Nothing refused was kept waiting either.
        for obj in [&forged, &undated] {
            assert!(!db.community_pending(&obj.id()).unwrap());
        }
    }

    #[test]
    fn a_record_waits_for_its_community_and_is_checked_when_it_comes() {
        let (_dir, db) = open();
        let (alice, mallory) = (key(1), key(3));
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
        let hers = note(&alice, gardeners, "Tomatoes are in");
        let not_a_member = note(&mallory, gardeners, "hi all");
        for obj in [&hers, &not_a_member] {
            assert_eq!(
                receive(&db, obj, T0).unwrap(),
                Received::Waiting {
                    missing: vec![founded.id()]
                }
            );
            assert!(db.community_pending(&obj.id()).unwrap());
        }
        assert_eq!(receive(&db, &hers, T0).unwrap(), Received::Had);

        // The founding record comes: Alice's note is checked and stored,
        // Mallory's is checked and refused.
        assert_eq!(receive(&db, &founded, T0 + MINUTE).unwrap(), stored(1));
        assert_eq!(
            db.community_live(&gardeners).unwrap(),
            vec![founded.id(), hers.id()]
        );
        for obj in [&hers, &not_a_member] {
            assert!(!db.community_pending(&obj.id()).unwrap());
        }
        assert!(db.community_record(&not_a_member.id()).unwrap().is_none());
    }

    /// Records for communities whose founding records never come, each one
    /// different.
    fn orphans(community: u8, count: usize) -> Vec<SignedObject> {
        let alice = key(1);
        let community = CommunityId::from_bytes([community; 32]);
        (0..count)
            .map(|i| note(&alice, community, &format!("note {i}")))
            .collect()
    }

    #[test]
    fn the_201st_in_one_community_and_the_1001st_on_the_node_are_dropped() {
        let (_dir, db) = open();
        let one = orphans(1, MAX_PENDING_PER_COMMUNITY as usize + 1);
        for obj in &one[..MAX_PENDING_PER_COMMUNITY as usize] {
            assert!(matches!(
                receive(&db, obj, T0).unwrap(),
                Received::Waiting { .. }
            ));
        }
        let last = one.last().unwrap();
        assert_eq!(receive(&db, last, T0).unwrap(), Received::Dropped);
        assert!(!db.community_pending(&last.id()).unwrap());
        // Another community still has room.
        for c in 2..=(MAX_PENDING / MAX_PENDING_PER_COMMUNITY) as u8 {
            for obj in orphans(c, MAX_PENDING_PER_COMMUNITY as usize) {
                assert!(matches!(
                    receive(&db, &obj, T0).unwrap(),
                    Received::Waiting { .. }
                ));
            }
        }
        // The node is full: the newcomer is dropped, not one already waiting.
        let newcomer = &orphans(99, 1)[0];
        assert_eq!(receive(&db, newcomer, T0).unwrap(), Received::Dropped);
        assert!(db.community_pending(&one[0].id()).unwrap());
    }

    #[test]
    fn a_record_waits_no_longer_than_20_minutes() {
        let (_dir, db) = open();
        let alice = key(1);
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
        let hers = note(&alice, gardeners, "Tomatoes are in");
        receive(&db, &hers, T0).unwrap();
        assert_eq!(
            db.expire_community_pending(T0 + 20 * MINUTE - 1).unwrap(),
            0
        );
        assert!(db.community_pending(&hers.id()).unwrap());
        assert_eq!(db.expire_community_pending(T0 + 20 * MINUTE).unwrap(), 1);
        assert!(!db.community_pending(&hers.id()).unwrap());

        // The founding record, too late for it: nothing wakes.
        assert_eq!(receive(&db, &founded, T0 + 21 * MINUTE).unwrap(), stored(0));
        assert_eq!(db.community_live(&gardeners).unwrap(), vec![founded.id()]);
        // Offered again on a later sync, it's stored.
        assert_eq!(receive(&db, &hers, T0 + 22 * MINUTE).unwrap(), stored(0));
    }

    /// Alice's delete reaches Kim's node before the note it deletes. The
    /// note is stored when it comes, but never live, and the delete moves to
    /// the note's scope with a new `seq`. Mallory's early "delete" of Alice's
    /// other note counts for nothing.
    #[test]
    fn a_delete_that_comes_first_wins_but_only_its_authors() {
        let (_dir, db) = open();
        let (alice, mallory) = (key(1), key(3));
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice, &mallory]);
        receive(&db, &founded, T0).unwrap();
        let first = note(&alice, gardeners, "Oops");
        let second = note(&alice, gardeners, "Tomatoes are in");
        let hers = delete(&alice, gardeners, &first);
        let not_hers = delete(&mallory, gardeners, &second);
        for obj in [&hers, &not_hers] {
            assert_eq!(receive(&db, obj, T0).unwrap(), stored(0));
            assert_eq!(db.community_seq_scope(&obj.id()).unwrap().1, None);
        }
        let (early_seq, _) = db.community_seq_scope(&hers.id()).unwrap();
        // A stranger can't send one: only the founder and members may, so
        // fresh keys can't fill the store with deletes of what never comes.
        let stranger = delete(&key(4), gardeners, &second);
        let err = format!("{:#}", receive(&db, &stranger, T0).unwrap_err());
        assert!(err.contains("neither the founder nor a member"), "{err}");
        assert!(db.community_record(&stranger.id()).unwrap().is_none());

        receive(&db, &first, T0).unwrap();
        receive(&db, &second, T0).unwrap();
        assert!(db.community_record(&first.id()).unwrap().is_some());
        assert_eq!(
            db.community_live(&gardeners).unwrap(),
            vec![founded.id(), second.id()]
        );
        let (first_seq, _) = db.community_seq_scope(&first.id()).unwrap();
        let (seq, scope) = db.community_seq_scope(&hers.id()).unwrap();
        assert_eq!(scope.as_deref(), Some("content"));
        assert!(
            seq > first_seq && first_seq > early_seq,
            "{seq} {first_seq}"
        );
        // Mallory's keeps none, so it's never served.
        assert_eq!(db.community_seq_scope(&not_hers.id()).unwrap().1, None);

        // A delete after its target takes it out of the live records.
        let later = delete(&alice, gardeners, &second);
        receive(&db, &later, T0).unwrap();
        assert_eq!(db.community_live(&gardeners).unwrap(), vec![founded.id()]);
        let (_, scope) = db.community_seq_scope(&later.id()).unwrap();
        assert_eq!(scope.as_deref(), Some("content"));
    }

    #[test]
    fn views_rebuilt_from_scratch_equal_those_kept_and_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let db = Db::open(&path).unwrap();
        let (alice, jimmy, mallory) = (key(1), key(2), key(3));
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice, &jimmy]);
        let (other, birds) = founding(&jimmy, "Birders", &[&jimmy, &mallory]);
        let notes: Vec<_> = (0..6)
            .map(|i| {
                note(
                    if i % 2 == 0 { &alice } else { &jimmy },
                    gardeners,
                    &format!("{i}"),
                )
            })
            .collect();
        let spotted = note(&mallory, birds, "A heron");
        // Out of order: notes before their community, deletes before and
        // after their targets, one that doesn't count.
        let mut arrivals = vec![notes[0].clone(), notes[1].clone()];
        arrivals.push(delete(&alice, gardeners, &notes[2]));
        arrivals.push(founded.clone());
        arrivals.extend(notes[2..].iter().cloned());
        arrivals.push(delete(&jimmy, gardeners, &notes[1]));
        arrivals.push(delete(&jimmy, gardeners, &notes[4]));
        arrivals.extend([spotted.clone(), other.clone()]);
        for obj in &arrivals {
            let _ = receive(&db, obj, T0);
        }
        let kept = db.community_views().unwrap();
        assert!(kept.len() > 8, "{kept:#?}");
        assert!(
            !db.community_live(&gardeners)
                .unwrap()
                .contains(&notes[1].id())
        );
        assert!(
            db.community_live(&gardeners)
                .unwrap()
                .contains(&notes[4].id())
        );
        assert!(db.community_live(&birds).unwrap().contains(&spotted.id()));
        let epoch = db.community_epoch().unwrap();
        assert_eq!(epoch.len(), 32);

        db.rebuild_community_views().unwrap();
        assert_eq!(db.community_views().unwrap(), kept);
        drop(db);
        let db = Db::open(&path).unwrap();
        assert_eq!(db.community_views().unwrap(), kept);
        assert_eq!(db.community_epoch().unwrap(), epoch);
    }
}
