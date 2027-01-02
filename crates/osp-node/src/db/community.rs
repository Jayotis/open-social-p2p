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

use anyhow::{Context, Result, anyhow, bail, ensure};
use iroh::EndpointId;
use osp_proto::{
    ObjectId, Payload, SignedObject,
    closing::ClosingLink,
    community::{CommunityBody, CommunityId, CommunityRecord, HeldRecord, KindScope, Scope},
    placement::{self, PlacementFacts, ReceiptFacts, WithdrawalFacts},
    reply::{ReplyFacts, ReplyText},
    sponsorship::{self, SponsorshipFacts, SponsorshipWithdrawalFacts},
    standing::{self, BasisCheck, LinkFacts, VoucherFacts},
    writer::{self, AnswerFacts, ModeratorBasis, NominationFacts, RecognitionFacts},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use tracing::debug;

use super::{
    COMMUNITY_VIEWS_SCHEMA, Db,
    community_budget::{
        Admission, Admitted, Freed, GivesRoom, Needed, OrdinaryRecords, release_copies_in,
        remove_former_in,
    },
    community_discussion::{self, DiscussionRoom, Parked, Part, Wants},
    community_level::{self, Asked},
    community_line::{self, StandsOn},
    community_placements::{self, Keeping, Taking},
    community_reading,
    community_replies::{self, Checked},
    community_sponsorship, community_standing, community_threads, community_told, community_walk,
};
pub use crate::community::Received;

/// Most records waiting on the node, and in one community (ADR 0045,
/// choice 3). When either is full, a new record that would wait is dropped,
/// not an old one, so a burst can't push out records already waiting.
pub(crate) const MAX_PENDING: i64 = 1_000;
pub(crate) const MAX_PENDING_PER_COMMUNITY: i64 = 200;
/// Longest a record waits for what it depends on. One dropped or expired
/// isn't lost: it's offered again on the next sync.
pub(crate) const PENDING_FOR_MS: i64 = 20 * 60 * 1000;
/// How long a node remembers that a record waited out its 20 minutes
/// from a peer, so that peer's list passes it (ADR 0049, 6.0f): 20 pulls'
/// time. Nothing is remembered of the record itself, so another peer's
/// list offers it afresh, and this peer's does again after the hour.
pub(crate) const PASSED_FOR_MS: i64 = 60 * 60 * 1000;

/// The migration for sync for discussion (ADR 0049, 6.0f; changes 5 and 6
/// of "What changes in the code that exists").
///
/// `community_places`: where a held structure record sits, its thread
/// and the record it's under, which `path` and `thread` are answered
/// from. A row comes and goes with its record. No kind has a place before
/// stage 6.2 but the tests' `fixture_remark`.
///
/// `community_passed`: a record that waited out its 20 minutes in the
/// pending table, and the peer that sent it. That peer's list passes it
/// for `PASSED_FOR_MS`, where it would have been fetched, and waited
/// for, again every round for good. Kept only for discussion's records
/// and for deletes, which wait for what a peer may never have.
pub(super) const DISCUSSION_SYNC_STEP: &str = "
    CREATE TABLE community_places (
        id     TEXT PRIMARY KEY,
        thread TEXT NOT NULL,
        parent TEXT NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX community_places_by_thread ON community_places (thread);
    CREATE TABLE community_passed (
        peer  TEXT NOT NULL,
        id    TEXT NOT NULL,
        at_ms INTEGER NOT NULL,
        PRIMARY KEY (peer, id)
    ) WITHOUT ROWID;
";

const DELETE: &str = "delete";
const PARTICIPATION: &str = "participation";
/// Kinds a node keeps only from its own owner and never lists: the
/// membership scope's declarations (ADR 0047 §4.1). From stage 6.2 one
/// of them opens as evidence only (ADR 0049, change 8): another
/// subscriber's participation declaration is taken from a peer when a
/// reply waiting here names it, marked as evidence, and served by its ID
/// to a node that asks, while a held reply names it. Withdrawals stay
/// closed: leaving doesn't undo what someone said.
const OWN_ONLY: [&str; 2] = [PARTICIPATION, "withdrawal"];

/// What came beside a record in the answer that brought it (ADR 0049,
/// 6.0b): a placement's post, or a reply's text and salt.
#[derive(Clone, Debug)]
pub(crate) enum Came {
    Post(SignedObject),
    Text(ReplyText),
}

impl Came {
    /// The bytes it takes of a node's room.
    pub(crate) fn bytes(&self) -> Result<u64> {
        Ok(match self {
            Came::Post(post) => serde_json::to_string(post)?.len() as u64,
            Came::Text(text) => text.bytes() as u64,
        })
    }
}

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
    #[cfg(test)]
    pub(crate) fn receive_community(
        &self,
        obj: &SignedObject,
        from: Option<EndpointId>,
        now: i64,
        verify: impl Fn(&SignedObject) -> Result<Payload>,
    ) -> Result<Received> {
        Ok(self
            .receive_admitted_with(obj, None, from, now, verify, None)?
            .received)
    }

    /// `receive_community` for a placement, with the post that came beside
    /// it (ADR 0049, 6.1).
    #[cfg(test)]
    pub(crate) fn receive_placement(
        &self,
        obj: &SignedObject,
        post: &SignedObject,
        from: Option<EndpointId>,
        now: i64,
        verify: impl Fn(&SignedObject) -> Result<Payload>,
    ) -> Result<Received> {
        Ok(self
            .receive_admitted_with(
                obj,
                Some(&Came::Post(post.clone())),
                from,
                now,
                verify,
                None,
            )?
            .received)
    }

    /// `receive_community` for a reply, with the text that came beside
    /// it (ADR 0049, 6.2).
    #[cfg(test)]
    pub(crate) fn receive_reply(
        &self,
        obj: &SignedObject,
        text: &ReplyText,
        from: Option<EndpointId>,
        now: i64,
        verify: impl Fn(&SignedObject) -> Result<Payload>,
    ) -> Result<Received> {
        Ok(self
            .receive_admitted_with(
                obj,
                Some(&Came::Text(text.clone())),
                from,
                now,
                verify,
                None,
            )?
            .received)
    }

    /// `receive_admitted_with`, for a record nothing came beside.
    #[cfg(test)]
    pub(crate) fn receive_admitted(
        &self,
        obj: &SignedObject,
        from: Option<EndpointId>,
        now: i64,
        verify: impl Fn(&SignedObject) -> Result<Payload>,
        admission: Option<&Admission>,
    ) -> Result<Admitted> {
        self.receive_admitted_with(obj, None, from, now, verify, admission)
    }

    /// As `receive_community`, within the room `admission` gives the record
    /// (ADR 0047 §4.5): ordinary records it names are removed in the same
    /// transaction, and only once the record has passed every check, so
    /// nothing is removed for a record that fails one, or that would wait
    /// for one it depends on and so can't be checked yet. With
    /// `check_only`, the record is checked and not stored: `NoRoom` if it
    /// passed. Records woken from waiting were given their room when they
    /// came.
    ///
    /// `beside` is what came beside the record: a placement's post (ADR
    /// 0049, 6.1), which is checked as the record is and taken only with
    /// it, or a reply's text (6.2), held against what the reply commits
    /// to.
    ///
    /// A receipt may come before its placement can be taken: the
    /// placement waits for its receipts, and they for it. So when a
    /// record is left waiting for a placement that itself waits, that
    /// placement is looked at again, and is stored once two receipts
    /// waiting for it count. They're woken by it like any others. If it
    /// waits in turn for the earlier placement it names, that one is
    /// looked at (`community_placements::unproved_under`).
    pub(crate) fn receive_admitted_with(
        &self,
        obj: &SignedObject,
        beside: Option<&Came>,
        from: Option<EndpointId>,
        now: i64,
        verify: impl Fn(&SignedObject) -> Result<Payload>,
        admission: Option<&Admission>,
    ) -> Result<Admitted> {
        self.expire_community_pending(now)?;
        if let Some(Came::Post(post)) = beside {
            verify(post).context("the post beside a placement doesn't check")?;
        }
        let payload = verify(obj)?;
        community_threads::verify_proof(&payload, &verify)?;
        let (received, freed) =
            self.check_and_store(obj, payload, beside, from, now, now, admission)?;
        let mut stored = VecDeque::new();
        let mut woke = 0;
        match &received {
            Received::Stored { .. } => stored.push_back(obj.id()),
            Received::Waiting { missing } => {
                for m in missing {
                    let under = community_placements::unproved_under(&self.conn(), m)?;
                    if let Some(m) = under
                        && self.retry_unproved_one(&m, now, &verify)?
                    {
                        stored.push_back(m);
                        woke += 1;
                    }
                }
            }
            _ => {}
        }
        if stored.is_empty() {
            return Ok(Admitted {
                received,
                freed: freed.records,
                talk: freed.talk,
                copies: freed.copies,
            });
        }
        woke += self.wake(stored, now, &verify)?;
        // A record that was left waiting for a placement, and was woken
        // when its receipts proved it, is stored now and isn't one of
        // those it woke.
        let received = match received {
            Received::Stored { .. } => Received::Stored { woke },
            _ if self.community_stored(&obj.id())? => Received::Stored {
                woke: woke.saturating_sub(1),
            },
            waiting => waiting,
        };
        Ok(Admitted {
            received,
            freed: freed.records,
            talk: freed.talk,
            copies: freed.copies,
        })
    }

    /// Checks again the records that waited for any of `stored`, and those
    /// that waited for one of these in turn. Returns how many are stored
    /// now.
    pub(super) fn wake(
        &self,
        mut stored: VecDeque<ObjectId>,
        now: i64,
        verify: &impl Fn(&SignedObject) -> Result<Payload>,
    ) -> Result<usize> {
        let mut woke = 0;
        let _looking = self.answers().looking();
        while let Some(id) = stored.pop_front() {
            for ready in self.take_ready(&id)? {
                let waiting = ready.obj.id();
                let result = self.check_ready(&ready, now, verify);
                self.taken_up(&ready, &result, now, TakenUp::Woken);
                match result.map(|(r, _)| r) {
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
        Ok(woke)
    }

    /// Notes what became of a record taken out of the pending table and
    /// put through the checking path again. If it was refused, nothing of
    /// the answer it came in counts (ADR 0048, 5.1b).
    ///
    /// Logged: stored, not held with its reason, or waiting again. With
    /// the record that waits out its 20 minutes (`WaitedOut`) and the one
    /// let go while it waited (the rows of what left), these are the ways
    /// out of the table: a log that says a record waits says what became
    /// of it.
    pub(super) fn taken_up(
        &self,
        ready: &Ready,
        result: &Result<(Received, Freed)>,
        now: i64,
        how: TakenUp,
    ) {
        use crate::standing_events::{StandingEvent, came_as, claims};
        if result.is_err() {
            self.answers().refused(&ready.obj.id());
        }
        self.standing_log().push(|| {
            let (community, kind) = claims(&ready.obj);
            let (id, author) = (ready.obj.id(), ready.obj.signer());
            let (from, arrived_ms) = (ready.from, ready.arrived_ms);
            let came_as = came_as(result.as_ref().map(|(r, _)| r));
            match how {
                TakenUp::Woken => StandingEvent::Woke {
                    id,
                    community,
                    kind,
                    author,
                    from,
                    arrived_ms,
                    came_as,
                    at_ms: now,
                },
                TakenUp::Retried => StandingEvent::Retried {
                    id,
                    community,
                    kind,
                    author,
                    from,
                    arrived_ms,
                    came_as,
                    at_ms: now,
                },
            }
        });
    }

    /// The reply `id`, which waits in the pending table, was refused for
    /// the reason `why` as its line was to be stored (`community_line`),
    /// and all of that was undone. Noted as for one taken up; its caller
    /// lets it go.
    pub(crate) fn refused_while_waiting(
        &self,
        id: &ObjectId,
        why: &anyhow::Error,
        now: i64,
    ) -> Result<()> {
        let ready = {
            let conn = self.conn();
            // Read as one that's taken out. Dropped, `tx` leaves it there.
            let tx = conn.unchecked_transaction()?;
            take_pending(&tx, &id.to_string())?
        };
        if let Some(ready) = ready {
            let refused = Err(anyhow!("{why:#}"));
            self.taken_up(&ready, &refused, now, TakenUp::Retried);
        }
        Ok(())
    }

    /// A record let through from the pending table, through the checking
    /// path again, with what came beside it.
    fn check_ready(
        &self,
        ready: &Ready,
        now: i64,
        verify: &impl Fn(&SignedObject) -> Result<Payload>,
    ) -> Result<(Received, Freed)> {
        if let Some(Came::Post(post)) = &ready.beside {
            verify(post).context("the post beside a placement doesn't check")?;
        }
        let payload = verify(&ready.obj)?;
        community_threads::verify_proof(&payload, verify)?;
        // A record of discussion is stored by discussion's rules for
        // room, in the room it was given when it came (6.0d).
        let admission = ready.parked.as_ref().map(|p| Admission {
            discussion: Some(DiscussionRoom {
                woken: true,
                ..p.room
            }),
            owner: p.owner.clone(),
            own: p.own,
            ..Admission::default()
        });
        self.check_and_store(
            &ready.obj,
            payload,
            ready.beside.as_ref(),
            ready.from,
            ready.arrived_ms,
            now,
            admission.as_ref(),
        )
    }

    /// Looks again at the placement `id`, if it waits in the pending
    /// table for its receipts alone (ADR 0049, 6.1). True if it's stored
    /// now. Otherwise it waits on, its 20 minutes counted from when it
    /// first came.
    fn retry_unproved_one(
        &self,
        id: &ObjectId,
        now: i64,
        verify: &impl Fn(&SignedObject) -> Result<Payload>,
    ) -> Result<bool> {
        let _looking = self.answers().looking();
        let Some(ready) = self.take_unproved(id)? else {
            return Ok(false);
        };
        let result = self.check_ready(&ready, now, verify);
        self.taken_up(&ready, &result, now, TakenUp::Retried);
        match result {
            Ok((Received::Stored { .. }, _)) => Ok(true),
            Ok(_) => Ok(false),
            Err(e) => {
                debug!(id = %id.fmt_short(), "a waiting placement was refused: {e:#}");
                Ok(false)
            }
        }
    }

    /// Looks again at each placement of `community` that waits for its
    /// receipts, as a round does: its authority may be good now that
    /// other records came, or the vouchers its receipts name were walked.
    /// Those stored wake what waited for them. Returns how many were
    /// stored, with what they woke.
    pub(crate) fn retry_unproved(
        &self,
        community: &CommunityId,
        now: i64,
        verify: impl Fn(&SignedObject) -> Result<Payload>,
    ) -> Result<usize> {
        let waiting: Vec<(String, String)> = self
            .conn()
            .prepare_cached("SELECT id, signed FROM community_pending WHERE community = ?1")?
            .query_map(params![community.to_string()], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut stored = VecDeque::new();
        for (id, signed) in waiting {
            if !community_placements::unproved(&self.conn(), &id, &signed)? {
                continue;
            }
            let id: ObjectId = id.parse()?;
            if self.retry_unproved_one(&id, now, &verify)? {
                stored.push_back(id);
            }
        }
        Ok(stored.len() + self.wake(stored, now, &verify)?)
    }

    /// Looks again at each reply of `community` that waits in the pending
    /// table for something a stored record doesn't wake it with (ADR
    /// 0049, 6.2): a voucher its basis names that was here and not yet
    /// walked, which its walk has decided since, or its thread, which
    /// this node shows now. Those stored wake what waited for them.
    /// Returns how many were stored. A reply still short of proof waits
    /// on, its 20 minutes counted from when it first came.
    ///
    /// The same round lets go of the declarations no held reply names
    /// any more (`drop_unnamed_evidence`).
    pub(crate) fn retry_replies(
        &self,
        community: &CommunityId,
        now: i64,
        verify: impl Fn(&SignedObject) -> Result<Payload>,
    ) -> Result<usize> {
        let _looking = self.answers().looking();
        let ready = {
            let conn = self.conn();
            let tx = conn.unchecked_transaction()?;
            let cleared: Vec<String> = tx
                .prepare_cached(
                    "DELETE FROM community_waits
                     WHERE waiting IN (SELECT id FROM community_pending WHERE community = ?1)
                       AND (EXISTS (SELECT 1 FROM community_walk k
                                    WHERE k.id = community_waits.missing
                                      AND k.verdict IN ('valid', 'refused', 'displaced'))
                            OR EXISTS (SELECT 1 FROM community_placements p
                                       WHERE p.community = ?1
                                         AND p.thread = community_waits.missing
                                         AND (p.confirmed OR p.shown)))
                     RETURNING waiting",
                )?
                .query_map(params![community.to_string()], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            community_replies::drop_unnamed_evidence(&tx, &community.to_string(), now)?;
            let mut ready = Vec::new();
            for w in cleared {
                let still: i64 = tx.query_row(
                    "SELECT COUNT(*) FROM community_waits WHERE waiting = ?1",
                    params![w],
                    |r| r.get(0),
                )?;
                if still == 0 {
                    ready.extend(take_pending(&tx, &w)?);
                }
            }
            tx.commit()?;
            ready
        };
        let mut stored = VecDeque::new();
        for r in ready {
            let waiting = r.obj.id();
            let result = self.check_ready(&r, now, &verify);
            self.taken_up(&r, &result, now, TakenUp::Retried);
            match result {
                Ok((Received::Stored { .. }, _)) => stored.push_back(waiting),
                Ok(other) => debug!(id = %waiting.fmt_short(), ?other, "a waiting reply waits on"),
                Err(e) => debug!(id = %waiting.fmt_short(), "a waiting reply was refused: {e:#}"),
            }
        }
        Ok(stored.len() + self.wake(stored, now, &verify)?)
    }

    /// The placement `id`, taken out of the pending table, if it waits
    /// there for its receipts alone.
    fn take_unproved(&self, id: &ObjectId) -> Result<Option<Ready>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let signed: Option<String> = tx
            .query_row(
                "SELECT signed FROM community_pending WHERE id = ?1",
                params![id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        let Some(signed) = signed else {
            return Ok(None);
        };
        if !community_placements::unproved(&tx, &id.to_string(), &signed)? {
            return Ok(None);
        }
        let ready = take_pending(&tx, &id.to_string())?;
        tx.commit()?;
        Ok(ready)
    }

    /// [`Db::check_and_store_in`], in a transaction of its own.
    #[allow(clippy::too_many_arguments)]
    fn check_and_store(
        &self,
        obj: &SignedObject,
        payload: Payload,
        beside: Option<&Came>,
        from: Option<EndpointId>,
        arrived: i64,
        now: i64,
        admission: Option<&Admission>,
    ) -> Result<(Received, Freed)> {
        let conn = self.conn();
        if let Payload::Community(record) = &payload
            && let Some(community) = &record.community
            && let Some(room) = admission.and_then(|a| a.discussion.as_ref())
        {
            community_level::add_up_ahead(&conn, community, room, now)?;
        }
        let tx = conn.unchecked_transaction()?;
        match self.check_and_store_in(&tx, obj, payload, beside, from, arrived, now, admission)? {
            Outcome::Kept(received, freed) => {
                tx.commit()?;
                #[cfg(feature = "sim")]
                if let Received::Stored { .. } = received {
                    self.note_stored(&obj.id(), obj);
                }
                Ok((received, freed))
            }
            // Dropping `tx` undoes what went for it.
            Outcome::Undone(received) => Ok((received, Freed::default())),
            Outcome::Refused(why) => {
                tx.commit()?;
                Err(why)
            }
        }
    }

    /// Steps 2 to 4 for a record whose signature checked out, then stores
    /// it, or has it wait, in the caller's transaction, which keeps or
    /// undoes it as the answer says. `arrived` is when it first came,
    /// which is what
    /// the 20 minutes count from. `beside`: what came beside it, a
    /// placement's post with its signature checked, or a reply's text.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_and_store_in(
        &self,
        tx: &Transaction,
        obj: &SignedObject,
        payload: Payload,
        beside: Option<&Came>,
        from: Option<EndpointId>,
        arrived: i64,
        now: i64,
        admission: Option<&Admission>,
    ) -> Result<Outcome> {
        let Payload::Community(record) = payload else {
            bail!("a {} isn't a community record", payload.kind());
        };
        let id = obj.id();
        #[cfg(feature = "sim")]
        let _in = super::discussion_gone::taking_in(&id);
        // A delete of a reply isn't essential (ADR 0049, change 2): it's
        // held with its record and goes with it. One whose record isn't
        // here is counted as any delete until it comes.
        let deleted_kind = match record.deletes() {
            Some(target) => stored(tx, &target)?.map(|t| t.kind),
            None => None,
        };
        let deletes_reply = deleted_kind.as_deref() == Some(community_replies::REPLY);
        // Nor is a delete of a placement that's here (6.3): it's held
        // with the placement, an ordinary record, and goes with it.
        let with_target = deleted_kind.as_deref() == Some(community_placements::PLACEMENT);
        let essential = (record.deletes().is_some() && !deletes_reply && !with_target)
            || record.body.is_founding()
            || LinkFacts::of(id, &record).is_some()
            || RecognitionFacts::of(id, &record).is_some()
            || AnswerFacts::of(id, &record).is_some()
            || SponsorshipWithdrawalFacts::of(id, &record).is_some();
        let no_room = Received::NoRoom { essential };
        if has_record(tx, &id)? || is_pending(tx, &id)? || community_walk::settled(tx, &id)? {
            return Ok(Outcome::Undone(Received::Had));
        }
        // Step 2: the kind's fields, size and limits were checked with the
        // signature; a kind this build doesn't know can't be parsed. The date
        // is read here, never later than its arrival.
        let published_ms = osp_proto::parse_rfc3339_ms(&record.published)
            .context("a community record's date can't be read")?
            .min(now);
        let community = record.community_of(id);
        // Another subscriber's declaration is taken only as evidence: a
        // reply waiting here names it (change 8), or one it's stored with.
        let line = admission.and_then(|a| match a.needed {
            Needed::Line { members } => Some(members),
            _ => None,
        });
        let evidence = from.is_some()
            && record.body.kind() == PARTICIPATION
            && (line.is_some() || awaited(tx, &id)?);
        ensure!(
            from.is_none() || evidence || !OWN_ONLY.contains(&record.body.kind()),
            "a {} record is kept only from its node's owner, or as the evidence of a reply \
             waiting here",
            record.body.kind()
        );

        // Step 3: what it depends on. A voucher waits only for its founding
        // record: the vouchers its basis names are walked after it's stored
        // (`community_walk`), so a long chain doesn't fill the pending table.
        let voucher = VoucherFacts::of(id, &record);
        if let Some(v) = &voucher
            && !community_walk::wanted(tx, &community, v, now)?
        {
            return Ok(Outcome::Undone(Received::Unneeded));
        }
        // What a record is kept with is waited for as what it depends on
        // is (ADR 0049, 6.0a): a reply isn't held without its parent, nor
        // checked without its evidence.
        let mut missing = Vec::new();
        for dependency in record.dependencies().into_iter().chain(record.kept_with()) {
            if voucher.is_some() && dependency != community.founding() {
                continue;
            }
            // A voucher a basis names is here once its walk has a row,
            // even if its record went: that's all a basis reads of it.
            if !has_record(tx, &dependency)?
                && !community_walk::known(tx, &dependency)?
                && !missing.contains(&dependency)
            {
                missing.push(dependency);
            }
        }
        // A delete that comes before its record, from anyone but the
        // founder or a member, waits for the record as a record waits for
        // its evidence (ADR 0049, 6.0g). Refused, as it was, it was passed
        // for good in its sender's list, and the record came later with
        // nothing to take it back. The founder's or a member's is kept
        // without its record, as before (step 4).
        if let Some(target) = record.deletes()
            && missing.is_empty()
            && !has_record(tx, &target)?
            && !is_founder(tx, &community, &record.actor)?
            && !is_member(tx, &community, &record.actor)?
        {
            missing.push(target);
        }
        // A placement is taken only with its post (ADR 0049, 6.0b): the
        // object it names, by its own author, an original post, using the
        // files it lists. Held against it before anything waits.
        let placed = PlacementFacts::of(id, &record);
        let post = match (&placed, beside) {
            (Some(p), Some(Came::Post(post))) => {
                placement::post_fits(p, post)?;
                Some(serde_json::to_string(post)?)
            }
            _ => None,
        };
        // Whether its post was deleted, by anything this node has checked
        // (6.3): then the post is never kept, whatever came beside the
        // placement. One that comes without its post is taken only if the
        // node can tell why: deleted, or a withdrawal or a later
        // placement waits here for it. Otherwise it's passed by, with
        // nothing held against the peer, and said before anything waits.
        let gone = match &placed {
            Some(p) => community_threads::post_deleted(tx, &community, p)?,
            None => false,
        };
        if let Some(p) = &placed
            && post.is_none()
            && !gone
            && !community_threads::explained(tx, &community, p)?
        {
            return Ok(Outcome::Undone(Received::NotHeld {
                why: community_threads::NO_POST,
            }));
        }
        // Whether its post came beside it, held against it above: only
        // then may the placement be taken on its authority.
        let with_post = post.is_some();
        let post = if gone { None } else { post };
        // A delete this node has checked against a placement it can't
        // take yet leaves a tombstone at once: if the placement never
        // counts here, a peer that hasn't heard may offer it later with
        // its post.
        if let Some(p) = &placed
            && gone
        {
            community_threads::entomb(tx, &community, p, now)?;
        }
        // A reply's text waits with it, and is held against it when the
        // reply is checked (6.2).
        let reply = ReplyFacts::of(id, &record);
        let text = match (&reply, beside) {
            (Some(_), Some(Came::Text(text))) => Some(text),
            _ => None,
        };
        // One that comes with none is taken only as a record its author
        // took back, by a delete that came before it (6.0b). Said before
        // anything waits, so a reply nobody can show holds no place in
        // the pending table.
        if let Some(r) = &reply
            && text.is_none()
            && !community_replies::taken_back(tx, r)?
        {
            bail!("a reply came without its text");
        }
        let text_json = text.map(serde_json::to_string).transpose()?;
        let waiting = Waiting {
            obj,
            id: &id,
            community: &community,
            record: &record,
            from,
            arrived,
            essential,
            beside: post.as_deref().or(text_json.as_deref()),
            // What the budget took room for (`Came::bytes`): a text by
            // its salt and its words, not as it's written out to wait.
            beside_bytes: match (&post, text) {
                (Some(post), _) => post.len(),
                (None, Some(text)) => text.bytes(),
                (None, None) => 0,
            },
        };
        if !missing.is_empty() {
            return waiting.park(self, tx, admission, missing, no_room);
        }

        // Step 4: whether its author may write it.
        if !record.body.is_founding() {
            let founding = stored(tx, &community.founding())?.context("unreachable: checked")?;
            ensure!(
                founding.community == community.to_string(),
                "{} isn't a community's founding record",
                community.fmt_short()
            );
        }
        let target = record.deletes();
        let target_row = match target {
            Some(t) => stored(tx, &t)?,
            None => None,
        };
        let poster = self.fixture_poster(&record.actor);
        eligible(tx, &record, &community, target_row.as_ref(), poster, now)?;
        // A node keeps the first delete of a placement it takes and
        // passes any other by: they all say the same thing (6.0g).
        if with_target
            && let Some(t) = &target
            && community_threads::delete_held(tx, t)?
        {
            return Ok(Outcome::Kept(Received::Unneeded, Freed::default()));
        }
        // A placement is taken on its authority in its first day, or on
        // two receipts that count (6.1). Until either, it waits for its
        // receipts as a record waits for its evidence.
        let shown = match &placed {
            Some(p) => {
                match community_placements::taking(tx, &community, p, with_post, arrived, now)? {
                    Taking::Shown => true,
                    Taking::Proved | Taking::Named => false,
                    Taking::Unproved => {
                        return waiting.park(self, tx, admission, Vec::new(), no_room);
                    }
                }
            }
            None => false,
        };
        // A reply: who may, under what, standing on what, carrying what,
        // and within its author's day (6.2, 6.0e). Missing proof leaves
        // it waiting; a date ahead or a full day leave it not held.
        let replied = match &reply {
            Some(r) => match community_replies::check(tx, &community, r, text, now)? {
                Checked::Take { standing, text } => Some((standing, text)),
                Checked::Wait(missing) => {
                    return waiting.park(self, tx, admission, missing, no_room);
                }
                Checked::NotHeld(why) => return Ok(Outcome::Undone(Received::NotHeld { why })),
            },
            None => None,
        };
        // A receipt: one a witness and four a placement, those whose
        // basis holds first, then the lowest IDs.
        let receipt = ReceiptFacts::of(id, &record);
        let mut in_place_of = None;
        let mut counts = false;
        if let Some(r) = &receipt {
            counts = community_placements::receipt_basis(tx, &community, r)? == BasisCheck::Holds;
            match community_placements::keeping(tx, r, counts)? {
                Keeping::Kept => {}
                Keeping::InPlaceOf(other) => in_place_of = Some(other),
                Keeping::NotKept => return Ok(Outcome::Undone(Received::Unneeded)),
            }
        }
        if let Some(v) = &voucher
            && !community_walk::admit(tx, &community, v)?
        {
            // Kept as displaced, so a voucher naming it is judged as on a
            // node that got it first.
            community_walk::keep_displaced(tx, &community, v)?;
            return Ok(Outcome::Refused(anyhow!(
                "its period already admits a lower ID of its issuer's for its subject"
            )));
        }

        // Checked: only now may it take room from copies and ordinary
        // records.
        let mut freed = Freed::default();
        if let Some(a) = admission {
            if a.check_only {
                return Ok(Outcome::Undone(no_room));
            }
            for c in &a.former {
                if let Some(gone) = remove_former_in(tx, &c.to_string())? {
                    freed.records.push((*c, gone));
                }
            }
            for (c, need) in &a.copies {
                let gone = release_copies_in(tx, c, *need, a.media_room, false)?;
                if gone.bytes < *need {
                    return Ok(Outcome::Undone(no_room));
                }
                freed.copies.push(gone);
            }
            // The community's records are asked for the room, as the
            // round's fit asks them (`GivesRoom`): discussion first, which
            // gives way to every other record (ADR 0049, 6.0d), then the
            // ordinary records, unless only discussion is asked.
            let ordinary = OrdinaryRecords {
                owner: a.owner.as_deref(),
                keep_owner: a.own,
            };
            for (c, need) in &a.removals {
                let talk = community_discussion::Discussion {
                    owner: a.owner.as_deref(),
                    half: a.halves.iter().find(|(h, _)| h == c).map_or(0, |(_, h)| *h),
                    now,
                };
                let said = talk.give(tx, &c.to_string(), *need)?.removed;
                let mut gone = said;
                if gone < *need && !a.only_discussion {
                    gone += ordinary.give(tx, &c.to_string(), *need - gone)?.removed;
                }
                if gone < *need {
                    return Ok(Outcome::Undone(no_room));
                }
                freed.records.push((*c, gone));
                if said > 0 {
                    freed.talk.push((*c, said));
                }
            }
        }

        let signed = serde_json::to_string(obj)?;
        // A reply older than this node keeps, in a thread its owner
        // opened: it counts as opened, in room and for as long as it's
        // held (ADR 0049, 6.4).
        let older = match (&reply, &replied) {
            (Some(r), Some(_)) => community_reading::opened_in(tx, r)?,
            _ => None,
        };
        // Discussion makes its own room, by its own rules, once the record
        // has passed its checks (ADR 0049, 6.0d): a reply by the part its
        // basis put it in, a declaration by what the reply waiting for it
        // claims, and a delete only for what it adds past the text it
        // takes away.
        if let Some(a) = admission
            && let Some(room) = &a.discussion
        {
            let talk = if let Some((standing, text)) = &replied {
                let size = signed.len() + text.as_ref().map_or(0, ReplyText::bytes);
                Some((Part::of(*standing), size as u64))
            } else if deletes_reply && let Some(t) = &target {
                let (part, frees) = community_replies::part_and_text(tx, t)?;
                (frees < signed.len() as u64).then(|| (part, signed.len() as u64 - frees))
            } else if evidence {
                // Whatever the reply waiting for it claims (the module's
                // "What waits is a newcomer's").
                Some((Part::Newcomers, signed.len() as u64))
            } else {
                None
            };
            // One of a line has the room that was made for all of it.
            if line.is_some() && talk.is_some_and(|(_, size)| size > room.free) {
                return Ok(Outcome::Undone(no_room));
            }
            // One that waited has the room it was left to wait in.
            if let Some((part, size)) = talk
                && !room.woken
                && line.is_none()
            {
                let author = record.actor.to_string();
                // The reply it's under doesn't go for it, nor the one it
                // deletes.
                let under = match (&reply, &target) {
                    (Some(r), _) => r.parent,
                    (None, target) => *target,
                }
                .map(|id| id.to_string());
                // A reply takes the place of no newer one of its author's
                // in the newcomers' part, nor does the declaration that a
                // reply waits for. A delete is held against none, nor is a
                // reply that another one here is under (6.0d, amended
                // 2026-12-30).
                let dated = if a.needed != Needed::No {
                    None
                } else if let Some(r) = &reply {
                    Some((r.published_ms, id.to_string()))
                } else if evidence {
                    community_level::newest_waiting_for(tx, &id.to_string())?
                } else {
                    None
                };
                let wants = Wants {
                    own: a.own,
                    dated: dated.as_ref().map(|(at, id)| (*at, id.as_str())),
                    older: older.as_deref(),
                    under: under.as_deref(),
                    ..Wants::of(part, &author, size)
                };
                let mut made = community_discussion::make_room(
                    tx,
                    &community,
                    &wants,
                    room,
                    a.owner.as_deref(),
                    now,
                )?;
                // A declaration with no room: the replies waiting for it are
                // its author's, and the last of them to come give it
                // theirs.
                if made.is_none()
                    && evidence
                    && let Some(gone) = community_discussion::give_waiting_for(
                        tx,
                        &id.to_string(),
                        size.saturating_sub(room.free),
                    )?
                {
                    community_level::note_newcomers_short(tx, &community.to_string())?;
                    made = Some(Freed {
                        records: vec![(community, gone)],
                        ..Freed::default()
                    });
                }
                match made {
                    Some(gone) => {
                        freed.records.extend(gone.records);
                        freed.copies.extend(gone.copies);
                    }
                    None => {
                        let c = community.to_string();
                        let mut freed = Freed::default();
                        let mut with_it = 0;
                        if evidence {
                            // The replies that waited for it go with it:
                            // all of them together don't make its room.
                            with_it = community_discussion::drop_waiting_for(tx, &id.to_string())?;
                            if with_it > 0 {
                                freed.records.push((community, with_it));
                            }
                        }
                        // Talk this node would keep, and can't: what has
                        // to be free before it lists again. A newcomer's
                        // is owed none, and offered again once there is.
                        match part {
                            _ if a.own => {}
                            Part::Members => {
                                community_discussion::note_short(tx, &c, from.as_ref(), size)?;
                            }
                            Part::Newcomers => {
                                community_discussion::newcomers_refused(
                                    tx, &community, room, with_it,
                                )?;
                            }
                        }
                        return Ok(Outcome::Kept(no_room, freed));
                    }
                }
            }
        }

        let scope = match record.body.scope() {
            KindScope::Is(scope) => Some(scope.as_str().to_string()),
            KindScope::SameAs(_) => target_row.as_ref().and_then(|t| t.scope.clone()),
        };
        let seq = next_seq(tx)?;
        // A placement's post is counted with it, and goes with it (6.0b).
        let bytes = signed.len() + post.as_ref().map_or(0, String::len);
        tx.execute(
            "INSERT INTO community_records
             (id, seq, community, kind, scope, actor, target, published_ms, received_ms, signed,
              bytes, evidence, with_target)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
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
                signed,
                bytes as i64,
                evidence,
                with_target
            ],
        )?;
        if let Some(p) = &placed {
            community_placements::stored_placement(tx, p, post.as_deref(), shown)?;
        }
        if let (Some(r), Some((standing, text))) = (&reply, &replied) {
            // The owner's own, which never goes: by whose node this is,
            // or as written here.
            let own = match admission.and_then(|a| a.owner.as_deref()) {
                Some(owner) => owner == r.author.to_string(),
                None => from.is_none(),
            };
            // Before it's stored: whether it was here once is gone after.
            if let (false, None, Some(text)) = (own, &older, text) {
                community_told::note_answer(tx, r, &text.text, now)?;
            }
            community_replies::stored(
                tx,
                r,
                *standing,
                text.as_ref(),
                signed.len(),
                older.is_some(),
                own,
                line.unwrap_or(false),
            )?;
        }
        // What it needs beyond its founding record, which stays while any
        // of the community's records do: none of these is removed while
        // this one is kept (ADR 0047 §4.5).
        for needs in record.dependencies() {
            if needs != community.founding() {
                tx.execute(
                    "INSERT OR IGNORE INTO community_deps (record, needs) VALUES (?1, ?2)",
                    params![id.to_string(), needs.to_string()],
                )?;
            }
        }
        // What it's kept with: here while it is too, and never essential
        // for it (ADR 0049, 6.0a). No kind names any before stage 6.1.
        for needs in record.kept_with() {
            tx.execute(
                "INSERT OR IGNORE INTO community_kept_with (record, needs) VALUES (?1, ?2)",
                params![id.to_string(), needs.to_string()],
            )?;
        }
        // Where it sits in its thread, for `path` and `thread` (6.0f).
        if let Some(place) = record.place() {
            tx.execute(
                "INSERT OR IGNORE INTO community_places (id, thread, parent)
                 VALUES (?1, ?2, ?3)",
                params![
                    id.to_string(),
                    place.thread.to_string(),
                    place.parent.to_string()
                ],
            )?;
        }
        if let Some(v) = &voucher {
            community_walk::stored(tx, &community, v)?;
        }
        if let Some(r) = RecognitionFacts::of(id, &record) {
            community_standing::keep_recognition(tx, &community, &r)?;
        }
        if let Some(s) = SponsorshipFacts::of(id, &record) {
            super::community_asking::keep_sponsored(tx, &s)?;
            community_told::note_sponsored(tx, &s, now)?;
        }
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
                let seq = next_seq(tx)?;
                tx.execute(
                    "UPDATE community_records SET scope = ?1, seq = ?2 WHERE id = ?3",
                    params![scope, seq, delete],
                )?;
            }
        }
        update_views(
            tx,
            &id,
            &record,
            &community,
            scope.as_deref(),
            published_ms,
            seq,
        )?;
        // A placement's post and files are kept while its author's
        // chain in the thread ends in it and the post isn't deleted
        // (6.1, 6.3): read again from every link she has here.
        if let Some(p) = &placed {
            let thread = p.thread().to_string();
            match gone {
                true => community_threads::mark_deleted(tx, &community, &thread, &p.author, now)?,
                false => community_threads::settle(tx, &community, &thread, &p.author.to_string())?,
            }
        }
        // A withdrawal: the post beside the placements before it goes.
        if let Some(w) = WithdrawalFacts::of(id, &record)
            && let Some((thread, author)) = community_threads::thread_of(tx, &w.placement)?
        {
            community_threads::settle(tx, &community, &thread, &author)?;
        }
        // A delete of a placement, its author's own or carried: the post
        // is deleted from the thread, for good.
        if with_target
            && let Some(t) = &target
            && let Some((thread, author)) = community_threads::thread_of(tx, t)?
        {
            community_threads::mark_deleted(tx, &community, &thread, &author.parse()?, now)?;
        }
        // A closure or a reopening: the thread's chain is read again.
        if let Some(link) = ClosingLink::of(id, &record) {
            let out = community_threads::closing_stored(tx, &community, &link, now)?;
            if out > 0 {
                debug!(%community, out, "replies let go: their thread was closed at their date");
            }
        }
        if let Some(r) = &receipt {
            if let Some(other) = in_place_of {
                super::community_budget::remove_record(
                    tx,
                    &community.to_string(),
                    &other.to_string(),
                )?;
            }
            community_placements::stored_receipt(tx, r, counts)?;
            if counts {
                community_placements::confirm(tx, &community, &r.placement)?;
            }
        }
        // A delete back again: its tombstone isn't needed.
        if let Some(t) = target {
            community_discussion::disentomb(tx, &t.to_string(), &record.actor.to_string())?;
            tx.execute(
                "DELETE FROM community_tombstones
                 WHERE community = ?1 AND target = ?2 AND actor = ?3",
                params![
                    community.to_string(),
                    t.to_string(),
                    record.actor.to_string()
                ],
            )?;
        }
        Ok(Outcome::Kept(Received::Stored { woke: 0 }, freed))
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
            ready.extend(take_pending(&tx, &w)?);
        }
        tx.commit()?;
        Ok(ready)
    }

    /// Drops records that have waited 20 minutes. The periodic check calls
    /// this, and so does each record's arrival.
    pub(crate) fn expire_community_pending(&self, now: i64) -> Result<usize> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let mut log = self.standing_log().batch();
        if log.on {
            let gone: Vec<(String, String, Option<String>, i64)> = tx
                .prepare(
                    "SELECT id, community, from_node, arrived_ms FROM community_pending
                     WHERE arrived_ms <= ?1",
                )?
                .query_map(params![now - PENDING_FOR_MS], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })?
                .collect::<rusqlite::Result<_>>()?;
            for (id, community, from, arrived_ms) in gone {
                if let (Ok(id), Ok(community)) = (id.parse(), community.parse()) {
                    log.push(|| crate::standing_events::StandingEvent::WaitedOut {
                        id,
                        community,
                        from: from.and_then(|f| f.parse().ok()),
                        arrived_ms,
                        at_ms: now,
                    });
                }
            }
        }
        let gone: Vec<(String, Option<String>, String)> = tx
            .prepare_cached(
                "DELETE FROM community_pending WHERE arrived_ms <= ?1
                 RETURNING id, from_node, signed",
            )?
            .query_map(params![now - PENDING_FOR_MS], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let expired = gone.len();
        if expired > 0 {
            tx.execute(
                "DELETE FROM community_waits
                 WHERE waiting NOT IN (SELECT id FROM community_pending)",
                [],
            )?;
            // What it waited for didn't come from the peer that sent it:
            // that peer's list passes it from here (ADR 0049, 6.0f), or
            // it would be fetched and waited for again every round.
            tx.execute(
                "DELETE FROM community_passed WHERE at_ms <= ?1",
                params![now - PASSED_FOR_MS],
            )?;
            for (id, from, signed) in &gone {
                if let Some(from) = from
                    && passed_once_waited_out(signed)
                {
                    tx.execute(
                        "INSERT OR REPLACE INTO community_passed (peer, id, at_ms)
                         VALUES (?1, ?2, ?3)",
                        params![from, id, now],
                    )?;
                }
            }
        }
        tx.commit()?;
        self.standing_log().keep(log);
        Ok(expired)
    }

    /// Whether `id` waited out its 20 minutes after `peer` sent it, within
    /// the last hour: `peer`'s list passes it (ADR 0049, 6.0f).
    pub(crate) fn community_waited_out(
        &self,
        peer: &EndpointId,
        id: &ObjectId,
        now: i64,
    ) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT 1 FROM community_passed WHERE peer = ?1 AND id = ?2 AND at_ms > ?3",
            )?
            .query_row(
                params![peer.to_string(), id.to_string(), now - PASSED_FOR_MS],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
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

    /// A community's live records, in this node's order of arrival: none
    /// while it catches up after its records were removed (ADR 0047 §4.5),
    /// so nothing a removed delete took back shows before the delete is
    /// here again.
    pub(crate) fn community_live(&self, community: &CommunityId) -> Result<Vec<ObjectId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id FROM community_live WHERE community = ?1
               AND community NOT IN (SELECT community FROM community_catch_up)
             ORDER BY seq",
        )?;
        let ids = stmt
            .query_map(params![community.to_string()], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ids.into_iter().map(|id| id.parse()).collect()
    }

    /// What this node may serve in `community` and `scope` after `after`, by
    /// `seq`, at most `limit` (ADR 0045 §2.4). The node asks through
    /// `community_ids_by`; this is the tests' short form.
    #[cfg(test)]
    pub(crate) fn community_ids(
        &self,
        community: &CommunityId,
        scope: Scope,
        after: u64,
        limit: usize,
    ) -> Result<Vec<HeldRecord>> {
        self.community_ids_by(community, scope, after, limit, None, None)
    }

    /// `community_ids`, of `author`'s records alone if given: `osp-sim`'s
    /// node that serves only its owner's (`SimSettings::serve_own_only`).
    ///
    /// Discussion is listed with each record's author and date (ADR 0049,
    /// 6.0f), and with `since`, only records dated after it and deletes of
    /// such records. `since` is read for no other scope.
    pub(crate) fn community_ids_by(
        &self,
        community: &CommunityId,
        scope: Scope,
        after: u64,
        limit: usize,
        author: Option<&iroh::PublicKey>,
        since: Option<i64>,
    ) -> Result<Vec<HeldRecord>> {
        use rusqlite::types::Value;
        let conn = self.conn();
        let after = match (scope, since) {
            (Scope::Discussion, Some(since)) if after == 0 => {
                discussion_from(&conn, &community.to_string(), since)?
            }
            _ => i64::try_from(after).unwrap_or(i64::MAX),
        };
        let mut args = vec![
            Value::Text(community.to_string()),
            Value::Text(scope.as_str().to_string()),
            Value::Integer(after),
            Value::Integer(limit as i64),
        ];
        if scope == Scope::Discussion {
            args.push(author.map_or(Value::Null, |a| Value::Text(a.to_string())));
            args.push(since.map_or(Value::Null, Value::Integer));
            let mut stmt = conn.prepare_cached(&discussion_ids_sql())?;
            return stmt
                .query_map(rusqlite::params_from_iter(args), hinted)?
                .collect::<rusqlite::Result<Vec<_>>>()?
                .into_iter()
                .map(held_record)
                .collect();
        }
        if let Some(a) = author {
            args.push(Value::Text(a.to_string()));
        }
        let mut stmt = conn.prepare_cached(&servable_ids_sql(author.is_some()))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(args), |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(seq, id, kind)| Ok(HeldRecord::bare(seq.max(0) as u64, id.parse()?, kind)))
            .collect()
    }

    /// The records above `record` in its thread that this node may serve
    /// (ADR 0049, 6.0f): from the one it's under up to the thread's top,
    /// nearest first, at most `limit`, and whether the path goes on past
    /// them. Each is found by its key, a step a record: nothing is kept of
    /// a thread's ancestry but each record's own place. The path ends
    /// early at a record this node doesn't hold or may not serve. Empty
    /// if `record` isn't held here.
    pub(crate) fn community_path(
        &self,
        community: &CommunityId,
        record: &ObjectId,
        limit: usize,
    ) -> Result<(Vec<HeldRecord>, bool)> {
        let conn = self.conn();
        let mut above = conn.prepare_cached(
            "SELECT p.parent FROM community_places p
             JOIN community_records r ON r.id = p.id
             WHERE p.id = ?1 AND r.community = ?2",
        )?;
        let mut entry = conn.prepare_cached(&format!(
            "SELECT r.seq, r.id, r.kind, r.actor, r.published_ms, r.target
             FROM community_records r
             WHERE r.id = ?1 AND r.community = ?2 AND {SERVABLE}"
        ))?;
        let mut path = Vec::new();
        let mut at = record.to_string();
        loop {
            let Some(parent) = above
                .query_row(params![at, community.to_string()], |r| {
                    r.get::<_, String>(0)
                })
                .optional()?
            else {
                // The thread's top, which sits under nothing.
                return Ok((path, false));
            };
            let Some(row) = entry
                .query_row(params![parent, community.to_string()], hinted)
                .optional()?
            else {
                return Ok((path, false));
            };
            if path.len() == limit {
                return Ok((path, true));
            }
            path.push(held_record(row)?);
            at = parent;
        }
    }

    /// One thread's records that this node may serve, whatever their
    /// date, in the order it stored them after `after`, at most `limit`
    /// (ADR 0049, 6.0f). The thread's top isn't among them: it sits in no
    /// thread but its own. Read from the thread's places, each record by
    /// its key (`CROSS JOIN` keeps SQLite to that order): the work is the
    /// thread's size, not the community's.
    pub(crate) fn community_thread(
        &self,
        community: &CommunityId,
        thread: &ObjectId,
        after: u64,
        limit: usize,
    ) -> Result<Vec<HeldRecord>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT r.seq, r.id, r.kind, r.actor, r.published_ms, r.target
             FROM community_places p CROSS JOIN community_records r ON r.id = p.id
             WHERE p.thread = ?1 AND r.community = ?2 AND r.seq > ?3 AND {SERVABLE}
             ORDER BY r.seq LIMIT ?4"
        ))?;
        stmt.query_map(
            params![
                thread.to_string(),
                community.to_string(),
                i64::try_from(after).unwrap_or(i64::MAX),
                limit as i64
            ],
            hinted,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .map(held_record)
        .collect()
    }

    /// The delete that travels beside `id` in a `get` answer (ADR 0049,
    /// 6.0g): its author's, if `id` is a structure record of `community`
    /// that was deleted. The first this node stored, if it holds several.
    /// A delete has a scope only once its record is here, in its own
    /// community and by its own author's hand (step 4), so one with a
    /// scope is looked up by what it deletes alone.
    pub(crate) fn community_delete_beside(
        &self,
        community: &CommunityId,
        id: &ObjectId,
    ) -> Result<Option<SignedObject>> {
        let json: Option<String> = self
            .conn()
            .prepare_cached(&format!(
                "SELECT d.signed FROM community_records d
                 WHERE d.target = ?1 AND d.kind = 'delete' AND d.scope IS NOT NULL
                   AND EXISTS (SELECT 1 FROM community_records r
                               WHERE r.id = d.target AND r.community = ?2
                                 AND ((r.kind IN ({STRUCTURE_KINDS}) AND r.actor = d.actor)
                                      OR (r.kind = 'placement'
                                          AND (r.actor = d.actor OR d.with_target))))
                 ORDER BY d.seq LIMIT 1"
            ))?
            .query_row(params![id.to_string(), community.to_string()], |r| r.get(0))
            .optional()?;
        json.map(|j| serde_json::from_str(&j).context("corrupt community record"))
            .transpose()
    }

    /// `id` as signed, if it's in `community` and this node may serve it.
    pub(crate) fn community_servable(
        &self,
        community: &CommunityId,
        id: &ObjectId,
    ) -> Result<Option<SignedObject>> {
        let json: Option<String> = self
            .conn()
            .query_row(
                &servable_one_sql(),
                params![id.to_string(), community.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        json.map(|j| serde_json::from_str(&j).context("corrupt community record"))
            .transpose()
    }

    /// Whether `id` is stored or waits in the pending table: either way,
    /// sync needn't fetch it again.
    pub(crate) fn community_has(&self, id: &ObjectId) -> Result<bool> {
        Ok(self.community_stored(id)? || is_pending(&self.conn(), id)?)
    }

    /// Whether `id` waits in the pending table.
    pub(crate) fn community_pending(&self, id: &ObjectId) -> Result<bool> {
        is_pending(&self.conn(), id)
    }

    /// Whether a record that waits in the pending table waits for `id`.
    pub(crate) fn community_awaited(&self, id: &ObjectId) -> Result<bool> {
        awaited(&self.conn(), id)
    }

    /// The record that `id`, waiting in the pending table, sits under, if
    /// that record isn't stored: `id` is a structure record that waits for
    /// its parent, and the path above it is what sync asks for (ADR 0049,
    /// 6.0f). None if `id` doesn't wait, sits under nothing, or waits only
    /// for its evidence.
    pub(crate) fn community_waits_under(&self, id: &ObjectId) -> Result<Option<ObjectId>> {
        let conn = self.conn();
        let signed: Option<String> = conn
            .prepare_cached("SELECT signed FROM community_pending WHERE id = ?1")?
            .query_row(params![id.to_string()], |r| r.get(0))
            .optional()?;
        let Some(signed) = signed else {
            return Ok(None);
        };
        let obj: SignedObject = serde_json::from_str(&signed).context("corrupt pending record")?;
        let Ok(Payload::Community(record)) = obj.stored_payload() else {
            return Ok(None);
        };
        let Some(under) = sits_under(*id, &record) else {
            return Ok(None);
        };
        Ok((!has_record(&conn, &under)?).then_some(under))
    }

    /// This node's community epoch (§2.4).
    pub(crate) fn community_epoch(&self) -> Result<String> {
        Ok(self
            .conn()
            .prepare_cached("SELECT epoch FROM community_state")?
            .query_row([], |r| r.get(0))?)
    }

    /// Picks a new epoch, as a rebuild of the community tables would, so
    /// peers list from the start (§2.4). Removing records picks none (ADR
    /// 0049, 6.0f).
    #[cfg(feature = "community-fixtures")]
    pub(crate) fn new_community_epoch(&self) -> Result<()> {
        self.conn().execute(
            "UPDATE community_state SET epoch = lower(hex(randomblob(16)))",
            [],
        )?;
        Ok(())
    }

    /// Whether `id` is stored.
    pub(crate) fn community_stored(&self, id: &ObjectId) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT 1 FROM community_records WHERE id = ?1",
                params![id.to_string()],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// Where this node's pull from `peer` in `community` and `scope` got to,
    /// and in which of the peer's epochs.
    pub(crate) fn community_cursor(
        &self,
        peer: &EndpointId,
        community: &CommunityId,
        scope: Scope,
    ) -> Result<Option<(u64, String)>> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT after_seq, epoch FROM community_cursors
                 WHERE peer = ?1 AND community = ?2 AND scope = ?3",
            )?
            .query_row(
                params![peer.to_string(), community.to_string(), scope.as_str()],
                |r| Ok((r.get::<_, i64>(0)?.max(0) as u64, r.get(1)?)),
            )
            .optional()?)
    }

    /// How far `peer`'s list of `community`'s `scope` was tried already,
    /// in the epoch its cursor is in: the cursor itself, or further when
    /// the cursor waits behind a record that waits
    /// (`set_discussion_cursor`).
    pub(crate) fn community_tried(
        &self,
        peer: &EndpointId,
        community: &CommunityId,
        scope: Scope,
    ) -> Result<u64> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT tried_seq FROM community_cursors
                 WHERE peer = ?1 AND community = ?2 AND scope = ?3",
            )?
            .query_row(
                params![peer.to_string(), community.to_string(), scope.as_str()],
                |r| Ok(r.get::<_, i64>(0)?.max(0) as u64),
            )
            .optional()?
            .unwrap_or(0))
    }

    /// Notes where this node's pull from `peer` in `community` and `scope`
    /// got to, in the peer's `epoch`. Discussion's is noted with more
    /// beside it (`set_discussion_cursor`).
    pub(crate) fn set_community_cursor(
        &self,
        peer: &EndpointId,
        community: &CommunityId,
        scope: Scope,
        after: u64,
        epoch: &str,
    ) -> Result<()> {
        // Only while subscribed: a pull that ends after an unsubscription
        // leaves no cursor behind.
        self.conn()
            .prepare_cached(
                "INSERT INTO community_cursors (peer, community, scope, after_seq, epoch)
                 SELECT ?1, ?2, ?3, ?4, ?5
                 WHERE EXISTS (SELECT 1 FROM community_subscriptions WHERE community = ?2)
                 ON CONFLICT (peer, community, scope)
                 DO UPDATE SET after_seq = excluded.after_seq, epoch = excluded.epoch",
            )?
            .execute(params![
                peer.to_string(),
                community.to_string(),
                scope.as_str(),
                i64::try_from(after).unwrap_or(i64::MAX),
                epoch
            ])?;
        Ok(())
    }
}

/// Which of `community_records r` a node may serve: one of a community it
/// subscribes to, actively (ADR 0047 §4.1: paused or not subscribed, it
/// answers as for a community it doesn't have); of an open kind (ADR 0045
/// §2.2, "who may read from a node"); and either live or one of its author's
/// deletes, which have a scope only once their target is here (§2.3). A
/// deleted record, an early delete and another's delete are kept but never
/// served. A membership voucher is served once its walk found it valid
/// (ADR 0048 §5.2), and a membership withdrawal or reactivation is open to
/// anyone (§5.3), as are nominations and Writer recognitions, acceptances
/// and resignations (§5.4), and sponsorships and their withdrawals (§5.5);
/// declarations, moderation and the rest of administration
/// stay closed until their stages. A delete is read as its
/// target is, which is never a closed kind: a declaration can't be deleted,
/// and other closed kinds are refused on intake. While a community catches up after its
/// records were removed (ADR 0047 §4.5), only its founding record is
/// served, which others check theirs against and which lets nothing
/// deleted back.
///
/// A voucher's walk is looked up by its own ID, the walk table's key. Asked
/// as `r.id IN (SELECT id FROM community_walk WHERE verdict = 'valid')`,
/// SQLite read the whole walk table for every record it served: at 30,000
/// vouchers a `get` of 100 took seconds, past a peer's wait, so a newcomer
/// to a community of 1,000 members could take none of them (5.6's size
/// trial, 2026-12-19). The verdicts served are the same.
///
/// A placement is served while this node shows it (ADR 0049, 6.1): it's
/// confirmed, or was taken on its authority in its first day and its 72
/// hours aren't over. So is one a held placement names in `after`: a
/// record is served only with what it's kept with, so whoever is offered
/// the later one can take the earlier from the same peer. Its receipts
/// are served once this node has found that they count, whether or not
/// the placement is shown, so one that comes late still reaches the
/// nodes that hold the placement; a node that doesn't passes it by.
///
/// A structure record that its author deleted is still served (ADR 0049,
/// 6.0b; change 7): the record says who wrote, when and under what, and
/// the thread keeps its shape. Its content isn't: a `get` sends the
/// delete beside it instead (`community_delete_beside`). The only
/// structure kinds are the reply (6.2) and the tests' `fixture_remark`
/// (`STRUCTURE_KINDS`, which the clause repeats: it's a constant).
pub(super) const SERVABLE: &str =
    "r.kind IN ('delete', 'fixture_founding', 'fixture_note', 'fixture_remark', 'reply',
                'membership_voucher',
                'membership_withdrawal', 'membership_reactivation', 'nomination',
                'writer_recognition', 'writer_acceptance', 'writer_resignation',
                'sponsorship', 'sponsorship_withdrawal', 'placement', 'receipt',
                'placement_withdrawal', 'thread_closure', 'thread_reopening')
    AND (r.kind != 'membership_voucher'
         OR EXISTS (SELECT 1 FROM community_walk w
                    WHERE w.id = r.id AND w.verdict = 'valid'))
    AND (r.kind != 'placement'
         OR EXISTS (SELECT 1 FROM community_placements p
                    WHERE p.id = r.id AND (p.confirmed OR p.shown))
         OR EXISTS (SELECT 1 FROM community_kept_with k
                    JOIN community_placements q ON q.id = k.record
                    WHERE k.needs = r.id)
         OR EXISTS (SELECT 1 FROM community_kept_with k
                    JOIN community_kept_with k2 ON k2.needs = k.record
                    JOIN community_placements q ON q.id = k2.record
                    WHERE k.needs = r.id))
    AND (r.kind != 'placement_withdrawal'
         OR EXISTS (SELECT 1 FROM community_kept_with k
                    JOIN community_placements p ON p.id = k.needs
                    WHERE k.record = r.id AND (p.confirmed OR p.shown))
         OR EXISTS (SELECT 1 FROM community_kept_with k
                    JOIN community_placements q ON q.id = k.record
                    WHERE k.needs = r.id))
    AND (r.kind != 'receipt'
         OR EXISTS (SELECT 1 FROM community_receipts c
                    WHERE c.id = r.id AND c.counts = 1))
    AND r.community IN (SELECT community FROM community_subscriptions WHERE state = 'active')
    AND (r.id = r.community
         OR (r.community NOT IN (SELECT community FROM community_catch_up)
             AND (r.id IN (SELECT id FROM community_live)
                  OR (r.kind = 'delete' AND r.scope IS NOT NULL)
                  OR (r.kind = 'placement'
                      AND EXISTS (SELECT 1 FROM community_placements p
                                  WHERE p.id = r.id AND p.gone_ms IS NOT NULL))
                  OR (r.kind IN ('fixture_remark', 'reply')
                      AND EXISTS (SELECT 1 FROM community_records d
                                  WHERE d.target = r.id AND d.kind = 'delete'
                                    AND d.actor = r.actor AND d.scope IS NOT NULL)))))";

/// The structure kinds of discussion, as SQL's list (ADR 0049, 6.0b):
/// records that carry no content of their own, so that a delete takes
/// the content and leaves the record. The reply is one (6.2). A
/// placement is one too from 6.3, with rules of its own: its delete may
/// be carried, so it's found by the mark on the placement and not by who
/// signed (`community_threads`), here and in `SERVABLE`.
const STRUCTURE_KINDS: &str = "'fixture_remark', 'reply'";

/// Whether `community_records r` is a participation declaration this
/// node serves by its ID, as evidence (ADR 0049, 6.2; change 8): a held
/// reply names it. It's never listed, so there's no list of a community's
/// subscribers to read, only the authors of replies, who are public by
/// replying.
const SERVABLE_AS_EVIDENCE: &str = "(r.kind = 'participation'
    AND r.community IN (SELECT community FROM community_subscriptions WHERE state = 'active')
    AND r.community NOT IN (SELECT community FROM community_catch_up)
    AND EXISTS (SELECT 1 FROM community_kept_with k
                JOIN community_replies q ON q.id = k.record
                WHERE k.needs = r.id))";

/// The query `community_servable` runs: `?1` the record, `?2` its
/// community.
pub(super) fn servable_one_sql() -> String {
    format!(
        "SELECT r.signed FROM community_records r
         WHERE r.id = ?1 AND r.community = ?2 AND (({SERVABLE}) OR {SERVABLE_AS_EVIDENCE})"
    )
}

/// The query `community_ids_by` runs: `?1` the community, `?2` the scope,
/// `?3` the `seq` to list after, `?4` the most rows, and `?5` the author if
/// `by_author`.
pub(super) fn servable_ids_sql(by_author: bool) -> String {
    let by = if by_author { "AND r.actor = ?5" } else { "" };
    format!(
        "SELECT r.seq, r.id, r.kind FROM community_records r
         WHERE r.community = ?1 AND r.scope = ?2 AND r.seq > ?3 AND {SERVABLE} {by}
         ORDER BY r.seq LIMIT ?4"
    )
}

/// The query `community_ids_by` runs for discussion: `servable_ids_sql`'s
/// parameters, then `?5` the author or null for any, and `?6` the date to
/// list after or null for all. Each row has its author and date as well,
/// and a delete's the record it deletes.
///
/// With a date, a record is listed if it's dated after it. So is a delete
/// dated after it, whatever the date of the record it deletes: a node
/// may hold a record older than its horizon as the context of a newer
/// one, and must hear when its author takes it back (ADR 0049, 6.0g). The
/// asking node passes by the deletes of records it doesn't hold, so this
/// costs it a line for each delete signed since its horizon, and nothing
/// older is listed. A delete dated before `?6` is listed if the record it
/// deletes is dated after: no honest author signs one, and it's taken
/// with that record all the same.
pub(super) fn discussion_ids_sql() -> String {
    format!(
        "SELECT r.seq, r.id, r.kind, r.actor, r.published_ms, r.target
         FROM community_records r
         WHERE r.community = ?1 AND r.scope = ?2 AND r.seq > ?3 AND {SERVABLE}
           AND (?5 IS NULL OR r.actor = ?5)
           AND (?6 IS NULL
                OR r.published_ms > ?6
                OR (r.kind = 'delete'
                    AND EXISTS (SELECT 1 FROM community_records t
                                WHERE t.id = r.target AND t.published_ms > ?6)))
         ORDER BY r.seq LIMIT ?4"
    )
}

/// Of the records of community `?1` dated after `?2`, the first `?3` by
/// their dates: how many there are, and the first place in the list that
/// one of them has, or a delete of one. No more rows than that are read,
/// by the index on dates.
const DATED_AFTER: &str = "
    SELECT COUNT(*), MIN(first) FROM (
        SELECT MIN(t.seq, COALESCE((SELECT MIN(d.seq) FROM community_records d
                                    WHERE d.target = t.id), t.seq)) AS first
        FROM community_records t
        WHERE t.community = ?1 AND t.published_ms > ?2
        LIMIT ?3)";

/// The first record dated after `?2`, or delete of one, among the first
/// `?3` places of the discussion list of community `?1`, if there's one.
const DATED_AFTER_NEAR_THE_START: &str = "
    SELECT r.seq FROM community_records r
    WHERE r.community = ?1 AND r.scope = 'discussion'
      AND r.seq < ?3 + (SELECT MIN(seq) FROM community_records
                        WHERE community = ?1 AND scope = 'discussion')
      AND (r.published_ms > ?2
           OR EXISTS (SELECT 1 FROM community_records t
                      WHERE t.id = r.target AND t.published_ms > ?2))
    ORDER BY r.seq LIMIT 1";

/// Where a list of discussion begins that's asked for from its start, for
/// what's dated after `since`: the `seq` to list after. It's just before
/// the first record dated after it, or before a delete of such a record,
/// which is listed with it. All that comes before would be read by
/// `discussion_ids_sql` and left out. No record is dated later than it was
/// stored, so what's read from there on came since that date.
///
/// It's looked for from both sides in turn, each time further: among all
/// that's dated after `since`, by the index on dates, and from the list's
/// start on. So finding it costs a few times the cheaper of the two. A long
/// history before the date doesn't make a request costly, and neither does
/// a long list after it (ADR 0052: what a request costs depends on what it
/// asks for).
pub(super) fn discussion_from(conn: &Connection, community: &str, since: i64) -> Result<i64> {
    let mut rows: i64 = 100;
    loop {
        let (dated, first): (i64, Option<i64>) = conn
            .prepare_cached(DATED_AFTER)?
            .query_row(params![community, since, rows], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        if dated < rows {
            // Those are all of them.
            return Ok(first.map_or(i64::MAX, |seq| seq - 1));
        }
        let near: Option<i64> = conn
            .prepare_cached(DATED_AFTER_NEAR_THE_START)?
            .query_row(params![community, since, rows], |r| r.get(0))
            .optional()?;
        if let Some(seq) = near {
            return Ok(seq - 1);
        }
        rows = rows.saturating_mul(4);
    }
}

/// A list's row with its hints: `seq`, ID, kind, author, date, and for a
/// delete the record it deletes.
type Hinted = (i64, String, String, String, i64, Option<String>);

fn hinted(r: &rusqlite::Row) -> rusqlite::Result<Hinted> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
    ))
}

fn held_record((seq, id, kind, author, published_ms, target): Hinted) -> Result<HeldRecord> {
    Ok(HeldRecord {
        seq: seq.max(0) as u64,
        id: id.parse()?,
        kind,
        author: Some(author.parse()?),
        published_ms: Some(published_ms),
        target: target.map(|t| t.parse()).transpose()?,
    })
}

/// Whether a record that waited out its 20 minutes is passed from then on
/// in the list of the peer that sent it (ADR 0049, 6.0f): one of
/// discussion's, whose evidence a peer may never have, or a delete, which
/// may wait for a record that never comes (6.0g). So is a placement that
/// waited for receipts this node couldn't count, and a receipt whose
/// placement or vouchers didn't come (6.1): the proof of an old placement
/// may be gone from every peer, and waited for round after round it would
/// stop that peer's list of posts for good. Any other record is
/// listed and fetched again, as before: what it waits for is essential on
/// the peer that holds it, so it comes.
fn passed_once_waited_out(signed: &str) -> bool {
    let Ok(obj) = serde_json::from_str::<SignedObject>(signed) else {
        return false;
    };
    match obj.stored_payload() {
        Ok(Payload::Community(record)) => {
            record.deletes().is_some()
                || record.body.scope() == KindScope::Is(Scope::Discussion)
                || [
                    community_placements::PLACEMENT,
                    community_placements::RECEIPT,
                    community_threads::WITHDRAWAL,
                    community_threads::CLOSURE,
                    community_threads::REOPENING,
                ]
                .contains(&record.body.kind())
        }
        _ => false,
    }
}

/// Kinds no delete takes back: a declaration is ended by a withdrawal, a
/// voucher runs to its expiry (ADR 0048 §5.2), and leaving and rejoining are
/// ended only by the next link (§5.3). A delete of one is refused, and one
/// that came first counts for nothing.
/// A Writer recognition, its acceptance and resignation are ended only by
/// what the rules say (§5.4): nobody takes back an offer, a yes or a no.
/// A sponsor changes their mind with a withdrawal, never a delete (§5.5).
/// A receipt says what a node saw, and nothing takes that back (ADR 0049,
/// rights). Nor is a placement's withdrawal taken back: the post is put
/// back with a new placement. A closure is ended by a reopening, and a
/// reopening by the next closure (6.3). A placement can be deleted, by
/// its author or by anyone with the post's own signed delete.
const UNDELETABLE: [&str; 14] = [
    "participation",
    "withdrawal",
    community_walk::VOUCHER,
    MEMBERSHIP_WITHDRAWAL,
    MEMBERSHIP_REACTIVATION,
    WRITER_RECOGNITION,
    "writer_acceptance",
    "writer_resignation",
    SPONSORSHIP,
    SPONSORSHIP_WITHDRAWAL,
    community_placements::RECEIPT,
    community_threads::WITHDRAWAL,
    community_threads::CLOSURE,
    community_threads::REOPENING,
];
const SPONSORSHIP: &str = "sponsorship";
const SPONSORSHIP_WITHDRAWAL: &str = "sponsorship_withdrawal";
const WRITER_RECOGNITION: &str = "writer_recognition";
const MEMBERSHIP_WITHDRAWAL: &str = "membership_withdrawal";
const MEMBERSHIP_REACTIVATION: &str = "membership_reactivation";

/// Whether a record of `kind` can be taken back by a delete.
fn deletable(kind: &str) -> bool {
    !UNDELETABLE.contains(&kind)
}

/// What the checking path made of a record in the caller's transaction.
pub(super) enum Outcome {
    /// What it wrote is to be kept: the record is stored or waits, or is
    /// neither and something was noted for it.
    Kept(Received, Freed),
    /// What it wrote is to be undone.
    Undone(Received),
    /// It's refused, and what it wrote is to be kept.
    Refused(anyhow::Error),
}

/// How a record came out of the pending table to be checked again.
#[derive(Clone, Copy)]
pub(super) enum TakenUp {
    /// A record it waited for was stored.
    Woken,
    /// A round looked at it again, with nothing new come for it.
    Retried,
}

/// A record let through from the pending table.
pub(super) struct Ready {
    pub obj: SignedObject,
    pub from: Option<EndpointId>,
    pub arrived_ms: i64,
    /// What came beside it: a placement's post, a reply's text.
    pub beside: Option<Came>,
    /// For a record of discussion, the room it was given when it came.
    parked: Option<Parked>,
}

/// Takes the row `id` out of the pending table, if it's there.
pub(super) fn take_pending(tx: &Transaction, id: &str) -> Result<Option<Ready>> {
    type Row = (Option<String>, i64, String, Option<String>, Option<String>);
    let row: Option<Row> = tx
        .query_row(
            "DELETE FROM community_pending WHERE id = ?1
             RETURNING from_node, arrived_ms, signed, beside, room",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((from, arrived_ms, signed, beside, room)) = row else {
        return Ok(None);
    };
    let parked = room
        .map(|r| serde_json::from_str(&r).context("corrupt room beside a pending record"))
        .transpose()?;
    let obj: SignedObject = serde_json::from_str(&signed).context("corrupt pending record")?;
    let is_reply = matches!(
        obj.stored_payload(),
        Ok(Payload::Community(record)) if matches!(record.body, CommunityBody::Reply(_))
    );
    let beside = match beside {
        Some(b) if is_reply => Some(Came::Text(
            serde_json::from_str(&b).context("corrupt text beside a pending reply")?,
        )),
        Some(b) => Some(Came::Post(
            serde_json::from_str(&b).context("corrupt post beside a pending record")?,
        )),
        None => None,
    };
    Ok(Some(Ready {
        obj,
        from: from.map(|f| f.parse()).transpose()?,
        arrived_ms,
        beside,
        parked,
    }))
}

/// A record that has to wait, and what's kept of it meanwhile.
struct Waiting<'a> {
    obj: &'a SignedObject,
    id: &'a ObjectId,
    community: &'a CommunityId,
    record: &'a CommunityRecord,
    from: Option<EndpointId>,
    arrived: i64,
    essential: bool,
    /// What came beside it, a placement's post or a reply's text, as
    /// JSON.
    beside: Option<&'a str>,
    /// The bytes that takes of the node's room, as the budget counted
    /// them when it took room for the record.
    beside_bytes: usize,
}

impl Waiting<'_> {
    /// Has the record wait in the pending table for `missing`, within the
    /// table's limits and in room it has as it is. A placement that waits
    /// for its receipts names none: nothing that's stored wakes it, and
    /// it's looked at again when a receipt comes to wait for it and each
    /// round (ADR 0049, 6.1).
    fn park(
        self,
        db: &Db,
        tx: &Transaction,
        admission: Option<&Admission>,
        missing: Vec<ObjectId>,
        no_room: Received,
    ) -> Result<Outcome> {
        // Not by itself out of a line that's stored whole or not at all
        // (`community_line`).
        if admission.is_some_and(|a| matches!(a.needed, Needed::Line { .. })) {
            return Ok(Outcome::Undone(Received::Waiting { missing }));
        }
        // Counted as the budget counted it, and as it will be once
        // stored: a waiting reply's text written out is a few bytes more
        // than its salt and words, and counted that way a community with
        // many waiting went over the room taken for them.
        let signed = serde_json::to_string(self.obj)?;
        let bytes = signed.len() + self.beside_bytes;
        // One that whoever asks has in hand takes nobody's place to wait,
        // if it can be stored as soon as what it lacks has come. If that
        // finds no room, what made way for it would have gone for nothing,
        // and the next list would bring it back.
        if let Some(a) = admission
            && a.in_hand
            && let Some(room) = &a.discussion
            && !room.woken
            && bytes as u64 > room.free
        {
            let part = match community_line::stands_on(tx, self.obj, self.beside.is_some())? {
                StandsOn::Member => Some(Part::Members),
                StandsOn::Other => Some(Part::Newcomers),
                StandsOn::Undecided => None,
            };
            if let Some(part) = part
                && let Some(r) = ReplyFacts::of(*self.id, self.record)
            {
                let bytes = bytes as u64;
                return self.in_hand(db, tx, &r, (a, room), part, bytes, missing, no_room);
            }
        }
        // Not checked yet: it may wait only in room it has as it is.
        match admission {
            Some(a) if a.check_only => return Ok(Outcome::Undone(Received::Dropped)),
            Some(a) if !a.removals.is_empty() || !a.former.is_empty() || !a.copies.is_empty() => {
                return Ok(Outcome::Undone(no_room));
            }
            _ => {}
        }
        let waiting: i64 =
            tx.query_row("SELECT COUNT(*) FROM community_pending", [], |r| r.get(0))?;
        let here: i64 = tx.query_row(
            "SELECT COUNT(*) FROM community_pending WHERE community = ?1",
            params![self.community.to_string()],
            |r| r.get(0),
        )?;
        if waiting >= MAX_PENDING || here >= MAX_PENDING_PER_COMMUNITY {
            return Ok(Outcome::Undone(Received::Dropped));
        }
        // A record of discussion waits in room made for it as a
        // newcomer's reply: nothing has shown yet whose it is (ADR 0049,
        // 6.0d). One woken that waits again has that room already.
        let mut freed = Freed::default();
        if let Some(a) = admission
            && let Some(room) = &a.discussion
            && !room.woken
        {
            match self.make_room(tx, (a, room), Part::Newcomers, bytes as u64, 0)? {
                Some(gone) => freed = gone,
                None => {
                    // A recognized member's, by the standing a round last
                    // found: talk this node would keep, and can't. What
                    // has to be free before it lists again, as for a
                    // member's reply that was checked and found no room.
                    // Anyone else's is owed none, and offered again once
                    // there is.
                    let member = matches!(
                        community_standing::read(tx, self.community, &self.record.actor)?.status,
                        standing::Status::Member { .. }
                    );
                    match member {
                        _ if a.own => {}
                        true => community_discussion::note_short(
                            tx,
                            &self.community.to_string(),
                            self.from.as_ref(),
                            bytes as u64,
                        )?,
                        false => {
                            community_discussion::newcomers_refused(tx, self.community, room, 0)?
                        }
                    }
                    return Ok(Outcome::Kept(no_room, Freed::default()));
                }
            }
        }
        // That room goes with it, so no more is made when what it waits
        // for comes.
        let room = admission
            .and_then(|a| {
                a.discussion.map(|room| Parked {
                    room,
                    owner: a.owner.clone(),
                    own: a.own,
                    needed: a.needed != Needed::No,
                })
            })
            .map(|p| serde_json::to_string(&p))
            .transpose()?;
        tx.execute(
            "INSERT INTO community_pending
             (id, community, from_node, arrived_ms, signed, bytes, essential, beside, room,
              actor)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                self.id.to_string(),
                self.community.to_string(),
                self.from.map(|f| f.to_string()),
                self.arrived,
                signed,
                bytes as i64,
                self.essential,
                self.beside,
                room,
                self.record.actor.to_string()
            ],
        )?;
        // A link waiting leaves its author's standing unknown (ADR 0048
        // §5.3): named here, so standing needn't read the pending table.
        if LinkFacts::of(*self.id, self.record).is_some() {
            tx.execute(
                "INSERT INTO community_pending_links (id, community, author)
                 VALUES (?1, ?2, ?3)",
                params![
                    self.id.to_string(),
                    self.community.to_string(),
                    self.record.actor.to_string()
                ],
            )?;
        }
        for m in &missing {
            tx.execute(
                "INSERT INTO community_waits (missing, waiting) VALUES (?1, ?2)",
                params![m.to_string(), self.id.to_string()],
            )?;
        }
        Ok(Outcome::Kept(Received::Waiting { missing }, freed))
    }

    /// Makes room for it, `bytes` of it, as talk of `part`: what went for
    /// it, or none if it doesn't fit. `brings`: what comes with it of its
    /// author's ([`Wants::beside`]).
    ///
    /// A reply that lacks its author's declaration or a voucher doesn't
    /// take the room of the reply it's under, nor that of a newer one of
    /// its author's, unless another reply here is under it.
    fn make_room(
        &self,
        tx: &Transaction,
        admitted: (&Admission, &DiscussionRoom),
        part: Part,
        bytes: u64,
        brings: u64,
    ) -> Result<Option<Freed>> {
        let (a, room) = admitted;
        let reply = ReplyFacts::of(*self.id, self.record);
        let (author, id) = (self.record.actor.to_string(), self.id.to_string());
        let under = reply.as_ref().and_then(|r| r.parent).map(|p| p.to_string());
        let wants = Wants {
            own: a.own,
            dated: reply
                .as_ref()
                .filter(|_| a.needed == Needed::No)
                .map(|r| (r.published_ms, id.as_str())),
            under: under.as_deref(),
            beside: brings,
            ..Wants::of(part, &author, bytes + brings)
        };
        community_discussion::make_room(
            tx,
            self.community,
            &wants,
            room,
            a.owner.as_deref(),
            self.arrived,
        )
    }

    /// What to say of the reply `r` of `part`, which lacks `missing` and
    /// which whoever asks has in hand, where nothing is free for its
    /// `bytes`. If it would find no room even with all of that here, it has
    /// none, and nothing is fetched for it. A newcomer's past their tenth
    /// is held against the level the node knows, as a list's entry is.
    /// Otherwise the room is made, and that undone.
    #[allow(clippy::too_many_arguments)]
    fn in_hand(
        &self,
        db: &Db,
        tx: &Transaction,
        r: &ReplyFacts,
        admitted: (&Admission, &DiscussionRoom),
        part: Part,
        bytes: u64,
        missing: Vec<ObjectId>,
        no_room: Received,
    ) -> Result<Outcome> {
        let (a, room) = admitted;
        let declared = !missing.contains(&r.declaration);
        let brings = match declared {
            true => 0,
            false => community_level::SMALLEST_DECLARATION,
        };
        let fits = if part == Part::Newcomers
            && community_discussion::past_their_tenth(tx, self.community, room, bytes)?
        {
            let asked = Asked {
                community: self.community,
                author: &self.record.actor,
                published_ms: r.published_ms,
                id: self.id,
                bytes,
                entry: 0,
                declared: Some(declared),
                now: self.arrived,
            };
            !db.level_refuses(tx, &asked, room, a.owner.as_deref())?
        } else {
            tx.execute_batch("SAVEPOINT in_hand")?;
            let made = self.make_room(tx, admitted, part, bytes, brings)?;
            tx.execute_batch("ROLLBACK TO in_hand; RELEASE in_hand")?;
            made.is_some()
        };
        if fits {
            return Ok(Outcome::Undone(Received::NoRoomToWait { missing }));
        }
        match part {
            Part::Members => {
                let c = self.community.to_string();
                community_discussion::note_short(tx, &c, self.from.as_ref(), bytes)?;
            }
            Part::Newcomers => {
                community_discussion::newcomers_refused(tx, self.community, room, 0)?;
            }
        }
        Ok(Outcome::Kept(no_room, Freed::default()))
    }
}

/// The record that `id` sits under in its thread, if it's a structure
/// record that sits under another. A reply to a thread's post names none:
/// the thread's top is no record of its own (6.0a).
pub(crate) fn sits_under(id: ObjectId, record: &CommunityRecord) -> Option<ObjectId> {
    match ReplyFacts::of(id, record) {
        Some(r) => r.parent,
        None => record.place().map(|place| place.parent),
    }
}

/// Whether a record waiting in the pending table waits for `id`.
fn awaited(conn: &Connection, id: &ObjectId) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM community_waits WHERE missing = ?1 LIMIT 1",
            params![id.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

pub(super) fn has_record(conn: &Connection, id: &ObjectId) -> Result<bool> {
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

/// The next place in this node's list. One counter for the whole node, and
/// it only goes up: a record removed leaves a gap, and one that's taken
/// back, or only now may be served, gets a place after every peer's
/// cursor. That's why removing records needs no new epoch (ADR 0049,
/// 6.0f).
pub(super) fn next_seq(tx: &Transaction) -> Result<i64> {
    Ok(tx.query_row(
        "UPDATE community_state SET next_seq = next_seq + 1 RETURNING next_seq - 1",
        [],
        |r| r.get(0),
    )?)
}

/// Step 4 for each kind. `poster`: the author may write `fixture_note`s
/// though the founding record doesn't name them a member (`osp-sim`'s
/// `SimSettings::fixture_posters`).
fn eligible(
    tx: &Transaction,
    record: &CommunityRecord,
    community: &CommunityId,
    target: Option<&Stored>,
    poster: bool,
    now: i64,
) -> Result<()> {
    // Only a fixture note reads it, and only tests have those.
    #[cfg(not(feature = "community-fixtures"))]
    let _ = poster;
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
            // A placement is deleted by its author, or by anyone whose
            // delete carries the post's own signed delete (ADR 0049,
            // 6.0g): the proof decides, and the carrier isn't read.
            if let Some(target) = target
                && target.kind == community_placements::PLACEMENT
            {
                let named = stored_in(tx, &d.object, community)?;
                let p =
                    PlacementFacts::of(d.object, &named).context("a stored placement isn't one")?;
                ensure!(
                    placement::deletes_placement(record, &p),
                    "a placement is deleted by its author, or with the post's own signed \
                     delete as proof"
                );
                return Ok(());
            }
            ensure!(
                d.proof.is_none() || target.is_none(),
                "only a delete of a placement carries a proof"
            );
            if let Some(target) = target {
                ensure!(
                    target.community == community.to_string(),
                    "the record it deletes is in another community"
                );
                ensure!(
                    target.actor == record.actor.to_string(),
                    "only a record's author can delete it"
                );
                // A founding record's community is its own ID. A
                // subscription ends with a withdrawal, never a delete.
                ensure!(
                    target.kind != DELETE
                        && deletable(&target.kind)
                        && target.community != d.object.to_string(),
                    "a founding record, a delete, a declaration, a voucher, a \
                     membership withdrawal or reactivation, a Writer \
                     recognition, acceptance or resignation, a sponsorship \
                     or its withdrawal, a receipt, a placement's withdrawal, \
                     a closure or a reopening can't be deleted"
                );
            }
        }
        // Anyone may declare: it grants nothing (Doc 36, decision 35).
        CommunityBody::Participation(_) => {}
        // Governance records are checked against the certified state, which
        // the node keeps from part 7.1b (ADR 0050). Until then it refuses
        // them, as it does any kind it can't check.
        CommunityBody::Proposal(_)
        | CommunityBody::Approval(_)
        | CommunityBody::Acceptance(_)
        | CommunityBody::WithdrawalOfConsent(_)
        | CommunityBody::Resignation(_)
        | CommunityBody::Revision(_) => {
            bail!("this node doesn't take governance records yet (ADR 0050, part 7.1b)")
        }
        // Anyone may sign one; whether its issuer was a member when they
        // did is walked after it's stored, and until it's found valid it
        // counts for nothing and isn't served (ADR 0048 §5.2). Its period's
        // admission is checked next.
        CommunityBody::MembershipVoucher(_) => {}
        // Only Kim leaves or rejoins, about herself: a link names her own
        // link of the other kind, dated before it, and a reactivation waits
        // 24 hours after its withdrawal. Which links count where hers fork
        // is read from all of them (`standing::chain`). A withdrawal by
        // someone who never held standing changes nothing; it's kept like
        // any record (ADR 0048, rights).
        CommunityBody::MembershipWithdrawal(_) | CommunityBody::MembershipReactivation(_) => {
            // Its own ID isn't read here.
            let link = LinkFacts::of(ObjectId::from_bytes([0; 32]), record)
                .context("a link's date can't be read")?;
            if let Some(named) = link.names {
                let named = stored_link(tx, &named, community)?;
                ensure!(
                    standing::follows(&link, &named),
                    "a {} must name its author's {} in the community, dated before it{}",
                    record.body.kind(),
                    match link.kind {
                        standing::LinkKind::Withdrawal => "reactivation",
                        standing::LinkKind::Reactivation => "withdrawal",
                    },
                    match link.kind {
                        standing::LinkKind::Withdrawal => "",
                        standing::LinkKind::Reactivation => ", and 24 hours after it",
                    }
                );
            }
        }
        // A nomination grants nothing (ADR 0048 §5.4). Its author must show
        // as a member here now, or still being walked towards it, so fresh
        // keys can't fill the store; and stay within one live nomination per
        // subject and 10 at once, against those of theirs already here.
        // Read from the records, not the table, which may not have been
        // refreshed since they came.
        CommunityBody::Nomination(_) => {
            let author =
                community_standing::StandingAt::load(tx, community)?.of(tx, &record.actor, now)?;
            ensure!(
                matches!(
                    author.status,
                    standing::Status::Member { .. } | standing::Status::Pending
                ),
                "{} isn't a member here to nominate",
                record.actor.fmt_short()
            );
            let new = NominationFacts::of(ObjectId::from_bytes([0; 32]), record)
                .context("a nomination's date can't be read")?;
            let held = nominations_by(tx, community, &record.actor)?;
            ensure!(
                writer::nomination_admits(&new, &held),
                "a nominator has one live nomination per subject and {} at once",
                writer::MAX_LIVE_NOMINATIONS
            );
        }
        // A founder, by the founding record, may recognize a Writer.
        // Moderators appointed by certified revisions come with 7.4. Whether
        // they were a member when they signed is read from the basis it
        // names, which is here (it waited for it): one that plainly fails is
        // refused; one whose vouchers are still being walked is kept, and
        // grants nothing until they're found valid.
        CommunityBody::WriterRecognition(r) => {
            match r.moderator_basis {
                ModeratorBasis::Founding => ensure!(
                    community_standing::is_founder_by_record(tx, community, &record.actor)?,
                    "{} isn't a founder, to recognize a Writer on founding",
                    record.actor.fmt_short()
                ),
                ModeratorBasis::Revision { .. } => {
                    bail!("this node doesn't take moderators' revisions yet (ADR 0050, part 7.4)")
                }
            }
            let facts = RecognitionFacts::of(ObjectId::from_bytes([0; 32]), record)
                .context("a recognition's date can't be read")?;
            let office = community_standing::office_by_record(tx, community, &record.actor)?;
            if let BasisCheck::Fails(why) = writer::recognition_check(
                &facts,
                office,
                &community_walk::evidence(tx, community, &facts.member_basis)?,
            ) {
                bail!(
                    "a Writer recognition by {} doesn't count: {why}",
                    record.actor.fmt_short()
                );
            }
        }
        // Only the subject answers, dated after the recognition; an
        // acceptance within 14 days. Reads only the two records.
        CommunityBody::WriterAcceptance(_) | CommunityBody::WriterResignation(_) => {
            let answer = AnswerFacts::of(ObjectId::from_bytes([0; 32]), record)
                .context("an answer's date can't be read")?;
            let recognition = stored_recognition(tx, &answer.recognition, community)?;
            ensure!(
                writer::answers(&answer, &recognition),
                "a {} must be by the recognition's subject, dated after it{}",
                record.body.kind(),
                match answer.kind {
                    writer::AnswerKind::Acceptance => ", and within 14 days",
                    writer::AnswerKind::Resignation => "",
                }
            );
        }
        // It counts by what it names (ADR 0048 §5.5), which is here: it
        // waited for it. Named evidence that plainly fails is refused;
        // vouchers still being walked leave it kept and not yet counting
        // (`Db::sponsorship_counts`). The sponsor's later records aren't
        // read. No limit on how many is checked here: what a node holds
        // depends on what arrived when, so limits are for signing.
        CommunityBody::Sponsorship(_) => {
            let s = SponsorshipFacts::of(ObjectId::from_bytes([0; 32]), record)
                .context("a sponsorship's date can't be read")?;
            if let BasisCheck::Fails(why) = community_sponsorship::check(tx, community, &s)? {
                bail!(
                    "a sponsorship by {} doesn't count: {why}",
                    record.actor.fmt_short()
                );
            }
        }
        // Only the sponsor withdraws, dated at or after the sponsorship.
        // Reads only the two records.
        CommunityBody::SponsorshipWithdrawal(_) => {
            let w = SponsorshipWithdrawalFacts::of(ObjectId::from_bytes([0; 32]), record)
                .context("a withdrawal's date can't be read")?;
            let named = stored_in(tx, &w.sponsorship, community)?;
            let s = SponsorshipFacts::of(w.sponsorship, &named)
                .context("it names a record that isn't a sponsorship")?;
            ensure!(
                sponsorship::withdraws(&w, &s),
                "a sponsorship withdrawal must be by the sponsor, dated at or after it"
            );
        }
        // A placement that names an earlier record of its thread names its
        // own author's placement of the same post here, dated before it
        // (ADR 0049, 6.1). Whether it's taken, and shown, is decided
        // after this (`community_placements::taking`): never refused for
        // its authority, since a node that can't find that good goes by
        // the receipts, and must reach what a node that could did.
        CommunityBody::Placement(_) => {
            let p = PlacementFacts::of(ObjectId::from_bytes([0; 32]), record)
                .context("a placement's date can't be read")?;
            if let Some(after) = p.after {
                let named = stored_in(tx, &after, community)?;
                // Or her withdrawal of one, to put the post back (6.3).
                let follows = match WithdrawalFacts::of(after, &named) {
                    Some(w) => {
                        let withdrawn = stored_in(tx, &w.placement, community)?;
                        PlacementFacts::of(w.placement, &withdrawn)
                            .is_some_and(|earlier| p.returns_after(&w, &earlier))
                    }
                    None => {
                        let earlier = PlacementFacts::of(after, &named)
                            .context("it names a record that isn't a placement or a withdrawal")?;
                        p.follows(&earlier)
                    }
                };
                ensure!(
                    follows,
                    "a placement names its author's earlier placement of the same post, or \
                     her withdrawal of one, dated before it"
                );
            }
        }
        // Only its author takes a placement out, dated after it. Reads
        // only the two records.
        CommunityBody::PlacementWithdrawal(_) => {
            let w = WithdrawalFacts::of(ObjectId::from_bytes([0; 32]), record)
                .context("a withdrawal's date can't be read")?;
            let named = stored_in(tx, &w.placement, community)?;
            let p = PlacementFacts::of(w.placement, &named)
                .context("it names a record that isn't a placement")?;
            ensure!(
                w.withdraws(&p),
                "a placement's withdrawal must be by its author, dated after it"
            );
        }
        // A moderator closes and reopens (6.3). In stage 6 a moderator
        // is a founder, as in stage 5. A link names one of the other
        // kind, of its own thread, dated before it; which links count
        // where they fork is read from all of them (`closing::chain`).
        CommunityBody::ThreadClosure(_) | CommunityBody::ThreadReopening(_) => {
            ensure!(
                community_standing::is_founder_by_record(tx, community, &record.actor)?,
                "{} isn't a moderator there, to close or reopen a thread",
                record.actor.fmt_short()
            );
            let link = ClosingLink::of(ObjectId::from_bytes([0; 32]), record)
                .context("a closure's date can't be read")?;
            community_threads::check_closing(tx, community, &link)?;
        }
        // A receipt names a placement here (step 3 waited for it), by a
        // member other than its author or sponsor, dated from 10 minutes
        // before it to 24 hours after it: by the two records alone, so
        // every node refuses the same ones. A basis that plainly fails is
        // refused; one whose vouchers are still being walked is kept, and
        // counts for nothing until they're found valid.
        CommunityBody::Receipt(_) => {
            let r = ReceiptFacts::of(ObjectId::from_bytes([0; 32]), record)
                .context("a receipt's date can't be read")?;
            let named = stored_in(tx, &r.placement, community)?;
            let p = PlacementFacts::of(r.placement, &named)
                .context("it names a record that isn't a placement")?;
            ensure!(
                placement::witnesses(&r, &p),
                "a receipt is by someone other than the placement's author or sponsor, \
                 dated from 10 minutes before it to 24 hours after"
            );
            if let BasisCheck::Fails(why) = community_placements::receipt_basis(tx, community, &r)?
            {
                bail!(
                    "a receipt by {} doesn't count: {why}",
                    record.actor.fmt_short()
                );
            }
        }
        // A withdrawal names its author's own declaration in the community.
        CommunityBody::Withdrawal(w) => {
            let declared = stored(tx, &w.declaration)?.context("unreachable: checked")?;
            ensure!(
                declared.kind == "participation"
                    && declared.community == community.to_string()
                    && declared.actor == record.actor.to_string(),
                "a withdrawal names its author's participation in the community"
            );
        }
        // Anyone who subscribed may reply. What a reply names is held
        // against it after this, with its text (`community_replies::check`).
        CommunityBody::Reply(_) => {}
        #[cfg(feature = "community-fixtures")]
        CommunityBody::FixtureFounding(_) => {}
        #[cfg(feature = "community-fixtures")]
        CommunityBody::FixtureNote(_) => {
            ensure!(
                poster || is_member(tx, community, &record.actor)?,
                "{} isn't one of the community's members",
                record.actor.fmt_short()
            );
        }
        // Anyone may write one, as anyone may reply. Its parent is here
        // (step 3 waited for it), in this community, and in its thread:
        // a remark of the same thread, or the thread's own top.
        #[cfg(feature = "community-fixtures")]
        CommunityBody::FixtureRemark(r) => {
            let parent = stored(tx, &r.parent)?.context("unreachable: waited for")?;
            ensure!(
                parent.community == community.to_string(),
                "the record it's under is in another community"
            );
            ensure!(parent.kind != DELETE, "nothing is said under a delete");
            let above: Option<String> = tx
                .query_row(
                    "SELECT thread FROM community_places WHERE id = ?1",
                    params![r.parent.to_string()],
                    |row| row.get(0),
                )
                .optional()?;
            match above {
                Some(thread) => ensure!(
                    thread == r.thread.to_string(),
                    "the record it's under is in another thread"
                ),
                None => ensure!(
                    r.parent == r.thread,
                    "the record it's under isn't in its thread"
                ),
            }
        }
    }
    Ok(())
}

/// The withdrawal or reactivation `id`, stored in `community`, as the rules
/// read it: its date from its own signed bytes.
fn stored_link(conn: &Connection, id: &ObjectId, community: &CommunityId) -> Result<LinkFacts> {
    let named = stored_in(conn, id, community)?;
    LinkFacts::of(*id, &named)
        .context("it names a record that's neither a withdrawal nor a reactivation")
}

/// The parsed signed record `id`, stored in `community`.
fn stored_in(conn: &Connection, id: &ObjectId, community: &CommunityId) -> Result<CommunityRecord> {
    let (signed, in_community): (String, String) = conn
        .query_row(
            "SELECT signed, community FROM community_records WHERE id = ?1",
            params![id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .context("unreachable: checked")?;
    ensure!(
        in_community == community.to_string(),
        "the record it names is in another community"
    );
    let obj: SignedObject = serde_json::from_str(&signed).context("corrupt community record")?;
    let Payload::Community(named) = obj.stored_payload()? else {
        bail!("a stored community record isn't one");
    };
    Ok(named)
}

/// The Writer recognition `id`, stored in `community`.
fn stored_recognition(
    conn: &Connection,
    id: &ObjectId,
    community: &CommunityId,
) -> Result<RecognitionFacts> {
    let named = stored_in(conn, id, community)?;
    RecognitionFacts::of(*id, &named).context("it names a record that isn't a Writer recognition")
}

/// `nominator`'s nominations stored in `community`.
pub(super) fn nominations_by(
    conn: &Connection,
    community: &CommunityId,
    nominator: &iroh::PublicKey,
) -> Result<Vec<NominationFacts>> {
    let rows: Vec<(String, String)> = conn
        .prepare(
            "SELECT id, signed FROM community_records
             WHERE community = ?1 AND actor = ?2 AND kind = 'nomination'",
        )?
        .query_map(params![community.to_string(), nominator.to_string()], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut held = Vec::new();
    for (id, signed) in rows {
        let obj: SignedObject =
            serde_json::from_str(&signed).context("corrupt community record")?;
        let Payload::Community(record) = obj.stored_payload()? else {
            bail!("a stored community record isn't one");
        };
        held.extend(NominationFacts::of(id.parse()?, &record));
    }
    Ok(held)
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
        // Taken out of the live records if it's here, and its author's, with
        // the files it used.
        let taken = tx.execute(
            "DELETE FROM community_live WHERE id = ?1 AND actor = ?2 AND community = ?3",
            params![
                target.to_string(),
                record.actor.to_string(),
                community.to_string()
            ],
        )?;
        if taken > 0 {
            tx.execute(
                "DELETE FROM community_media WHERE record = ?1",
                params![target.to_string()],
            )?;
        }
        // A reply's text and salt go, and its record stays (6.0b).
        community_replies::take_back(tx, &target, &record.actor.to_string())?;
        return Ok(());
    }
    add_founding(tx, id, record, published_ms)?;
    // A delete by its author that came first, or one removed for room
    // that left its tombstone: it's never live.
    let deleted = deletable(record.body.kind())
        && tx
            .query_row(
                "SELECT 1 FROM community_records
             WHERE kind = ?1 AND target = ?2 AND actor = ?3 AND community = ?4
             UNION ALL
             SELECT 1 FROM community_tombstones
             WHERE target = ?2 AND actor = ?3 AND community = ?4
             UNION ALL
             SELECT 1 FROM community_reply_tombstones
             WHERE target = ?2 AND actor = ?3 AND community = ?4",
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
        // A placement's are wanted only while it's shown or confirmed,
        // which its caller knows (6.1).
        if record.body.kind() != community_placements::PLACEMENT {
            add_media(tx, id, record, community)?;
        }
    }
    Ok(())
}

/// The files a live record uses (ADR 0047 §4.3).
pub(super) fn add_media(
    tx: &Connection,
    id: &ObjectId,
    record: &CommunityRecord,
    community: &CommunityId,
) -> Result<()> {
    for m in record.media() {
        tx.execute(
            // With its record's date, read from the record: a file's row
            // without one is an error, not a row left out.
            "INSERT INTO community_media (record, community, blob, size, published_ms)
             VALUES (?1, ?2, ?3, ?4,
                     (SELECT published_ms FROM community_records WHERE id = ?1))
             ON CONFLICT (record, blob) DO NOTHING",
            params![
                id.to_string(),
                community.to_string(),
                m.blob.to_string(),
                m.size as i64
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
        // Added to the views later (ADR 0047 item 5): built here, so the
        // views needn't be. The authors of a community's posts are read
        // from the first, one seek an author (ADR 0052), and somebody's
        // posts anywhere from the second. The two before them had all of
        // `content`, receipts and sponsorships too.
        conn.execute_batch(
            "DROP INDEX IF EXISTS community_live_by_actor;
             DROP INDEX IF EXISTS community_live_posters;
             CREATE INDEX IF NOT EXISTS community_live_posts
                 ON community_live(community, actor, published_ms)
                 WHERE kind IN ('placement', 'fixture_note');
             CREATE INDEX IF NOT EXISTS community_live_posts_by_actor
                 ON community_live(actor, community)
                 WHERE kind IN ('placement', 'fixture_note');",
        )?;
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(COMMUNITY_VIEWS_SCHEMA)?;
    rebuild_views(&tx)?;
    tx.commit()?;
    Ok(())
}

/// How many live rows aren't their record's: with no record stored, or
/// with another community or time than it has. None ever should be: a live
/// row is written from its record, in the record's transaction. Queries
/// that start from the records' index on their time and go on to the live
/// rows rest on it (`distribution_wanted`, `recovery_candidates`), so a
/// test build checks it as each database closes.
#[cfg(debug_assertions)]
pub(super) fn live_rows_astray(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM community_live l
         LEFT JOIN community_records r ON r.id = l.id
         WHERE r.id IS NULL OR r.community <> l.community
            OR r.published_ms <> l.published_ms",
        [],
        |r| r.get(0),
    )
}

/// How many files' rows don't carry their record's date, or have no
/// record. None ever should: a file's row takes its date from its record
/// as it is written (`add_media`), and a record's date never changes. The
/// queries for new posts' files start from that date
/// (`community_distribution::NEW_FILES`), so a test build checks it as
/// each database closes.
#[cfg(debug_assertions)]
pub(super) fn files_astray(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM community_media m
         LEFT JOIN community_records r ON r.id = m.record
         WHERE r.id IS NULL OR r.published_ms <> m.published_ms",
        [],
        |r| r.get(0),
    )
}

/// For tests that write a live row by hand: stores the record it would be
/// the live row of, with its community and time and nothing signed, as no
/// live row is without its record (`live_rows_astray`).
#[cfg(test)]
pub(crate) fn record_of_live_row(conn: &Connection, id: &str) {
    conn.execute(
        "INSERT INTO community_records
             (id, seq, community, kind, scope, actor, published_ms, received_ms, signed, bytes)
         SELECT l.id, (SELECT COALESCE(MAX(seq), 0) + 1 FROM community_records),
                l.community, l.kind, l.scope, l.actor, l.published_ms, l.published_ms, '', 0
         FROM community_live l WHERE l.id = ?1",
        params![id],
    )
    .unwrap();
}

/// The same numbers from the same seed, for tests that make their rows at
/// random: a failure names its seed, and that seed makes the rows again.
#[cfg(test)]
pub(crate) struct Draw(pub u64);

#[cfg(test)]
impl Draw {
    /// The next number below `n`.
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        // xorshift64*.
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) % n
    }

    /// True once in `n` times.
    pub(crate) fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
}

/// Every row a statement gives, in its order, each value as SQLite holds
/// it: for tests that run a statement written two ways and compare.
#[cfg(test)]
pub(crate) fn all_rows(
    conn: &Connection,
    sql: &str,
    args: impl rusqlite::Params,
) -> Vec<Vec<rusqlite::types::Value>> {
    let mut stmt = conn.prepare(sql).unwrap();
    let columns = stmt.column_count();
    stmt.query_map(args, |r| (0..columns).map(|i| r.get(i)).collect())
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// Derives the views from `community_records` alone: the live records in
/// one query, the founding fields from the founding records' payloads.
fn rebuild_views(tx: &Connection) -> Result<()> {
    tx.execute_batch(
        "DELETE FROM community_live;
         DELETE FROM community_founding;
         DELETE FROM community_members;
         DELETE FROM community_media;",
    )?;
    let undeletable = UNDELETABLE.map(|kind| format!("'{kind}'")).join(", ");
    tx.execute(
        &format!(
            "INSERT INTO community_live (id, community, kind, scope, actor, published_ms, seq)
             SELECT r.id, r.community, r.kind, r.scope, r.actor, r.published_ms, r.seq
             FROM community_records r
             WHERE r.kind != ?1 AND (r.kind IN ({undeletable}) OR (NOT EXISTS (
                 SELECT 1 FROM community_records d
                 WHERE d.kind = ?1 AND d.target = r.id
                   AND d.actor = r.actor AND d.community = r.community)
               AND NOT EXISTS (
                 SELECT 1 FROM community_tombstones t
                 WHERE t.target = r.id AND t.actor = r.actor AND t.community = r.community)
               AND NOT EXISTS (
                 SELECT 1 FROM community_reply_tombstones t
                 WHERE t.target = r.id AND t.actor = r.actor)
               AND NOT EXISTS (
                 SELECT 1 FROM community_placements p
                 WHERE p.id = r.id AND p.gone_ms IS NOT NULL)))"
        ),
        params![DELETE],
    )?;
    let foundings: Vec<(String, String, i64)> = tx
        .prepare("SELECT id, signed, published_ms FROM community_records WHERE community = id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let live: Vec<(String, String, String)> = tx
        .prepare(
            "SELECT l.id, l.community, r.signed FROM community_live l
             JOIN community_records r ON r.id = l.id",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, community, signed) in live {
        let obj: SignedObject =
            serde_json::from_str(&signed).context("corrupt community record")?;
        let Payload::Community(record) = obj.stored_payload()? else {
            bail!("a stored community record isn't one");
        };
        // A placement's files are wanted while this node shows it and
        // its author's chain ends in it, which is read from what the
        // node keeps beside the records (`community_threads::settle`).
        if record.body.kind() != community_placements::PLACEMENT {
            add_media(tx, &id.parse()?, &record, &community.parse()?)?;
        }
    }
    community_threads::settle_all(tx)?;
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
                "community_media",
                "record, community, blob, size, published_ms",
            ),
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

    use crate::db::{BlobClass, BlobHold, community_budget::Admission};
    use osp_proto::{
        community::{
            CommunityDelete, CommunityMedia, FixtureFounding, FixtureNote, FixtureRemark,
            Participation, Withdrawal,
        },
        rpc::SubscriptionState,
    };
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
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
        });
        let obj = sign(by, None, body);
        let id = CommunityId::of_founding(obj.id());
        (obj, id)
    }

    fn note(by: &SecretKey, community: CommunityId, text: &str) -> SignedObject {
        let body = CommunityBody::FixtureNote(FixtureNote {
            content: text.into(),
            media: Vec::new(),
        });
        sign(by, Some(community), body)
    }

    fn delete(by: &SecretKey, community: CommunityId, target: &SignedObject) -> SignedObject {
        let body = CommunityBody::Delete(CommunityDelete::own(target.id()));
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
            media: Vec::new(),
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

    /// ADR 0047 §4.1: a declaration and its withdrawal are kept only from
    /// the node's own owner, never served, never deleted, and a withdrawal
    /// names its author's own participation in the community.
    #[test]
    fn declarations_are_the_owners_own_and_served_to_nobody() {
        let (_dir, db) = open();
        let (alice, kim, mallory) = (key(1), key(2), key(3));
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
        receive(&db, &founded, T0).unwrap();
        assert!(db.activate_subscription(&gardeners, T0).unwrap());
        let participation = CommunityBody::Participation(Participation {});
        let joined = sign(&kim, Some(gardeners), participation.clone());
        let withdrawal = |of: &SignedObject| {
            CommunityBody::Withdrawal(Withdrawal {
                declaration: of.id(),
            })
        };

        // From a peer, refused, and not kept waiting.
        let peer = SecretKey::from_bytes(&[9; 32]).public();
        let err = db
            .receive_community(&joined, Some(peer), T0, |o| o.verify())
            .unwrap_err();
        assert!(err.to_string().contains("owner"), "{err:#}");
        assert!(!db.community_has(&joined.id()).unwrap());

        assert_eq!(receive(&db, &joined, T0).unwrap(), stored(0));
        let (_, scope) = db.community_seq_scope(&joined.id()).unwrap();
        assert_eq!(scope.as_deref(), Some("membership"));
        // Nobody else's withdrawal of it, nor one of something else.
        let not_hers = sign(&mallory, Some(gardeners), withdrawal(&joined));
        assert!(receive(&db, &not_hers, T0).is_err());
        let of_founding = sign(&kim, Some(gardeners), withdrawal(&founded));
        assert!(receive(&db, &of_founding, T0).is_err());
        // Never deleted: a withdrawal ends it.
        assert!(receive(&db, &delete(&kim, gardeners, &joined), T0).is_err());
        let left = sign(&kim, Some(gardeners), withdrawal(&joined));
        assert_eq!(receive(&db, &left, T0).unwrap(), stored(0));

        // Never listed or served, though the subscription is active.
        assert!(
            db.community_ids(&gardeners, Scope::Membership, 0, 100)
                .unwrap()
                .is_empty()
        );
        for obj in [&joined, &left] {
            assert!(
                db.community_servable(&gardeners, &obj.id())
                    .unwrap()
                    .is_none()
            );
        }
    }

    /// A subscription checking for 10 minutes is removed with its peers;
    /// one checked in time isn't, and ending one forgets its peers and
    /// cursors, and nothing makes it again but a subscribe.
    #[test]
    fn subscriptions_checking_too_long_go_and_ending_one_forgets_its_peers() {
        let (_dir, db) = open();
        let bob = SecretKey::from_bytes(&[8; 32]).public();
        let (gardeners, birds) = (
            CommunityId::from_bytes([1; 32]),
            CommunityId::from_bytes([2; 32]),
        );
        // No subscription, no peer.
        db.add_contact(&gardeners, &bob, T0).unwrap();
        assert!(
            db.subscription_peers(SubscriptionState::Checking)
                .unwrap()
                .is_empty()
        );
        db.begin_subscription(&gardeners, T0).unwrap();
        db.add_contact(&gardeners, &bob, T0).unwrap();
        db.begin_subscription(&birds, T0 + 60_000).unwrap();
        db.add_contact(&birds, &bob, T0 + 60_000).unwrap();
        // Subscribing again while checking changes nothing.
        db.begin_subscription(&gardeners, T0 + 120_000).unwrap();
        db.add_contact(&gardeners, &bob, T0 + 120_000).unwrap();
        assert_eq!(db.subscription(&gardeners).unwrap().unwrap().since_ms, T0);
        assert_eq!(
            db.subscription_peers(SubscriptionState::Checking).unwrap(),
            vec![(gardeners, bob), (birds, bob)]
        );

        let ten = super::super::subscriptions::CHECKING_FOR_MS;
        assert!(db.expire_checking(T0 + ten - 1).unwrap().is_empty());
        assert_eq!(db.expire_checking(T0 + ten).unwrap(), vec![gardeners]);
        assert!(db.subscription(&gardeners).unwrap().is_none());
        assert_eq!(
            db.subscription_peers(SubscriptionState::Checking).unwrap(),
            vec![(birds, bob)]
        );

        // Birds checks out in time, and a late expiry leaves it.
        assert!(db.activate_subscription(&birds, T0 + 120_000).unwrap());
        assert!(!db.activate_subscription(&birds, T0 + 120_000).unwrap());
        assert!(db.expire_checking(T0 + 2 * ten).unwrap().is_empty());
        assert!(!db.drop_checking(&birds).unwrap());
        db.set_community_cursor(&bob, &birds, Scope::Content, 5, "e")
            .unwrap();
        assert!(
            db.community_cursor(&bob, &birds, Scope::Content)
                .unwrap()
                .is_some()
        );

        let ended = db.end_subscription(&birds).unwrap().unwrap();
        assert_eq!(ended.state, SubscriptionState::Active);
        assert!(db.subscriptions().unwrap().is_empty());
        assert!(
            db.subscription_peers(SubscriptionState::Active)
                .unwrap()
                .is_empty()
        );
        assert!(
            db.community_cursor(&bob, &birds, Scope::Content)
                .unwrap()
                .is_none()
        );
        // A pull finishing after it leaves no cursor behind.
        db.set_community_cursor(&bob, &birds, Scope::Content, 9, "e")
            .unwrap();
        assert!(
            db.community_cursor(&bob, &birds, Scope::Content)
                .unwrap()
                .is_none()
        );
        assert!(db.end_subscription(&birds).unwrap().is_none());
    }

    fn file(byte: u8) -> CommunityMedia {
        CommunityMedia {
            blob: osp_proto::BlobHash::from_bytes([byte; 32]),
            size: 1_000,
        }
    }

    fn note_with(
        by: &SecretKey,
        community: CommunityId,
        text: &str,
        media: &[CommunityMedia],
    ) -> SignedObject {
        let body = CommunityBody::FixtureNote(FixtureNote {
            content: text.into(),
            media: media.to_vec(),
        });
        sign(by, Some(community), body)
    }

    /// ADR 0047 §4.3: a file in two communities and a reshare is on disk
    /// once with three holds; releasing one community leaves the others.
    /// An author's delete releases the community's hold on a file no other
    /// live record of it uses, and not a replica of the same file; a file
    /// nothing else holds is freed.
    #[test]
    fn community_holds_follow_live_records_and_leave_other_holds() {
        let (_dir, db) = open();
        let alice = key(1);
        let (garden, gardeners) = founding(&alice, "Gardeners", &[&alice]);
        let (birding, birders) = founding(&alice, "Birders", &[&alice]);
        for obj in [&garden, &birding] {
            receive(&db, obj, T0).unwrap();
        }
        let (shared, only_here) = (file(1), file(2));
        let tomatoes = note_with(&alice, gardeners, "Tomatoes", &[shared, only_here]);
        let again = note_with(&alice, gardeners, "Tomatoes again", &[shared]);
        let heron = note_with(&alice, birders, "A heron", &[shared]);
        for obj in [&tomatoes, &again, &heron] {
            receive(&db, obj, T0).unwrap();
        }
        let mut wanted: Vec<_> = db
            .lacked_files(&gardeners, T0)
            .unwrap()
            .1
            .into_iter()
            .map(|f| (f.blob, f.size))
            .collect();
        wanted.sort();
        let mut expected = [(shared.blob, 1_000), (only_here.blob, 1_000)];
        expected.sort();
        assert_eq!(wanted, expected);
        let reshare = ObjectId::from_bytes([9; 32]);
        db.put_blob(&shared.blob, BlobHold::community(&gardeners), 1_000)
            .unwrap();
        db.put_blob(&shared.blob, BlobHold::community(&birders), 1_000)
            .unwrap();
        db.put_blob(&shared.blob, BlobHold::replica(reshare), 1_000)
            .unwrap();
        db.put_blob(&only_here.blob, BlobHold::community(&gardeners), 1_000)
            .unwrap();
        assert!(db.lacked_files(&gardeners, T0).unwrap().1.is_empty());
        let one_row: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM blobs WHERE hash = ?1",
                params![shared.blob.to_string()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(one_row, 1);
        let mut both = vec![gardeners, birders];
        both.sort();
        assert_eq!(db.community_holds_of(&shared.blob).unwrap(), both);
        assert_eq!(
            db.blob_class(&shared.blob).unwrap(),
            Some(BlobClass::Replica)
        );

        // Another record still uses the shared file: nothing goes.
        receive(&db, &delete(&alice, gardeners, &tomatoes), T0).unwrap();
        assert_eq!(
            db.release_unused_community_files(&gardeners).unwrap(),
            [only_here.blob]
        );
        assert_eq!(db.community_holds_of(&shared.blob).unwrap(), both);
        assert!(db.blob_class(&only_here.blob).unwrap().is_none());
        // The last one goes: Gardeners' hold, not Birders' or the replica.
        receive(&db, &delete(&alice, gardeners, &again), T0).unwrap();
        assert!(
            db.release_unused_community_files(&gardeners)
                .unwrap()
                .is_empty()
        );
        assert_eq!(db.community_holds_of(&shared.blob).unwrap(), [birders]);
        // Unsubscribing from Birders leaves the replica.
        assert!(db.release_community(&birders).unwrap().is_empty());
        assert!(db.community_holds_of(&shared.blob).unwrap().is_empty());
        assert_eq!(
            db.blob_class(&shared.blob).unwrap(),
            Some(BlobClass::Replica)
        );
        // The views agree when built again from the records.
        let kept = db.community_views().unwrap();
        db.rebuild_community_views().unwrap();
        assert_eq!(db.community_views().unwrap(), kept);
    }

    /// A community's file is on the public list only while its subscription
    /// is active; never one held only in the cache.
    #[test]
    fn a_community_file_is_served_only_while_its_subscription_is_active() {
        let (_dir, db) = open();
        let gardeners = CommunityId::from_bytes([1; 32]);
        let (held, cached) = (file(1).blob, file(2).blob);
        db.put_blob(&held, BlobHold::community(&gardeners), 1_000)
            .unwrap();
        db.put_blob(&cached, BlobClass::Cache, 1_000).unwrap();
        assert!(!db.community_file_served(&held).unwrap(), "not subscribed");
        db.activate_subscription(&gardeners, T0).unwrap();
        assert!(db.community_file_served(&held).unwrap());
        assert!(!db.community_file_served(&cached).unwrap());
        db.move_subscription(
            &gardeners,
            SubscriptionState::Active,
            SubscriptionState::Paused,
            T0,
        )
        .unwrap();
        assert!(!db.community_file_served(&held).unwrap());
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

    /// With the standing event log on (ADR 0048 §5.6), each record taken up
    /// from waiting is logged with the endpoint that sent it, when it came,
    /// and what became of it; one that waits out its 20 minutes is logged
    /// as gone.
    #[test]
    fn woken_and_waited_out_records_are_logged_with_who_sent_them() {
        use crate::standing_events::{CameAs, StandingEvent};
        let (_dir, db) = open();
        db.standing_log().set(true);
        let (alice, mallory) = (key(1), key(3));
        let bobs_endpoint = key(20).public();
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
        let hers = note(&alice, gardeners, "Tomatoes are in");
        let not_a_member = note(&mallory, gardeners, "hi all");
        for obj in [&hers, &not_a_member] {
            db.receive_community(obj, Some(bobs_endpoint), T0, |o| o.verify())
                .unwrap();
        }
        // Another community's record waits and never sees its founding.
        let orphan = &orphans(9, 1)[0];
        db.receive_community(orphan, Some(bobs_endpoint), T0, |o| o.verify())
            .unwrap();
        db.standing_log().take();
        receive(&db, &founded, T0 + MINUTE).unwrap();
        let woke: Vec<_> = db
            .standing_log()
            .take()
            .into_iter()
            .filter_map(|l| match l.event {
                StandingEvent::Woke {
                    id,
                    from,
                    arrived_ms,
                    came_as,
                    ..
                } => Some((id, from, arrived_ms, came_as)),
                _ => None,
            })
            .collect();
        assert_eq!(woke.len(), 2, "{woke:?}");
        assert!(woke.contains(&(
            hers.id(),
            Some(bobs_endpoint),
            T0,
            CameAs::Stored { woke: 0 }
        )));
        assert!(
            woke.iter()
                .any(|(id, from, _, came_as)| *id == not_a_member.id()
                    && *from == Some(bobs_endpoint)
                    && matches!(came_as, CameAs::Refused(_)))
        );

        db.expire_community_pending(T0 + 20 * MINUTE).unwrap();
        let gone: Vec<_> = db
            .standing_log()
            .take()
            .into_iter()
            .filter_map(|l| match l.event {
                StandingEvent::WaitedOut { id, from, .. } => Some((id, from)),
                _ => None,
            })
            .collect();
        assert_eq!(gone, [(orphan.id(), Some(bobs_endpoint))]);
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
        // A stranger's isn't kept without its record: only the founder's
        // and members' are, so fresh keys can't fill the store with deletes
        // of what never comes. It waits for the record, within the pending
        // table's limits (ADR 0049, 6.0g), and is refused when the record
        // shows it isn't its author's.
        let stranger = delete(&key(4), gardeners, &second);
        assert_eq!(
            receive(&db, &stranger, T0).unwrap(),
            Received::Waiting {
                missing: vec![second.id()]
            }
        );
        assert!(db.community_record(&stranger.id()).unwrap().is_none());

        receive(&db, &first, T0).unwrap();
        assert_eq!(receive(&db, &second, T0).unwrap(), stored(0));
        assert!(db.community_record(&stranger.id()).unwrap().is_none());
        assert!(!db.community_pending(&stranger.id()).unwrap());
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

    /// A remark by `by` under `parent` in `thread`, dated `at`: the tests'
    /// stand-in for a reply (ADR 0049, 6.0f).
    fn remark_at(
        by: &SecretKey,
        community: CommunityId,
        thread: &SignedObject,
        parent: &SignedObject,
        label: &str,
        at: i64,
    ) -> SignedObject {
        let body = CommunityBody::FixtureRemark(FixtureRemark {
            thread: thread.id(),
            parent: parent.id(),
            evidence: Vec::new(),
            label: label.into(),
        });
        sign_dated(
            by,
            Some(community),
            body,
            osp_proto::rfc3339_from_ms(at as u64),
        )
    }

    /// Gardeners, founded by Alice, its only member, with a note of hers
    /// to say things under, on a node that subscribes to it.
    fn gardeners_with_a_note(db: &Db) -> (CommunityId, SignedObject, SignedObject) {
        let alice = key(1);
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
        receive(db, &founded, T0).unwrap();
        assert!(db.activate_subscription(&gardeners, T0).unwrap());
        let top = note(&alice, gardeners, "Tomatoes are in");
        receive(db, &top, T0).unwrap();
        (gardeners, founded, top)
    }

    /// ADR 0049, 6.0g: Kim, who isn't a member, deletes what she said, and
    /// Jo's node is offered her delete before it has the remark. Refused,
    /// as it was before, the delete was passed for good and the remark
    /// came later with nothing to take it back. It waits for the remark
    /// instead, and when that comes it's stored and not live. Being a
    /// structure record it's still listed and served, and its delete goes
    /// beside it, so the next node takes both together (6.0b, change 7).
    #[test]
    fn a_newcomers_delete_that_comes_first_waits_and_its_record_is_never_shown() {
        let (_dir, db) = open();
        let kim = key(4);
        let (gardeners, founded, top) = gardeners_with_a_note(&db);
        let said = remark_at(&kim, gardeners, &top, &top, "Lovely", T0);
        let taken_back = delete(&kim, gardeners, &said);

        assert_eq!(
            receive(&db, &taken_back, T0).unwrap(),
            Received::Waiting {
                missing: vec![said.id()]
            }
        );
        assert!(db.community_record(&taken_back.id()).unwrap().is_none());
        assert_eq!(receive(&db, &said, T0 + MINUTE).unwrap(), stored(1));
        assert_eq!(
            db.community_live(&gardeners).unwrap(),
            vec![founded.id(), top.id()]
        );
        assert!(db.community_record(&said.id()).unwrap().is_some());
        let (_, scope) = db.community_seq_scope(&taken_back.id()).unwrap();
        assert_eq!(scope.as_deref(), Some("discussion"));

        // Listed with its author and date, then its delete; served; and
        // the delete is what travels beside it.
        let listed = db
            .community_ids(&gardeners, Scope::Discussion, 0, 100)
            .unwrap();
        assert_eq!(
            listed
                .iter()
                .map(|r| (r.id, r.kind.as_str()))
                .collect::<Vec<_>>(),
            [(said.id(), "fixture_remark"), (taken_back.id(), "delete")]
        );
        assert_eq!(listed[0].author, Some(kim.public()));
        assert_eq!(listed[0].published_ms, Some(T0));
        assert!(
            db.community_servable(&gardeners, &said.id())
                .unwrap()
                .is_some()
        );
        let beside = db.community_delete_beside(&gardeners, &said.id()).unwrap();
        assert_eq!(beside.map(|d| d.id()), Some(taken_back.id()));

        // A note isn't a structure record: deleted, it's not served, as
        // before, and nothing goes beside it. A remark nobody deleted has
        // nothing beside it either.
        let alice = key(1);
        let gone = delete(&alice, gardeners, &top);
        let kept = remark_at(&kim, gardeners, &top, &top, "Still here", T0);
        receive(&db, &kept, T0 + MINUTE).unwrap();
        receive(&db, &gone, T0 + MINUTE).unwrap();
        assert!(
            db.community_servable(&gardeners, &top.id())
                .unwrap()
                .is_none()
        );
        for id in [top.id(), kept.id()] {
            assert!(
                db.community_delete_beside(&gardeners, &id)
                    .unwrap()
                    .is_none()
            );
        }
        // Scopes other than discussion are listed without hints.
        let content = db
            .community_ids(&gardeners, Scope::Content, 0, 100)
            .unwrap();
        assert!(!content.is_empty());
        assert!(
            content
                .iter()
                .all(|r| r.author.is_none() && r.published_ms.is_none())
        );
    }

    /// ADR 0049, 6.0f: what a record waited for didn't come in its 20
    /// minutes. If it's one of discussion's, or a delete, the peer that
    /// sent it has it passed in its list from then on, for an hour, and
    /// nothing is remembered of the record itself: another peer's list
    /// offers it afresh. Any other record is listed and fetched again, as
    /// before.
    #[test]
    fn what_waited_out_is_passed_in_its_senders_list_alone() {
        let (_dir, db) = open();
        let (alice, kim) = (key(1), key(4));
        let (bob, jo) = (key(7).public(), key(8).public());
        let (gardeners, _, top) = gardeners_with_a_note(&db);
        let from_bob =
            |obj: &SignedObject| db.receive_community(obj, Some(bob), T0, |o| o.verify());

        // Kim's delete of a remark that never comes.
        let said = remark_at(&kim, gardeners, &top, &top, "Lovely", T0);
        let taken_back = delete(&kim, gardeners, &said);
        // A remark whose evidence nobody has.
        let unseen = note(&alice, gardeners, "Never sent");
        let body = CommunityBody::FixtureRemark(FixtureRemark {
            thread: top.id(),
            parent: top.id(),
            evidence: vec![unseen.id()],
            label: "Unproved".into(),
        });
        let unproved = sign(&kim, Some(gardeners), body);
        // A note of a community whose founding record isn't here.
        let (_, orchids) = founding(&alice, "Orchids", &[&alice]);
        let orphan = note(&alice, orchids, "Lost");
        for (obj, missing) in [
            (&taken_back, said.id()),
            (&unproved, unseen.id()),
            (&orphan, orchids.founding()),
        ] {
            assert_eq!(
                from_bob(obj).unwrap(),
                Received::Waiting {
                    missing: vec![missing]
                }
            );
        }
        let waited_out =
            |peer, obj: &SignedObject, now| db.community_waited_out(&peer, &obj.id(), now).unwrap();
        let then = T0 + PENDING_FOR_MS;
        assert!(!waited_out(bob, &taken_back, then - 1));
        assert_eq!(db.expire_community_pending(then).unwrap(), 3);
        for obj in [&taken_back, &unproved, &orphan] {
            assert!(!db.community_pending(&obj.id()).unwrap());
        }
        assert!(waited_out(bob, &taken_back, then));
        assert!(waited_out(bob, &unproved, then));
        assert!(!waited_out(bob, &orphan, then), "listed again, as before");
        assert!(!waited_out(jo, &taken_back, then), "Jo's list offers it");
        assert!(!waited_out(jo, &unproved, then));
        // After the hour Bob's list offers them again, and the next expiry
        // forgets them.
        assert!(waited_out(bob, &unproved, then + PASSED_FOR_MS - 1));
        assert!(!waited_out(bob, &unproved, then + PASSED_FOR_MS));
        from_bob(&orphan).unwrap();
        db.expire_community_pending(then + PASSED_FOR_MS + PENDING_FOR_MS)
            .unwrap();
        let left: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM community_passed", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }

    /// ADR 0049, 6.0f: `since` lists nothing older. A node sends its
    /// horizon, and is listed the remarks dated after it, the deletes of
    /// those, and the deletes signed after it: of an older remark too,
    /// which the node may hold as the context of a newer one. Each delete's
    /// entry names what it deletes, so the node takes only those it has a
    /// use for. A delete older than the horizon, of a remark older than it,
    /// isn't listed. The other scopes don't read it.
    #[test]
    fn since_lists_nothing_older() {
        let (_dir, db) = open();
        let kim = key(4);
        const DAY: i64 = 24 * 60 * MINUTE;
        let (gardeners, _, top) = gardeners_with_a_note(&db);
        let old = remark_at(&kim, gardeners, &top, &top, "Old", T0 - 40 * DAY);
        let old_too = remark_at(&kim, gardeners, &top, &top, "Old too", T0 - 31 * DAY);
        let recent = remark_at(&kim, gardeners, &top, &top, "Recent", T0 - DAY);
        let recent_too = remark_at(&kim, gardeners, &top, &recent, "Recent too", T0);
        // Two deletes signed today, and one signed 35 days ago.
        let old_gone = delete(&kim, gardeners, &old);
        let recent_gone = delete(&kim, gardeners, &recent_too);
        let long_gone = sign_dated(
            &kim,
            Some(gardeners),
            CommunityBody::Delete(CommunityDelete::own(old_too.id())),
            osp_proto::rfc3339_from_ms((T0 - 35 * DAY) as u64),
        );
        let all = [
            &old,
            &old_too,
            &recent,
            &recent_too,
            &old_gone,
            &recent_gone,
            &long_gone,
        ];
        for obj in all {
            receive(&db, obj, T0).unwrap();
        }
        let listed = |scope, since| -> Vec<ObjectId> {
            db.community_ids_by(&gardeners, scope, 0, 100, None, since)
                .unwrap()
                .iter()
                .map(|r| r.id)
                .collect()
        };
        assert_eq!(
            listed(Scope::Discussion, None),
            all.map(|obj| obj.id()),
            "no horizon: the whole discussion"
        );
        assert_eq!(
            listed(Scope::Discussion, Some(T0 - 30 * DAY)),
            [
                recent.id(),
                recent_too.id(),
                old_gone.id(),
                recent_gone.id()
            ]
        );
        // Dated after, not at: a horizon at a record's own date leaves it out.
        assert_eq!(
            listed(Scope::Discussion, Some(T0 - DAY)),
            [recent_too.id(), old_gone.id(), recent_gone.id()]
        );
        // A delete's entry names what it deletes; a remark's names nothing.
        let entries = db
            .community_ids_by(&gardeners, Scope::Discussion, 0, 100, None, None)
            .unwrap();
        let named = |obj: &SignedObject| entries.iter().find(|r| r.id == obj.id()).unwrap().target;
        assert_eq!(named(&old_gone), Some(old.id()));
        assert_eq!(named(&long_gone), Some(old_too.id()));
        assert_eq!(named(&recent), None);
        assert!(listed(Scope::Discussion, Some(T0)).is_empty());
        assert_eq!(listed(Scope::Content, Some(T0)), [top.id()]);
        // Of one author alone, as `osp-sim`'s node that serves only its
        // owner's records lists.
        let alice = key(1).public();
        let by = |author: &iroh::PublicKey| {
            db.community_ids_by(&gardeners, Scope::Discussion, 0, 100, Some(author), None)
                .unwrap()
                .len()
        };
        assert_eq!((by(&kim.public()), by(&alice)), (7, 0));
    }

    /// ADR 0049, 6.0f: a path of 250 comes in three pages. Jo's remark
    /// sits under 250 others, each under the one before, and the first
    /// under Alice's note. The path from it is listed nearest first, 100
    /// a page, each page asked from the last record of the page before,
    /// and ends with the note at the thread's top. The thread is listed
    /// in the order the node stored it, whatever the dates, and only
    /// that thread.
    #[test]
    fn a_path_of_250_comes_in_three_pages_and_a_thread_in_stored_order() {
        use osp_proto::community::MAX_THREAD_PAGE;
        let (_dir, db) = open();
        let (alice, kim, jo) = (key(1), key(4), key(5));
        let (gardeners, _, top) = gardeners_with_a_note(&db);
        // Each a minute older than the one it's under: dates say nothing
        // of the order.
        let mut chain: Vec<SignedObject> = Vec::new();
        for i in 0..250 {
            let parent = chain.last().unwrap_or(&top);
            let r = remark_at(
                &kim,
                gardeners,
                &top,
                parent,
                &format!("{i}"),
                T0 - i * MINUTE,
            );
            assert_eq!(receive(&db, &r, T0).unwrap(), stored(0), "{i}");
            chain.push(r);
        }
        let tip = remark_at(&jo, gardeners, &top, &chain[249], "Tip", T0);
        receive(&db, &tip, T0).unwrap();

        let mut pages = Vec::new();
        let mut from = tip.id();
        loop {
            let (page, more) = db
                .community_path(&gardeners, &from, MAX_THREAD_PAGE)
                .unwrap();
            from = page.last().unwrap().id;
            pages.push(page);
            if !more {
                break;
            }
        }
        assert_eq!(
            pages.iter().map(Vec::len).collect::<Vec<_>>(),
            [100, 100, 51]
        );
        let path: Vec<ObjectId> = pages.concat().iter().map(|r| r.id).collect();
        let mut expected: Vec<ObjectId> = chain.iter().rev().map(|r| r.id()).collect();
        expected.push(top.id());
        assert_eq!(path, expected);
        assert_eq!(pages[0][0].author, Some(kim.public()));
        assert_eq!(pages[0][0].published_ms, Some(T0 - 249 * MINUTE));
        // From the top, and from a record that isn't here: nothing.
        for id in [top.id(), ObjectId::from_bytes([9; 32])] {
            let (page, more) = db.community_path(&gardeners, &id, MAX_THREAD_PAGE).unwrap();
            assert!(page.is_empty() && !more);
        }

        // Another thread, under another note.
        let other = note(&alice, gardeners, "Beans are in");
        receive(&db, &other, T0).unwrap();
        let elsewhere = remark_at(&kim, gardeners, &other, &other, "Elsewhere", T0);
        receive(&db, &elsewhere, T0).unwrap();
        let mut thread = Vec::new();
        let mut after = 0;
        loop {
            let page = db
                .community_thread(&gardeners, &top.id(), after, MAX_THREAD_PAGE)
                .unwrap();
            let Some(last) = page.last() else { break };
            after = last.seq;
            thread.extend(page.iter().map(|r| r.id));
        }
        let mut expected: Vec<ObjectId> = chain.iter().map(|r| r.id()).collect();
        expected.push(tip.id());
        assert_eq!(thread, expected);

        // A remark sits in its parent's thread, or under its thread's top.
        let across = remark_at(&jo, gardeners, &other, &chain[0], "Across", T0);
        let err = format!("{:#}", receive(&db, &across, T0).unwrap_err());
        assert!(err.contains("in another thread"), "{err}");
        let adrift = remark_at(&jo, gardeners, &top, &other, "Adrift", T0);
        let err = format!("{:#}", receive(&db, &adrift, T0).unwrap_err());
        assert!(err.contains("isn't in its thread"), "{err}");
        // And is let go with its record.
        let conn = db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        crate::db::community_budget::remove_record(
            &tx,
            &gardeners.to_string(),
            &tip.id().to_string(),
        )
        .unwrap();
        tx.commit().unwrap();
        let places: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM community_places WHERE id = ?1",
                params![tip.id().to_string()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(places, 0);
    }

    /// Bob lists and serves what anyone may read (ADR 0045 §2.4), and none
    /// of what he keeps but may not hand over: a deleted record, a delete
    /// whose target hasn't come, another's delete, or a closed kind.
    #[test]
    fn only_what_may_be_read_is_listed_and_served() {
        let (_dir, db) = open();
        let (alice, mallory) = (key(1), key(3));
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice, &mallory]);
        receive(&db, &founded, T0).unwrap();
        let kept = note(&alice, gardeners, "Tomatoes are in");
        let gone = note(&alice, gardeners, "Oops");
        let unseen = note(&alice, gardeners, "Not here yet");
        let taken_back = delete(&alice, gardeners, &gone);
        let early = delete(&alice, gardeners, &unseen);
        let not_hers = delete(&mallory, gardeners, &kept);
        for obj in [&kept, &gone, &taken_back, &early] {
            receive(&db, obj, T0).unwrap();
        }
        // Mallory's is refused once the target is here; one sent before it
        // is kept but counts for nothing.
        assert!(receive(&db, &not_hers, T0).is_err());
        let not_hers = delete(&mallory, gardeners, &unseen);
        receive(&db, &not_hers, T0).unwrap();
        // A closed kind, as a later stage might keep one.
        let closed = ObjectId::from_bytes([0xee; 32]).to_string();
        let signed = serde_json::to_string(&kept).unwrap();
        db.conn()
            .execute_batch(&format!(
                "INSERT INTO community_records
                     (id, seq, community, kind, scope, actor, published_ms, received_ms, signed)
                 VALUES ('{closed}', 999, '{gardeners}', 'ballot', 'membership', '', 0, 0, '{signed}');
                 INSERT INTO community_live
                     (id, community, kind, scope, actor, published_ms, seq)
                 VALUES ('{closed}', '{gardeners}', 'ballot', 'membership', '', 0, 999);"
            ))
            .unwrap();

        // Served only while subscribed, actively (ADR 0047 §4.1).
        assert!(
            db.community_ids(&gardeners, Scope::Administration, 0, 100)
                .unwrap()
                .is_empty()
        );
        assert!(db.activate_subscription(&gardeners, T0).unwrap());

        let listed = |scope, after| -> Vec<ObjectId> {
            let rows = db.community_ids(&gardeners, scope, after, 100).unwrap();
            assert!(rows.windows(2).all(|w| w[0].seq < w[1].seq));
            rows.into_iter().map(|r| r.id).collect()
        };
        assert_eq!(listed(Scope::Administration, 0), [founded.id()]);
        assert_eq!(listed(Scope::Content, 0), [kept.id(), taken_back.id()]);
        assert!(listed(Scope::Membership, 0).is_empty());
        let (kept_seq, _) = db.community_seq_scope(&kept.id()).unwrap();
        assert_eq!(listed(Scope::Content, kept_seq as u64), [taken_back.id()]);
        assert_eq!(
            db.community_ids(&gardeners, Scope::Content, 0, 1)
                .unwrap()
                .len(),
            1
        );

        let served = |obj: &SignedObject| {
            db.community_servable(&gardeners, &obj.id())
                .unwrap()
                .is_some()
        };
        for obj in [&founded, &kept, &taken_back] {
            assert!(served(obj));
        }
        for obj in [&gone, &early, &not_hers, &unseen] {
            assert!(!served(obj));
        }
        let closed: ObjectId = closed.parse().unwrap();
        assert!(
            db.community_servable(&gardeners, &closed)
                .unwrap()
                .is_none()
        );
        // Nor from another community.
        let (_, birds) = founding(&mallory, "Birders", &[&mallory]);
        assert!(db.community_servable(&birds, &kept.id()).unwrap().is_none());

        // Paused, or not subscribed: as for a community it doesn't have.
        assert!(
            db.move_subscription(
                &gardeners,
                SubscriptionState::Active,
                SubscriptionState::Paused,
                T0,
            )
            .unwrap()
        );
        assert!(listed(Scope::Administration, 0).is_empty());
        assert!(!served(&kept));
        db.end_subscription(&gardeners).unwrap().unwrap();
        assert!(listed(Scope::Content, 0).is_empty());
        assert!(!served(&founded));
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

    /// A note by `by` published `minutes` after T0.
    fn note_at(by: &SecretKey, community: CommunityId, text: &str, minutes: i64) -> SignedObject {
        let body = CommunityBody::FixtureNote(FixtureNote {
            content: text.into(),
            media: Vec::new(),
        });
        let published = osp_proto::rfc3339_from_ms((T0 + minutes * MINUTE) as u64);
        sign_dated(by, Some(community), body, published)
    }

    /// Counts the epochs picked from now on, in a temporary table.
    fn count_epochs(db: &Db) {
        db.conn()
            .execute_batch(
                "CREATE TEMP TABLE epochs (n INTEGER);
                 INSERT INTO epochs VALUES (0);
                 CREATE TEMP TRIGGER count_epochs AFTER UPDATE OF epoch ON community_state
                 BEGIN UPDATE epochs SET n = n + 1; END;",
            )
            .unwrap();
    }

    fn epochs(db: &Db) -> i64 {
        db.conn()
            .query_row("SELECT n FROM temp.epochs", [], |r| r.get(0))
            .unwrap()
    }

    /// ADR 0047 §4.5's removal order. Gardeners holds notes 1 to 4, oldest
    /// first, note 2 deleted by its author, and note 4 depending on note 1
    /// (as a reply will on its parent). One record at a time: note 2 goes
    /// first, as a deleted target; then note 3, the oldest nothing needs;
    /// then note 4, and only then note 1. The delete and the founding record
    /// stay. Each removal resets Kim's cursors, and none picks a new epoch
    /// (ADR 0049, 6.0f).
    #[test]
    fn removal_takes_deleted_targets_then_the_oldest_and_never_what_is_needed() {
        let (_dir, db) = open();
        let alice = key(1);
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
        receive(&db, &founded, T0).unwrap();
        db.activate_subscription(&gardeners, T0).unwrap();
        let notes: Vec<SignedObject> = (1..=4)
            .map(|i| note_at(&alice, gardeners, &format!("Note {i}"), i))
            .collect();
        for n in &notes {
            receive(&db, n, T0).unwrap();
        }
        let gone = delete(&alice, gardeners, &notes[1]);
        receive(&db, &gone, T0).unwrap();
        db.conn()
            .execute(
                "INSERT INTO community_deps (record, needs) VALUES (?1, ?2)",
                params![notes[3].id().to_string(), notes[0].id().to_string()],
            )
            .unwrap();
        let bob = key(9).public();
        count_epochs(&db);

        let mut order = Vec::new();
        for _ in 0..4 {
            db.set_community_cursor(&bob, &gardeners, Scope::Content, 7, "e")
                .unwrap();
            let freed = db.remove_ordinary_records(&gardeners, 1, None).unwrap();
            assert!(freed > 0);
            assert_eq!(
                db.community_cursor(&bob, &gardeners, Scope::Content)
                    .unwrap(),
                None,
                "Kim's cursor wasn't reset"
            );
            let left: Vec<usize> = (0..4)
                .filter(|&i| db.community_stored(&notes[i].id()).unwrap())
                .collect();
            order.push(left);
        }
        assert_eq!(order, [vec![0, 2, 3], vec![0, 3], vec![0], vec![]]);
        assert_eq!(db.remove_ordinary_records(&gardeners, 1, None).unwrap(), 0);
        assert_eq!(epochs(&db), 0, "a removal picked a new epoch");
        assert!(db.community_stored(&gone.id()).unwrap());
        assert!(db.community_founded(&gardeners).unwrap());
        let bytes = db.community_record_bytes(&gardeners).unwrap();
        assert_eq!(bytes.all, bytes.essential);
        assert_eq!(db.community_live(&gardeners).unwrap(), [founded.id()]);
    }

    /// ADR 0049, 6.0a: records kept with one another make nothing
    /// essential, and go from the tip. Notes 1 to 4 stand in for a thread,
    /// each kept with the one before as a reply will be with its parent,
    /// and note 5 stands alone, the newest. The community's essential bytes
    /// are what they were before the links. One record at a time: note 4
    /// goes first, the tip, then 3, 2 and 1 as each becomes one, and note 5
    /// last, though note 1 is the oldest of them all. The same four notes
    /// linked by `community_deps`, as the test above has one, would have
    /// made three of them essential.
    #[test]
    fn records_kept_with_one_another_are_never_essential_and_go_from_the_tip() {
        let (_dir, db) = open();
        let alice = key(1);
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
        receive(&db, &founded, T0).unwrap();
        db.activate_subscription(&gardeners, T0).unwrap();
        let notes: Vec<SignedObject> = (1..=5)
            .map(|i| note_at(&alice, gardeners, &format!("Note {i}"), i))
            .collect();
        for n in &notes {
            receive(&db, n, T0).unwrap();
        }
        let before = db.community_record_bytes(&gardeners).unwrap();
        // Each of notes 2 to 4 is kept with the one before it.
        let link = || {
            for pair in notes[..4].windows(2) {
                db.conn()
                    .execute(
                        "INSERT INTO community_kept_with (record, needs) VALUES (?1, ?2)",
                        params![pair[1].id().to_string(), pair[0].id().to_string()],
                    )
                    .unwrap();
            }
        };
        link();
        assert_eq!(db.community_record_bytes(&gardeners).unwrap(), before);

        let mut order = Vec::new();
        for _ in 0..5 {
            assert!(db.remove_ordinary_records(&gardeners, 1, None).unwrap() > 0);
            let left: Vec<usize> = (0..5)
                .filter(|&i| db.community_stored(&notes[i].id()).unwrap())
                .collect();
            order.push(left);
        }
        assert_eq!(
            order,
            [vec![0, 1, 2, 4], vec![0, 1, 4], vec![0, 4], vec![4], vec![]]
        );
        assert_eq!(db.remove_ordinary_records(&gardeners, 1, None).unwrap(), 0);
        let links: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM community_kept_with", [], |r| r.get(0))
            .unwrap();
        assert_eq!(links, 0, "a link outlived the record that had it");
        let bytes = db.community_record_bytes(&gardeners).unwrap();
        assert_eq!(bytes.all, bytes.essential);
        assert_eq!(db.community_live(&gardeners).unwrap(), [founded.id()]);

        // Asked for all the room at once, the whole chain goes in one call.
        for n in &notes {
            receive(&db, n, T0).unwrap();
        }
        link();
        let ordinary = before.all - before.essential;
        assert_eq!(
            db.remove_ordinary_records(&gardeners, ordinary, None)
                .unwrap(),
            ordinary
        );
        assert_eq!(db.community_live(&gardeners).unwrap(), [founded.id()]);
    }

    /// The owner's ordinary records are the last removed for room, and
    /// none goes for a record of her own (ADR 0047, amended 2026-12-11).
    /// Kim's note is the oldest, yet Alice's go first; for Kim's own, only
    /// Alice's go.
    #[test]
    fn the_owners_records_go_last_and_never_for_her_own() {
        let (_dir, db) = open();
        let (alice, kim) = (key(1), key(2));
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice, &kim]);
        receive(&db, &founded, T0).unwrap();
        db.activate_subscription(&gardeners, T0).unwrap();
        let kims = note_at(&kim, gardeners, "Kim's", 1);
        let alices: Vec<SignedObject> = (2..=3)
            .map(|i| note_at(&alice, gardeners, &format!("Alice {i}"), i))
            .collect();
        for n in std::iter::once(&kims).chain(&alices) {
            assert_eq!(receive(&db, n, T0).unwrap(), stored(0));
        }
        let owner = kim.public().to_string();
        let here = |n: &SignedObject| db.community_stored(&n.id()).unwrap();

        let all = db.community_record_bytes(&gardeners).unwrap().all;
        let conn = db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        // For a record of her own: hers are kept.
        let for_her_own = OrdinaryRecords {
            owner: Some(owner.as_str()),
            keep_owner: true,
        };
        let freed = for_her_own
            .give(&tx, &gardeners.to_string(), all)
            .unwrap()
            .removed;
        tx.commit().unwrap();
        drop(conn);
        assert!(freed > 0);
        assert!(here(&kims), "Kim's went for her own");
        assert!(!here(&alices[0]) && !here(&alices[1]));

        for n in &alices {
            receive(&db, n, T0).unwrap();
        }
        assert!(
            db.remove_ordinary_records(&gardeners, 1, Some(owner.as_str()))
                .unwrap()
                > 0
        );
        assert!(here(&kims) && !here(&alices[0]) && here(&alices[1]));
        db.remove_ordinary_records(&gardeners, 1, Some(owner.as_str()))
            .unwrap();
        assert!(here(&kims), "the owner's went before Alice's");
        db.remove_ordinary_records(&gardeners, 1, Some(owner.as_str()))
            .unwrap();
        assert!(!here(&kims), "the owner's last, but still ordinary");
    }

    /// A batch of notes removed together picks no new epoch (ADR 0049,
    /// 6.0f).
    #[test]
    fn a_batch_removed_together_picks_no_epoch() {
        let (_dir, db) = open();
        let alice = key(1);
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
        receive(&db, &founded, T0).unwrap();
        db.activate_subscription(&gardeners, T0).unwrap();
        for i in 0..10 {
            receive(&db, &note_at(&alice, gardeners, &format!("{i}"), i), T0).unwrap();
        }
        count_epochs(&db);
        let all = db.community_record_bytes(&gardeners).unwrap().all;
        assert!(db.remove_ordinary_records(&gardeners, all, None).unwrap() > 0);
        assert_eq!(epochs(&db), 0);
        assert_eq!(db.community_live(&gardeners).unwrap(), [founded.id()]);
    }

    /// Pausing for room removes every record but the founding record if
    /// it fits, or that too; the community then shows nothing, and serves
    /// only its founding record, until it has caught up in every scope it
    /// may read.
    #[test]
    fn pausing_for_room_removes_the_records_and_resuming_waits_to_catch_up() {
        let (_dir, db) = open();
        let alice = key(1);
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
        receive(&db, &founded, T0).unwrap();
        db.activate_subscription(&gardeners, T0).unwrap();
        let tomatoes = note(&alice, gardeners, "Tomatoes are in");
        receive(&db, &tomatoes, T0).unwrap();
        receive(&db, &delete(&alice, gardeners, &tomatoes), T0).unwrap();
        receive(&db, &note(&alice, gardeners, "Beans"), T0).unwrap();

        let remains = db.paused_remains_bytes(&gardeners).unwrap();
        db.pause_for_room(&gardeners, true, 5000, T0).unwrap();
        let sub = db.subscription(&gardeners).unwrap().unwrap();
        assert_eq!(sub.state, SubscriptionState::Paused);
        assert!(sub.room_paused);
        // The founding record, and a tombstone for the delete.
        let bytes = db.community_record_bytes(&gardeners).unwrap();
        assert_eq!(Some(bytes.all), remains);
        assert_eq!(
            bytes.all,
            db.founding_bytes(&gardeners).unwrap().unwrap()
                + crate::db::community_budget::TOMBSTONE_BYTES
        );
        assert!(db.catching_up(&gardeners).unwrap());
        // Tomatoes, sent again by a peer that never had the delete, is
        // stored and never shown; the delete back again ends the tombstone.
        receive(&db, &tomatoes, T0).unwrap();
        assert!(db.community_stored(&tomatoes.id()).unwrap());
        assert!(
            !db.community_live(&gardeners)
                .unwrap()
                .contains(&tomatoes.id())
        );
        let gone = delete(&alice, gardeners, &tomatoes);
        let with_delete = db.community_record_bytes(&gardeners).unwrap().all;
        receive(&db, &gone, T0).unwrap();
        let tombstones: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM community_tombstones", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(tombstones, 0);
        assert!(db.community_record_bytes(&gardeners).unwrap().all > with_delete);

        db.clear_room_pause(&gardeners).unwrap();
        db.move_subscription(
            &gardeners,
            SubscriptionState::Paused,
            SubscriptionState::Active,
            T0,
        )
        .unwrap();
        let beans = note(&alice, gardeners, "Beans again");
        receive(&db, &beans, T0).unwrap();
        assert!(db.community_live(&gardeners).unwrap().is_empty());
        let served = db
            .community_ids(&gardeners, Scope::Content, 0, 100)
            .unwrap();
        assert!(served.is_empty(), "{served:?}");
        assert!(
            db.community_servable(&gardeners, &gardeners.founding())
                .unwrap()
                .is_some()
        );
        assert!(!db.scope_read(&gardeners, Scope::Administration).unwrap());
        assert!(!db.scope_read(&gardeners, Scope::Membership).unwrap());
        assert!(db.scope_read(&gardeners, Scope::Content).unwrap());
        assert_eq!(
            db.community_live(&gardeners).unwrap(),
            [founded.id(), beans.id()]
        );
        db.rebuild_community_views().unwrap();
        assert_eq!(
            db.community_live(&gardeners).unwrap(),
            [founded.id(), beans.id()],
            "a rebuild forgot the tombstone"
        );

        db.pause_for_room(&gardeners, false, 1, T0).unwrap();
        assert_eq!(db.community_record_bytes(&gardeners).unwrap().all, 0);
        assert!(!db.community_founded(&gardeners).unwrap());
    }

    /// What a subscription paused for room needs is kept from the pause
    /// that took it from active, for the node to resume it by (ADR 0047,
    /// amended 2026-12-17). A second pass over it, with only its founding
    /// record left, doesn't lower it. Once the owner pauses it herself the
    /// node has nothing to resume it by, and another pass gives it nothing.
    /// A subscription the owner paused before the node found it too large
    /// is never the node's to resume.
    #[test]
    fn what_a_room_pause_needs_is_kept_only_for_a_pause_the_node_made() {
        let (_dir, db) = open();
        let alice = key(1);
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
        receive(&db, &founded, T0).unwrap();
        db.activate_subscription(&gardeners, T0).unwrap();
        let shown = || {
            let sub = db.subscription(&gardeners).unwrap().unwrap();
            (sub.state, sub.room_paused, sub.room_needed)
        };
        assert_eq!(shown(), (SubscriptionState::Active, false, None));

        db.pause_for_room(&gardeners, true, 5000, T0).unwrap();
        assert_eq!(shown(), (SubscriptionState::Paused, true, Some(5000)));
        db.pause_for_room(&gardeners, true, 300, T0).unwrap();
        assert_eq!(shown(), (SubscriptionState::Paused, true, Some(5000)));

        // The owner pauses it herself.
        db.keep_room_pause(&gardeners).unwrap();
        assert_eq!(shown(), (SubscriptionState::Paused, true, None));
        db.pause_for_room(&gardeners, true, 300, T0).unwrap();
        assert_eq!(shown(), (SubscriptionState::Paused, true, None));

        // Resumed by her, then paused by her before the node finds it too
        // large.
        db.clear_room_pause(&gardeners).unwrap();
        for (from, to) in [
            (SubscriptionState::Paused, SubscriptionState::Active),
            (SubscriptionState::Active, SubscriptionState::Paused),
        ] {
            assert!(db.move_subscription(&gardeners, from, to, T0).unwrap());
        }
        assert_eq!(shown(), (SubscriptionState::Paused, false, None));
        db.pause_for_room(&gardeners, true, 7000, T0).unwrap();
        assert_eq!(shown(), (SubscriptionState::Paused, true, None));

        db.note_room_resumed(&gardeners, T0 + 5).unwrap();
        let sub = db.subscription(&gardeners).unwrap().unwrap();
        assert_eq!(sub.room_resumed_ms, Some(T0 + 5));
    }

    /// Former subscriptions keep their founding record and the owner's own
    /// declarations, at most 100 of them, the oldest going first. Removing
    /// one subscribes nobody; one subscribed again catches up first.
    #[test]
    fn former_subscriptions_keep_their_remains_up_to_100() {
        let (_dir, db) = open();
        let alice = key(1);
        let mut communities = Vec::new();
        for i in 0..101 {
            let (founded, c) = founding(&alice, &format!("Club {i}"), &[&alice]);
            receive(&db, &founded, T0).unwrap();
            db.activate_subscription(&c, T0).unwrap();
            let declared = sign(
                &alice,
                Some(c),
                CommunityBody::Participation(Participation {}),
            );
            receive(&db, &declared, T0).unwrap();
            receive(&db, &note(&alice, c, "Hello"), T0).unwrap();
            db.end_subscription(&c).unwrap();
            let withdrawn = sign(
                &alice,
                Some(c),
                CommunityBody::Withdrawal(Withdrawal {
                    declaration: declared.id(),
                }),
            );
            receive(&db, &withdrawn, T0).unwrap();
            db.leave_remains(&c, Some(&declared.id()), T0 + i).unwrap();
            communities.push(c);
        }
        let former = db.former_subscriptions().unwrap();
        assert_eq!(former.len(), 100);
        assert_eq!(former[0].0, communities[1]);
        assert!(!db.community_founded(&communities[0]).unwrap());
        let last = communities[100];
        let kinds: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM community_records WHERE community = ?1",
                params![last.to_string()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kinds, 3, "founding, participation and withdrawal");
        assert_eq!(former[99].1, db.community_record_bytes(&last).unwrap().all);

        db.remove_former(&communities[50]).unwrap();
        assert!(db.subscription(&communities[50]).unwrap().is_none());
        assert_eq!(db.community_record_bytes(&communities[50]).unwrap().all, 0);

        assert!(db.subscribe_again(&last).unwrap());
        db.activate_subscription(&last, T0).unwrap();
        assert!(db.catching_up(&last).unwrap());
        db.remove_former(&last).unwrap();
        assert!(
            db.community_founded(&last).unwrap(),
            "a subscription's records went"
        );
    }

    /// A record waiting for one it depends on counts while it waits, and
    /// the same once it's stored: never twice, never not at all.
    #[test]
    fn a_waiting_record_counts_once() {
        let (_dir, db) = open();
        let alice = key(1);
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice]);
        let early = note(&alice, gardeners, "Before its community");
        let size = serde_json::to_string(&early).unwrap().len() as u64;
        assert!(matches!(
            receive(&db, &early, T0).unwrap(),
            Received::Waiting { .. }
        ));
        assert_eq!(db.community_record_bytes(&gardeners).unwrap().all, size);
        receive(&db, &founded, T0).unwrap();
        let founded_size = serde_json::to_string(&founded).unwrap().len() as u64;
        let bytes = db.community_record_bytes(&gardeners).unwrap();
        assert_eq!(bytes.all, size + founded_size);
        assert_eq!(bytes.essential, founded_size);
    }

    /// Admission happens after the checks: a delete by someone who didn't
    /// write the note removes nothing to make its room, and one with no
    /// room at all is only checked.
    #[test]
    fn nothing_is_removed_for_a_record_that_fails_its_checks() {
        let (_dir, db) = open();
        let (alice, mallory) = (key(1), key(3));
        let (founded, gardeners) = founding(&alice, "Gardeners", &[&alice, &mallory]);
        receive(&db, &founded, T0).unwrap();
        db.activate_subscription(&gardeners, T0).unwrap();
        let notes: Vec<SignedObject> = (0..3)
            .map(|i| note_at(&alice, gardeners, &format!("{i}"), i))
            .collect();
        for n in &notes {
            receive(&db, n, T0).unwrap();
        }
        let before = db.community_record_bytes(&gardeners).unwrap();
        let epoch = db.community_epoch().unwrap();
        let make_room = Admission {
            removals: vec![(gardeners, 1)],
            ..Admission::default()
        };
        let forged = delete(&mallory, gardeners, &notes[2]);
        let refused = db.receive_admitted(&forged, None, T0, |o| o.verify(), Some(&make_room));
        assert!(refused.is_err(), "{refused:?}");
        assert_eq!(db.community_record_bytes(&gardeners).unwrap(), before);
        assert_eq!(db.community_epoch().unwrap(), epoch);

        // Checked only: it passed, and nothing is stored or removed.
        let real = delete(&alice, gardeners, &notes[2]);
        let only = Admission {
            check_only: true,
            ..Admission::default()
        };
        let checked = db
            .receive_admitted(&real, None, T0, |o| o.verify(), Some(&only))
            .unwrap();
        assert_eq!(checked.received, Received::NoRoom { essential: true });
        assert!(!db.community_stored(&real.id()).unwrap());
        assert_eq!(db.community_record_bytes(&gardeners).unwrap(), before);

        // Admitted: the oldest note goes in the same transaction.
        let stored = db
            .receive_admitted(&real, None, T0, |o| o.verify(), Some(&make_room))
            .unwrap();
        assert_eq!(stored.received, Received::Stored { woke: 0 });
        assert!(!db.community_stored(&notes[0].id()).unwrap());
        // Removing for a record's room picks no new epoch (ADR 0049, 6.0f).
        assert_eq!(db.community_epoch().unwrap(), epoch);
    }
}
