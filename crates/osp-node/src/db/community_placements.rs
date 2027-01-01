//! Placements and receipts in the store (ADR 0049, 6.1): when a node takes
//! a placement, when it shows and serves it, when it counts, and what the
//! node's own receipt needs.
//!
//! **Taking one.** A placement comes with its post beside it, and is
//! taken only with it. A node takes it on its **authority** if it comes
//! within 24 hours of its date and its authority is good by the node's
//! own records, now: a Writer with standing, or a sponsor who could still
//! sponsor and whose sponsorship the node holds no withdrawal of. Then the
//! node shows and serves it at once, or no witness could see it. A node
//! that meets it later, or can't find its authority good, **goes by the
//! receipts alone**: the placement waits in the pending table, its
//! receipts wait there for it, and it's taken once two of them count. So
//! nothing is stored for a placement that no member's standing is behind,
//! and a flood of them costs a node its pending table's 20 minutes, as
//! any record whose evidence never comes does.
//!
//! **One that a later placement names.** An author whose placement wasn't
//! confirmed places the post again, naming the first in `after`, and the
//! second is kept with the first. So a node that takes the second takes
//! the first with it, though nothing proves the first: held, not shown,
//! and served to whoever is offered the second, so that they can take it
//! too.
//!
//! **Showing one.** One taken on its authority is shown for 72 hours from
//! its date. If two receipts haven't come by then the node stops showing
//! and serving it, and lets its files go, until they do.
//!
//! **Counting.** A placement counts once two receipts held for it count:
//! by different members, neither its author nor its sponsor, in time by
//! their signed dates, each with a basis that holds at its date
//! (`placement::counts`). That's kept, and nothing later undoes it: after
//! that the receipts are its proof.
//!
//! **Receipts kept.** One a witness, and four a placement: those the
//! node has checked first, then the lowest IDs. A receipt whose basis
//! names vouchers still being walked is kept, and doesn't count and isn't
//! served until they're found valid: a node passes on only what it has
//! checked, as with vouchers. Anyone can sign a receipt that never will
//! be checked, so one stands in for no witness, never takes a checked
//! receipt's place, and gives its own up to one.
//!
//! What a node keeps here beyond its records is what only it knows: that
//! it took a placement in its first day and found its authority good.
//! That can't be read from the records again, so these tables aren't
//! views.

use std::collections::HashMap;

use anyhow::{Context, Result};
use iroh::PublicKey;
use osp_proto::{
    ObjectId, Payload, SignedObject,
    community::{CommunityId, CommunityRecord, Scope},
    placement::{self, Authority, PlacementFacts, ReceiptFacts},
    rpc::NotPlacedYet,
    sponsorship::{self, SponsorshipFacts},
    standing::{self, BasisCheck, IssuerBasis},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::{
    Db, blocks, community_asking::goes_sponsored, community_behind::Behind,
    community_posting::NotPlaced, community_sponsorship, community_standing, community_threads,
    community_vouching, community_walk, community_writer::parsed,
};

pub(super) const PLACEMENT: &str = "placement";
pub(super) const RECEIPT: &str = "receipt";

/// The migration for placements and receipts.
///
/// `community_content`: the post a held placement names, as it was signed.
/// It comes and goes with its record, and its bytes are counted in the
/// record's own, which never change.
///
/// `community_placements`: a row for each held placement. `shown`: this
/// node took it within 24 hours of its date and found its authority good,
/// and its 72 hours aren't over. `confirmed`: two receipts held for it
/// count.
///
/// `community_receipts`: a row for each held receipt. `counts`: its basis
/// holds at its date; 0 while a voucher it names is still being walked.
///
/// `community_lists_read`: when a peer's list of a community's scope was
/// last read to its end. A witness signs nothing unless that was within
/// the last hour in each scope authority is read from.
///
/// `community_placing`: a placement the owner asked for that this node
/// hasn't signed yet. Only the post and when: what it names is read when
/// it's signed.
///
/// `community_list_served`: when some node last read this node's list of
/// a community's posts to its end. An author's node signs a placement
/// only if that was in the last 24 hours. One time a community: nothing
/// of who asked.
///
/// `community_pending.beside`: the post that came beside a placement that
/// waits.
pub(super) const PLACEMENTS_STEP: &str = "
    CREATE TABLE community_content (
        record TEXT PRIMARY KEY,
        post   TEXT NOT NULL
    ) WITHOUT ROWID;
    CREATE TABLE community_placements (
        id           TEXT PRIMARY KEY,
        community    TEXT NOT NULL,
        thread       TEXT NOT NULL,
        post         TEXT NOT NULL,
        author       TEXT NOT NULL,
        published_ms INTEGER NOT NULL,
        shown        INTEGER NOT NULL DEFAULT 0,
        confirmed    INTEGER NOT NULL DEFAULT 0
    ) WITHOUT ROWID;
    CREATE INDEX community_placements_by_thread ON community_placements (community, thread);
    CREATE INDEX community_placements_open ON community_placements (community)
        WHERE confirmed = 0;
    CREATE TABLE community_receipts (
        id           TEXT PRIMARY KEY,
        placement    TEXT NOT NULL,
        community    TEXT NOT NULL,
        witness      TEXT NOT NULL,
        counts       INTEGER NOT NULL DEFAULT 0
    ) WITHOUT ROWID;
    CREATE INDEX community_receipts_by_placement ON community_receipts (placement);
    CREATE INDEX community_receipts_unproved ON community_receipts (community)
        WHERE counts = 0;
    CREATE TRIGGER community_placements_forget AFTER DELETE ON community_records
    BEGIN
        DELETE FROM community_content WHERE record = OLD.id;
        DELETE FROM community_placements WHERE id = OLD.id;
        DELETE FROM community_receipts WHERE id = OLD.id;
    END;
    CREATE TABLE community_lists_read (
        community TEXT NOT NULL,
        scope     TEXT NOT NULL,
        at_ms     INTEGER NOT NULL,
        PRIMARY KEY (community, scope)
    ) WITHOUT ROWID;
    CREATE TABLE community_placing (
        community    TEXT NOT NULL,
        post         TEXT NOT NULL,
        requested_ms INTEGER NOT NULL,
        PRIMARY KEY (community, post)
    ) WITHOUT ROWID;
    CREATE TABLE community_list_served (
        community TEXT PRIMARY KEY,
        at_ms     INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE TRIGGER community_lists_read_forget AFTER DELETE ON community_subscriptions
    BEGIN
        DELETE FROM community_lists_read WHERE community = OLD.community;
        DELETE FROM community_placing WHERE community = OLD.community;
        DELETE FROM community_list_served WHERE community = OLD.community;
    END;
    ALTER TABLE community_pending ADD COLUMN beside TEXT;
";

/// Keeps the owner's request for `post` to be placed in `community`, if they
/// subscribe to it: one made as they left would wait until they came back,
/// and be done then without being asked for. Said again, it's from now: what
/// was known by then counts (`Db::goes_sponsored`).
pub(super) fn ask_placing(
    conn: &Connection,
    community: &CommunityId,
    post: &ObjectId,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO community_placing (community, post, requested_ms)
         SELECT ?1, ?2, ?3
         WHERE EXISTS (SELECT 1 FROM community_subscriptions WHERE community = ?1)
         ON CONFLICT (community, post) DO UPDATE SET requested_ms = excluded.requested_ms",
        params![community.to_string(), post.to_string(), now],
    )?;
    Ok(())
}

/// The scopes a placement's authority is read from (6.1): a witness has
/// read a peer's list to its end in each, in the last hour. Sponsorships
/// and their withdrawals are in content.
pub(crate) const AUTHORITY_SCOPES: [Scope; 4] = [
    Scope::Administration,
    Scope::Moderation,
    Scope::Membership,
    Scope::Content,
];

/// How often at most the time in `community_list_served` is written: a
/// busy node answers that list many times a minute.
const LIST_SERVED_EVERY_MS: i64 = 10 * 60 * 1000;

/// How a node takes a placement that has passed its checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Taking {
    /// On its authority, within its first day: shown and served at once.
    Shown,
    /// On two receipts that wait for it and count.
    Proved,
    /// As the record a later placement names in `after`, where the node
    /// takes that one: held with it, not shown.
    Named,
    /// Neither yet: it waits for its receipts.
    Unproved,
}

/// The stored record `id` of `community`, parsed, if it's here.
fn held_record(
    conn: &Connection,
    community: &CommunityId,
    id: &ObjectId,
) -> Result<Option<CommunityRecord>> {
    let signed: Option<String> = conn
        .query_row(
            "SELECT signed FROM community_records WHERE id = ?1 AND community = ?2",
            params![id.to_string(), community.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    signed.map(|s| parsed(&s)).transpose()
}

/// Whether the node holds a withdrawal of `sponsorship` by `sponsor`.
fn withdrawn(
    conn: &Connection,
    community: &CommunityId,
    sponsorship: &ObjectId,
    sponsor: &PublicKey,
) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM community_records r
             JOIN community_deps d ON d.record = r.id
             WHERE r.community = ?1 AND r.actor = ?2 AND r.kind = 'sponsorship_withdrawal'
               AND d.needs = ?3",
            params![
                community.to_string(),
                sponsor.to_string(),
                sponsorship.to_string()
            ],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Whether `p`'s authority is good by this node's records at `now` (6.1):
/// what it names shows its author, or its sponsor, a Writer, Moderator or
/// Founder with standing at its date, and they could still do it now. For
/// a sponsorship: the node holds it, it's the one the placement names by
/// the sponsor it names, for this post and author and dated at most 14
/// days before, and the node holds no withdrawal of it.
///
/// Unknown is not good: a node that can't tell goes by the receipts.
pub(super) fn authority_good(
    tx: &Transaction,
    community: &CommunityId,
    p: &PlacementFacts,
    now: i64,
) -> Result<bool> {
    let (claim, answers) = match &p.authority {
        Authority::Writer { .. } => (
            p.writer_claim()
                .context("a Writer's placement has a claim")?,
            p.author,
        ),
        Authority::Sponsorship { sponsorship, .. } => {
            let Some(record) = held_record(tx, community, sponsorship)? else {
                return Ok(false);
            };
            let Some(s) = SponsorshipFacts::of(*sponsorship, &record) else {
                return Ok(false);
            };
            if !p.placed_by(&s) || withdrawn(tx, community, &s.id, &s.sponsor)? {
                return Ok(false);
            }
            let sponsor = s.sponsor;
            (s, sponsor)
        }
    };
    if community_sponsorship::check(tx, community, &claim)? != BasisCheck::Holds {
        return Ok(false);
    }
    let current = community_standing::StandingAt::load(tx, community)?.of(tx, &answers, now)?;
    Ok(sponsorship::may_sponsor(&current))
}

/// Whether `r`'s basis shows its witness a recognized member at its date.
pub(super) fn receipt_basis(
    tx: &Transaction,
    community: &CommunityId,
    r: &ReceiptFacts,
) -> Result<BasisCheck> {
    let evidence = community_walk::evidence(tx, community, &r.member_basis)?;
    Ok(standing::basis_check(
        &r.witness,
        r.published_ms,
        &r.member_basis,
        &evidence,
    ))
}

/// The receipts that wait in the pending table for the placement `id`,
/// whose basis holds. Their signatures were checked when they came.
fn proved_waiting(
    tx: &Transaction,
    community: &CommunityId,
    id: &ObjectId,
) -> Result<Vec<ReceiptFacts>> {
    let waiting: Vec<(String, String)> = tx
        .prepare(
            "SELECT p.id, p.signed FROM community_waits w
             JOIN community_pending p ON p.id = w.waiting
             WHERE w.missing = ?1 AND p.community = ?2",
        )?
        .query_map(params![id.to_string(), community.to_string()], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut proved = Vec::new();
    for (rid, signed) in waiting {
        let Some(r) = ReceiptFacts::of(rid.parse()?, &parsed(&signed)?) else {
            continue;
        };
        if receipt_basis(tx, community, &r)? == BasisCheck::Holds {
            proved.push(r);
        }
    }
    Ok(proved)
}

/// The most placements of one post looked through, each naming the one
/// before: the bound stage 6.3 puts on a thread's chain (ADR 0049).
pub(super) const MAX_CHAIN: usize = 16;

/// How the node takes `p`, which came at `arrived`, at `now`.
/// `with_post`: its post came beside it and was held against it.
///
/// A placement is taken on its authority only with its post (6.3,
/// corrected on review). Without the post the node can't tell whose post
/// the placement names, so a Writer could open a thread on anyone's post
/// by placing its ID and taking it out again. One that came without its
/// post needs two receipts, whose witnesses held the post, or a later
/// link that is taken.
pub(super) fn taking(
    tx: &Transaction,
    community: &CommunityId,
    p: &PlacementFacts,
    with_post: bool,
    arrived: i64,
    now: i64,
) -> Result<Taking> {
    taking_at(tx, community, p, with_post, arrived, now, 1)
}

fn taking_at(
    tx: &Transaction,
    community: &CommunityId,
    p: &PlacementFacts,
    with_post: bool,
    arrived: i64,
    now: i64,
    link: usize,
) -> Result<Taking> {
    if with_post
        && placement::fresh(p.published_ms, arrived)
        && authority_good(tx, community, p, now)?
    {
        return Ok(Taking::Shown);
    }
    let proved = proved_waiting(tx, community, &p.id)?;
    if placement::counts(p, &proved) {
        return Ok(Taking::Proved);
    }
    // A later placement of the post waits for this one, and would be
    // taken itself: this one is held with it. So is one whose withdrawal
    // waits here with the placement that put the post back (6.3).
    if link < MAX_CHAIN {
        for (later, came, with_post) in community_threads::later_waiting(tx, community, p)? {
            if taking_at(tx, community, &later, with_post, came, now, link + 1)? != Taking::Unproved
            {
                return Ok(Taking::Named);
            }
        }
    }
    Ok(Taking::Unproved)
}

/// What becomes of a receipt that has passed its checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Keeping {
    Kept,
    /// Kept in place of this one: its witness's other, or the last of
    /// four.
    InPlaceOf(ObjectId),
    /// Not kept: the node holds one of its witness's that comes before
    /// it, or four that do.
    NotKept,
}

/// Whether the node keeps `r` (6.1): one a witness and four a placement.
/// Those it has checked come first, then the lowest IDs. `counts`: `r`'s
/// basis holds.
///
/// A receipt whose basis the node can't check yet is kept, so that it
/// counts once its vouchers are walked. Anyone can sign one that never
/// will be checked, with as low an ID as they like, so one never takes a
/// checked receipt's place, and gives its own up to one.
pub(super) fn keeping(tx: &Transaction, r: &ReceiptFacts, counts: bool) -> Result<Keeping> {
    // Checked first, then by ID: the lowest comes first.
    type Rank = (bool, ObjectId);
    let mut held: Vec<(Rank, PublicKey)> = Vec::new();
    for (id, witness, counted) in tx
        .prepare("SELECT id, witness, counts FROM community_receipts WHERE placement = ?1")?
        .query_map(params![r.placement.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, bool>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    {
        held.push(((!counted, id.parse()?), witness.parse()?));
    }
    let rank: Rank = (!counts, r.id);
    let last = match held.iter().find(|(_, w)| *w == r.witness) {
        Some((same, _)) => *same,
        None if held.len() < placement::MAX_RECEIPTS => return Ok(Keeping::Kept),
        None => held.iter().map(|(k, _)| *k).max().context("four held")?,
    };
    Ok(match rank < last {
        true => Keeping::InPlaceOf(last.1),
        false => Keeping::NotKept,
    })
}

/// Notes a placement just stored, with its post if the node keeps it:
/// one that came without, or whose post is deleted, has none (6.3).
pub(super) fn stored_placement(
    tx: &Transaction,
    p: &PlacementFacts,
    post: Option<&str>,
    shown: bool,
) -> Result<()> {
    if let Some(post) = post {
        tx.execute(
            "INSERT INTO community_content (record, post) VALUES (?1, ?2)",
            params![p.id.to_string(), post],
        )?;
    }
    tx.execute(
        "INSERT INTO community_placements
             (id, community, thread, post, author, published_ms, shown, confirmed)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)",
        params![
            p.id.to_string(),
            p.community.to_string(),
            p.thread().to_string(),
            p.post.to_string(),
            p.author.to_string(),
            p.published_ms,
            shown
        ],
    )?;
    Ok(())
}

/// Notes a receipt just stored, and whether it counts yet.
pub(super) fn stored_receipt(tx: &Transaction, r: &ReceiptFacts, counts: bool) -> Result<()> {
    tx.execute(
        "INSERT INTO community_receipts (id, placement, community, witness, counts)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            r.id.to_string(),
            r.placement.to_string(),
            r.community.to_string(),
            r.witness.to_string(),
            counts
        ],
    )?;
    Ok(())
}

/// The held receipts of the placement `id` that count.
fn counting(tx: &Transaction, community: &CommunityId, id: &ObjectId) -> Result<Vec<ReceiptFacts>> {
    let rows: Vec<(String, String)> = tx
        .prepare(
            "SELECT c.id, r.signed FROM community_receipts c
             JOIN community_records r ON r.id = c.id
             WHERE c.placement = ?1 AND c.community = ?2 AND c.counts = 1",
        )?
        .query_map(params![id.to_string(), community.to_string()], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut receipts = Vec::new();
    for (rid, signed) in rows {
        receipts.extend(ReceiptFacts::of(rid.parse()?, &parsed(&signed)?));
    }
    Ok(receipts)
}

/// Confirms the placement `id` if two receipts held for it count now.
/// True if that's new. One the node wasn't showing is served from here,
/// so it gets a new place in the node's list, after every peer's cursor
/// (ADR 0049, 6.0f), and its files are wanted again.
pub(super) fn confirm(tx: &Transaction, community: &CommunityId, id: &ObjectId) -> Result<bool> {
    let state: Option<(bool, bool)> = tx
        .query_row(
            "SELECT shown, confirmed FROM community_placements WHERE id = ?1",
            params![id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((shown, false)) = state else {
        return Ok(false);
    };
    let Some(record) = held_record(tx, community, id)? else {
        return Ok(false);
    };
    let p = PlacementFacts::of(*id, &record).context("a stored placement isn't one")?;
    if !placement::counts(&p, &counting(tx, community, id)?) {
        return Ok(false);
    }
    tx.execute(
        "UPDATE community_placements SET confirmed = 1 WHERE id = ?1",
        params![id.to_string()],
    )?;
    if !shown {
        new_place(tx, id)?;
    }
    // Its files are wanted from now, if its author's chain ends in it
    // and the post isn't deleted (6.3).
    community_threads::settle(
        tx,
        community,
        &p.thread().to_string(),
        &p.author.to_string(),
    )?;
    Ok(true)
}

/// Gives the record `id` a new place in the node's list, after every
/// peer's cursor (ADR 0049, 6.0f): the node serves it from now, and a
/// peer that passed its old place wouldn't be listed it otherwise.
fn new_place(tx: &Transaction, id: &ObjectId) -> Result<()> {
    let seq = super::community::next_seq(tx)?;
    tx.execute(
        "UPDATE community_records SET seq = ?2 WHERE id = ?1",
        params![id.to_string(), seq],
    )?;
    tx.execute(
        "UPDATE community_live SET seq = ?2 WHERE id = ?1",
        params![id.to_string(), seq],
    )?;
    Ok(())
}

/// What a round's look at a community's placements did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PlacementsRound {
    /// Placements confirmed by receipts whose vouchers were found valid
    /// since.
    pub confirmed: usize,
    /// Placements no longer shown: 72 hours without two receipts.
    pub unshown: usize,
    /// Receipts removed: a voucher they name was found not to count.
    pub refused: usize,
}

/// A held placement, as the owner or a reader is told of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PlacementState {
    pub id: ObjectId,
    pub post: ObjectId,
    pub author: PublicKey,
    pub published_ms: i64,
    /// Shown on its authority, in its first 72 hours.
    pub shown: bool,
    /// Two receipts held for it count.
    pub confirmed: bool,
    /// Receipts held for it, counting or not yet.
    pub receipts: usize,
}

/// What the owner's node names to place a post.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Placing {
    pub authority: Authority,
    pub after: Option<ObjectId>,
}

impl Db {
    /// A peer's list of `community` in `scope` was read to its end at
    /// `now`.
    pub(crate) fn list_read(&self, community: &CommunityId, scope: Scope, now: i64) -> Result<()> {
        self.conn()
            .prepare_cached(
                "INSERT INTO community_lists_read (community, scope, at_ms)
                 SELECT ?1, ?2, ?3
                 WHERE EXISTS (SELECT 1 FROM community_subscriptions WHERE community = ?1)
                 ON CONFLICT (community, scope) DO UPDATE SET at_ms = excluded.at_ms",
            )?
            .execute(params![community.to_string(), scope.as_str(), now])?;
        Ok(())
    }

    /// Whether a peer's list was read to its end within the last hour in
    /// each scope a placement's authority is read from (6.1).
    pub(crate) fn authority_lists_read(&self, community: &CommunityId, now: i64) -> Result<bool> {
        let read: i64 = self.conn().query_row(
            "SELECT COUNT(*) FROM community_lists_read
             WHERE community = ?1 AND scope IN (?2, ?3, ?4, ?5) AND at_ms > ?6",
            params![
                community.to_string(),
                AUTHORITY_SCOPES[0].as_str(),
                AUTHORITY_SCOPES[1].as_str(),
                AUTHORITY_SCOPES[2].as_str(),
                AUTHORITY_SCOPES[3].as_str(),
                now - placement::LISTS_READ_WITHIN_MS
            ],
            |r| r.get(0),
        )?;
        Ok(read == AUTHORITY_SCOPES.len() as i64)
    }

    /// Some node read this node's list of `community`'s posts to its end
    /// at `now`. Written at most every 10 minutes, so the time kept is at
    /// most that much earlier than the last read. Nothing of who asked is
    /// kept.
    pub(crate) fn list_served(&self, community: &CommunityId, now: i64) -> Result<()> {
        if self.list_served_since(community, now - LIST_SERVED_EVERY_MS)? {
            return Ok(());
        }
        self.conn()
            .prepare_cached(
                "INSERT INTO community_list_served (community, at_ms)
                 SELECT ?1, ?2
                 WHERE EXISTS (SELECT 1 FROM community_subscriptions WHERE community = ?1)
                 ON CONFLICT (community) DO UPDATE SET at_ms = excluded.at_ms",
            )?
            .execute(params![community.to_string(), now])?;
        Ok(())
    }

    /// Sets when this node's list of `community`'s posts was last read,
    /// as if that were `at`.
    #[cfg(test)]
    pub(crate) fn set_list_served(&self, community: &CommunityId, at: i64) -> Result<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO community_list_served (community, at_ms) VALUES (?1, ?2)",
            params![community.to_string(), at],
        )?;
        Ok(())
    }

    /// Whether some node read this node's list of `community`'s posts to
    /// its end after `since`.
    pub(crate) fn list_served_since(&self, community: &CommunityId, since: i64) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM community_list_served
                                WHERE community = ?1 AND at_ms > ?2)",
            )?
            .query_row(params![community.to_string(), since], |r| r.get(0))?)
    }

    /// The owner asked at `now` for `post` to be placed in `community`, or
    /// asked again.
    pub(crate) fn ask_placing(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        now: i64,
    ) -> Result<()> {
        ask_placing(&self.conn(), community, post, now)
    }

    /// The posts the owner asked to be placed in `community` whose
    /// placement isn't signed yet, the first asked first.
    pub(crate) fn placing_asked(&self, community: &CommunityId) -> Result<Vec<ObjectId>> {
        let posts: Vec<String> = self
            .conn()
            .prepare_cached(
                "SELECT post FROM community_placing WHERE community = ?1
                 ORDER BY requested_ms, post",
            )?
            .query_map(params![community.to_string()], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        posts.into_iter().map(|p| p.parse()).collect()
    }

    /// When the owner asked for `post` to be placed in `community`, if its
    /// placement isn't signed yet.
    pub(crate) fn placing_asked_at(
        &self,
        community: &CommunityId,
        post: &ObjectId,
    ) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT requested_ms FROM community_placing WHERE community = ?1 AND post = ?2",
            )?
            .query_row(params![community.to_string(), post.to_string()], |r| {
                r.get(0)
            })
            .optional()?)
    }

    /// Forgets that the owner asked for `post` to be placed in
    /// `community`: signed, taken back, or the post is gone. True if it
    /// was waiting.
    pub(crate) fn forget_placing(&self, community: &CommunityId, post: &ObjectId) -> Result<bool> {
        Ok(self.conn().execute(
            "DELETE FROM community_placing WHERE community = ?1 AND post = ?2",
            params![community.to_string(), post.to_string()],
        )? > 0)
    }

    /// The post a held placement names, as signed, to send beside it.
    pub(crate) fn community_post_beside(&self, id: &ObjectId) -> Result<Option<SignedObject>> {
        let json: Option<String> = self
            .conn()
            .prepare_cached("SELECT post FROM community_content WHERE record = ?1")?
            .query_row(params![id.to_string()], |r| r.get(0))
            .optional()?;
        json.map(|j| serde_json::from_str(&j).context("corrupt post beside a placement"))
            .transpose()
    }

    /// The placement `id`, if it's held: whether it's shown, confirmed,
    /// and how many receipts are held for it.
    pub(crate) fn placement_state(&self, id: &ObjectId) -> Result<Option<PlacementState>> {
        let row: Option<(String, String, i64, bool, bool, i64)> = self
            .conn()
            .query_row(
                "SELECT p.post, p.author, p.published_ms, p.shown, p.confirmed,
                        (SELECT COUNT(*) FROM community_receipts c WHERE c.placement = p.id)
                 FROM community_placements p WHERE p.id = ?1",
                params![id.to_string()],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )
            .optional()?;
        row.map(|(post, author, published_ms, shown, confirmed, receipts)| {
            Ok(PlacementState {
                id: *id,
                post: post.parse()?,
                author: author.parse()?,
                published_ms,
                shown,
                confirmed,
                receipts: receipts.max(0) as usize,
            })
        })
        .transpose()
    }

    /// The placement the held placement `id` names in `after`, if it
    /// names one: none if it names nothing, or a withdrawal.
    fn placement_after(&self, id: &ObjectId) -> Result<Option<ObjectId>> {
        let named: Option<String> = self
            .conn()
            .prepare_cached(
                "SELECT k.needs FROM community_kept_with k
                 JOIN community_placements p ON p.id = k.needs
                 WHERE k.record = ?1",
            )?
            .query_row(params![id.to_string()], |r| r.get(0))
            .optional()?;
        named.map(|n| n.parse()).transpose()
    }

    /// The placements of `post` held in `community`, oldest first by their
    /// signed dates: one thread, whatever placements of the post come and
    /// go.
    pub(crate) fn placements_of(
        &self,
        community: &CommunityId,
        post: &ObjectId,
    ) -> Result<Vec<PlacementState>> {
        let thread = osp_proto::community::thread_id(community, post);
        let ids: Vec<String> = self
            .conn()
            .prepare(
                "SELECT id FROM community_placements WHERE community = ?1 AND thread = ?2
                 ORDER BY published_ms, id",
            )?
            .query_map(params![community.to_string(), thread.to_string()], |r| {
                r.get(0)
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut placements = Vec::new();
        for id in ids {
            placements.extend(self.placement_state(&id.parse()?)?);
        }
        Ok(placements)
    }

    /// A round's look at `community`'s placements at `now`: receipts whose
    /// vouchers have been walked since are counted, or removed if they
    /// turned out not to count; placements they confirm are confirmed; and
    /// one shown for 72 hours without two receipts stops being shown, its
    /// files no longer wanted for it. The answers that brought those receipts
    /// are told what was found of them.
    pub(crate) fn placements_round(
        &self,
        community: &CommunityId,
        now: i64,
    ) -> Result<PlacementsRound> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let mut round = PlacementsRound::default();
        // What's found of each receipt, for the answers that brought it.
        let mut found: HashMap<ObjectId, Behind> = HashMap::new();
        let unproved: Vec<(String, String)> = tx
            .prepare_cached(
                "SELECT c.id, r.signed FROM community_receipts c
                 JOIN community_records r ON r.id = c.id
                 WHERE c.community = ?1 AND c.counts = 0",
            )?
            .query_map(params![c], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, signed) in unproved {
            let Some(r) = ReceiptFacts::of(id.parse()?, &parsed(&signed)?) else {
                continue;
            };
            let behind = match receipt_basis(&tx, community, &r)? {
                BasisCheck::Holds => {
                    tx.execute(
                        "UPDATE community_receipts SET counts = 1 WHERE id = ?1",
                        params![id],
                    )?;
                    // Served from now.
                    new_place(&tx, &r.id)?;
                    if confirm(&tx, community, &r.placement)? {
                        round.confirmed += 1;
                    }
                    Behind::Member
                }
                BasisCheck::Fails(why) => {
                    super::community_budget::remove_record(&tx, &c, &id)?;
                    round.refused += 1;
                    Behind::Refused(why)
                }
                BasisCheck::Unknown { undecided } => Behind::Unknown(undecided),
            };
            found.insert(r.id, behind);
        }
        let over: Vec<String> = tx
            .prepare_cached(
                "UPDATE community_placements SET shown = 0
                 WHERE community = ?1 AND shown = 1 AND published_ms <= ?2
                 RETURNING id, confirmed",
            )?
            .query_map(params![c, now - placement::UNCONFIRMED_FOR_MS], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .filter(|(_, confirmed)| !confirmed)
            .map(|(id, _)| id)
            .collect();
        for id in &over {
            tx.execute("DELETE FROM community_media WHERE record = ?1", params![id])?;
        }
        round.unshown = over.len();
        tx.commit()?;
        drop(conn);
        self.receipts_checked(community, &found, now)?;
        Ok(round)
    }

    /// The placements of `community` this node's owner could sign a
    /// receipt for at `now` (6.1), each with the basis the receipt would
    /// name: dated at most 24 hours back and 10 minutes ahead, their
    /// authority good by this node's records, fewer than two receipts held
    /// for them that count, none held of the owner's, and neither written
    /// nor sponsored by the owner, and their post here: a receipt says
    /// the node held the placement and its post, so none is signed for
    /// one that's deleted, withdrawn or came without it (6.3). None
    /// unless the owner is a recognized member now. That the node has read its peers' lists is the
    /// caller's to check (`authority_lists_read`).
    ///
    /// A receipt the node can't check yet stands in for no witness: anyone
    /// can sign two that never will be checked.
    pub(crate) fn placements_to_witness(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        now: i64,
    ) -> Result<Vec<(ObjectId, IssuerBasis)>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let rows: Vec<(String, String)> = tx
            .prepare_cached(
                "SELECT p.id, r.signed FROM community_placements p
                 JOIN community_records r ON r.id = p.id
                 WHERE p.community = ?1 AND p.confirmed = 0 AND p.author <> ?2
                   AND p.published_ms >= ?3 AND p.published_ms <= ?4
                   AND p.gone_ms IS NULL
                   AND EXISTS (SELECT 1 FROM community_content c WHERE c.record = p.id)
                   AND (SELECT COUNT(*) FROM community_receipts c
                        WHERE c.placement = p.id AND c.counts = 1) < ?5
                   AND NOT EXISTS (SELECT 1 FROM community_receipts c
                                   WHERE c.placement = p.id AND c.witness = ?2)
                 ORDER BY r.seq",
            )?
            .query_map(
                params![
                    community.to_string(),
                    owner.to_string(),
                    now - placement::WITNESS_WITHIN_MS,
                    now + placement::AHEAD_MS,
                    placement::WITNESSES as i64
                ],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?
            .collect::<rusqlite::Result<_>>()?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let Some(basis) = community_vouching::owner_basis(&tx, community, owner, now)? else {
            return Ok(Vec::new());
        };
        let mut due = Vec::new();
        for (id, signed) in rows {
            let id: ObjectId = id.parse()?;
            let Some(p) = PlacementFacts::of(id, &parsed(&signed)?) else {
                continue;
            };
            if p.sponsor() == Some(*owner) || !authority_good(&tx, community, &p, now)? {
                continue;
            }
            due.push((id, basis.clone()));
        }
        Ok(due)
    }

    /// `author`'s placements of `post` in `community` since it was last taken
    /// out there, the newest first. None if the last thing they signed
    /// there took it out, or if they never placed it.
    pub(crate) fn placed_since(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        author: &PublicKey,
    ) -> Result<Option<Vec<ObjectId>>> {
        let Some(last) = self
            .thread_end(community, post, author)?
            .filter(|l| l.kind == placement::ThreadLinkKind::Placement)
        else {
            return Ok(None);
        };
        let placed = self.placements_of(community, post)?;
        let mut run = Vec::new();
        let mut at = Some(last.id);
        while let Some(id) = at {
            if !placed.iter().any(|p| p.id == id) || run.len() >= MAX_CHAIN {
                break;
            }
            run.push(id);
            at = self.placement_after(&id)?;
        }
        Ok(Some(run))
    }

    /// What the owner's placement of `post` in `community` names at `now`
    /// (6.1), or why the node won't sign one, in plain words. A Writer,
    /// Moderator or Founder with standing names why they are one, as a
    /// sponsorship would. Anyone else names a sponsorship of this post
    /// that the node holds, that counts, was signed in the last 14 days
    /// and isn't withdrawn here: of several, the newest that places it
    /// without another word of theirs (`community_asking::goes_sponsored`),
    /// or else the newest. None by somebody they blocked. A post already
    /// placed here isn't placed again while a placement of it is confirmed,
    /// or less than 24 hours old; after that the new one names the last.
    pub(crate) fn check_place(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        post: &ObjectId,
        now: i64,
    ) -> Result<Placing> {
        // Read from the owner's chain in the thread (6.3): a deleted post
        // is never put back; a withdrawn one is, by naming the
        // withdrawal; one that stands isn't placed again while a
        // placement since the last withdrawal is confirmed, or the last
        // is less than 24 hours old.
        let state = self.post_state(community, post, owner)?;
        anyhow::ensure!(
            state != Some(community_threads::PostState::Deleted),
            "you deleted that post there: nothing puts a deleted post back"
        );
        let end = self.thread_end(community, post, owner)?;
        if let Some(last) = &end
            && last.kind == placement::ThreadLinkKind::Placement
        {
            let earlier = self.placements_of(community, post)?;
            let chain_run = self
                .placed_since(community, post, owner)?
                .unwrap_or_default();
            anyhow::ensure!(
                !earlier
                    .iter()
                    .any(|p| p.confirmed && chain_run.contains(&p.id)),
                NotPlaced::new(NotPlacedYet::There, "that post is already placed there")
            );
            anyhow::ensure!(
                now - last.published_ms >= placement::PLACE_AGAIN_AFTER_MS,
                NotPlaced::new(
                    NotPlacedYet::TooSoon,
                    "that post was placed there less than 24 hours ago and isn't confirmed yet: \
                     two members' nodes have to see it first",
                )
            );
        }
        let after = end.map(|l| l.id);
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let me = super::community_writer::owner_standing(&tx, community, owner, now)?;
        if sponsorship::may_sponsor(&me) {
            let writer_basis = community_sponsorship::owner_writer_basis(&tx, community, owner)?
                .ok_or_else(|| {
                    NotPlaced::new(
                        NotPlacedYet::Settling,
                        "the records that make you a Writer there aren't all checked here yet",
                    )
                })?;
            let member_basis = community_vouching::owner_basis(&tx, community, owner, now)?
                .ok_or_else(|| {
                    NotPlaced::new(
                        NotPlacedYet::Settling,
                        "the vouchers that make you a member there aren't all checked on this node \
                         yet",
                    )
                })?;
            tx.commit()?;
            return Ok(Placing {
                authority: Authority::Writer {
                    writer_basis,
                    member_basis,
                },
                after,
            });
        }
        let standing = community_standing::StandingAt::load(&tx, community)?;
        let sponsorships: Vec<(String, String)> = tx
            .prepare(
                "SELECT id, signed FROM community_records
                 WHERE community = ?1 AND kind = 'sponsorship' ORDER BY published_ms DESC, id",
            )?
            .query_map(params![community.to_string()], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut newest = None;
        for (id, signed) in sponsorships {
            let Some(s) = SponsorshipFacts::of(id.parse()?, &parsed(&signed)?) else {
                continue;
            };
            if !s.covers(community, post, owner, now)
                || blocks::blocks_account(&tx, &s.sponsor.to_string())?
                || withdrawn(&tx, community, &s.id, &s.sponsor)?
                || community_sponsorship::check(&tx, community, &s)? != BasisCheck::Holds
            {
                continue;
            }
            // As a witness will read it: the sponsor could still sponsor.
            let sponsor = standing.of(&tx, &s.sponsor, now)?;
            if !sponsorship::may_sponsor(&sponsor) {
                continue;
            }
            if goes_sponsored(&tx, community, post, &s.id, now)? {
                newest = Some(s);
                break;
            }
            newest.get_or_insert(s);
        }
        tx.commit()?;
        if let Some(s) = newest {
            return Ok(Placing {
                authority: Authority::Sponsorship {
                    sponsorship: s.id,
                    sponsor: s.sponsor,
                },
                after,
            });
        }
        anyhow::bail!(NotPlaced::new(
            NotPlacedYet::NeedsSponsor,
            "only a Writer, moderator or founder with standing can start a thread there, and \
             this node holds no sponsorship of that post from the last 14 days"
        ))
    }
}

/// The placement that waits for its receipts alone under `id` in the
/// pending table: `id` itself, or, if `id` is a placement that waits for
/// the one it names in `after`, that one, and so on down, through a
/// withdrawal to the placement it takes out (6.3).
pub(super) fn unproved_under(conn: &Connection, id: &ObjectId) -> Result<Option<ObjectId>> {
    let mut at = *id;
    for _ in 0..MAX_CHAIN {
        let signed: Option<String> = conn
            .prepare_cached("SELECT signed FROM community_pending WHERE id = ?1")?
            .query_row(params![at.to_string()], |r| r.get(0))
            .optional()?;
        let Some(signed) = signed else {
            return Ok(None);
        };
        if unproved(conn, &at.to_string(), &signed)? {
            return Ok(Some(at));
        }
        let Some(after) = community_threads::under(&parsed(&signed)?) else {
            return Ok(None);
        };
        at = after;
    }
    Ok(None)
}

/// Whether a pending row holds a placement that waits only for its
/// receipts: it waits for no record.
pub(super) fn unproved(conn: &Connection, id: &str, signed: &str) -> Result<bool> {
    let waits: bool = conn
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM community_waits WHERE waiting = ?1)")?
        .query_row(params![id], |r| r.get(0))?;
    if waits {
        return Ok(false);
    }
    let obj: SignedObject = serde_json::from_str(signed).context("corrupt pending record")?;
    Ok(matches!(
        obj.stored_payload(),
        Ok(Payload::Community(record)) if record.body.kind() == PLACEMENT
    ))
}

#[cfg(test)]
pub(in crate::db) mod tests {
    use iroh::SecretKey;
    use osp_proto::{
        Attachment, BlobHash, MediaKind, Note,
        community::{CommunityBody, FixtureFounding},
        placement::{Placement, Receipt},
        sponsorship::{Sponsorship, SponsorshipWithdrawal, WriterBasis},
        standing::DAY_MS,
        writer::{ModeratorBasis, WriterAcceptance, WriterRecognition, WriterResignation},
    };
    use tempfile::TempDir;

    use super::*;
    use crate::community::Received;
    use crate::db::community_walk::tests::{T0, key, open, sign_at, subscribed, voucher, walk_all};

    pub(in crate::db) const HOUR: i64 = 60 * 60 * 1000;

    pub(in crate::db) fn at(day: i64) -> i64 {
        T0 + day * DAY_MS
    }

    /// Gardeners: Alice founds it at T0 and is its founder, Bob is a
    /// Writer, and Kim and Jo are founding members with them. Jimmy only
    /// subscribes, and Mallory is nobody there.
    pub(in crate::db) struct World {
        pub(in crate::db) alice: SecretKey,
        pub(in crate::db) bob: SecretKey,
        pub(in crate::db) kim: SecretKey,
        pub(in crate::db) jo: SecretKey,
        pub(in crate::db) jimmy: SecretKey,
        pub(in crate::db) mallory: SecretKey,
        pub(in crate::db) found: SignedObject,
        pub(in crate::db) c: CommunityId,
    }

    pub(in crate::db) fn world() -> World {
        let [alice, bob, kim, jo, jimmy, mallory] = [1, 2, 3, 4, 5, 6].map(key);
        let body = CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: [&alice, &bob, &kim, &jo].map(|k| k.public()).to_vec(),
            rules: String::new(),
            founders: vec![alice.public()],
            writers: vec![bob.public()],
            restricted: Vec::new(),
        });
        let found = sign_at(&alice, None, body, T0);
        let c = CommunityId::of_founding(found.id());
        World {
            alice,
            bob,
            kim,
            jo,
            jimmy,
            mallory,
            found,
            c,
        }
    }

    /// A node that subscribes to Gardeners.
    pub(in crate::db) fn node(w: &World) -> (TempDir, Db) {
        let (dir, db) = open();
        subscribed(&db, &w.found, &w.c);
        (dir, db)
    }

    pub(in crate::db) fn post(by: &SecretKey, text: &str, t: i64) -> SignedObject {
        post_with(by, text, t, Vec::new())
    }

    pub(in crate::db) fn post_with(
        by: &SecretKey,
        text: &str,
        t: i64,
        attachment: Vec<Attachment>,
    ) -> SignedObject {
        SignedObject::sign(
            by,
            &Payload::Note(Note {
                actor: by.public(),
                content: text.into(),
                published: osp_proto::rfc3339_from_ms(t as u64),
                attachment,
                in_reply_to: None,
            }),
        )
        .unwrap()
    }

    fn photo(byte: u8, size: u64) -> Attachment {
        Attachment {
            kind: MediaKind::Image,
            media_type: "image/webp".into(),
            blob: BlobHash::from_bytes([byte; 32]),
            size,
            width: 4,
            height: 3,
            duration_ms: None,
            name: None,
            thumbnail: None,
            profile: "v1".into(),
        }
    }

    /// By the founding record: what Alice and Bob name.
    pub(in crate::db) fn writer() -> Authority {
        Authority::Writer {
            writer_basis: WriterBasis::Founding,
            member_basis: IssuerBasis::Founding,
        }
    }

    pub(in crate::db) fn sponsored(s: &SignedObject) -> Authority {
        Authority::Sponsorship {
            sponsorship: s.id(),
            sponsor: s.signer(),
        }
    }

    pub(in crate::db) fn place(
        by: &SecretKey,
        c: CommunityId,
        post: &SignedObject,
        authority: Authority,
        after: Option<&SignedObject>,
        t: i64,
    ) -> SignedObject {
        let Ok(Payload::Note(note)) = post.stored_payload() else {
            panic!("not a post");
        };
        let body = CommunityBody::Placement(Placement {
            post: post.id(),
            media: placement::media_of(&note),
            authority,
            after: after.map(|a| a.id()),
        });
        sign_at(by, Some(c), body, t)
    }

    /// A receipt by a founding member.
    pub(in crate::db) fn receipt(
        by: &SecretKey,
        c: CommunityId,
        placed: &SignedObject,
        t: i64,
    ) -> SignedObject {
        receipt_on(by, c, placed, IssuerBasis::Founding, t)
    }

    pub(in crate::db) fn receipt_on(
        by: &SecretKey,
        c: CommunityId,
        placed: &SignedObject,
        member_basis: IssuerBasis,
        t: i64,
    ) -> SignedObject {
        let body = CommunityBody::Receipt(Receipt {
            placement: placed.id(),
            member_basis,
        });
        sign_at(by, Some(c), body, t)
    }

    /// A sponsorship of `post` by a founder or a Writer of the founding
    /// record.
    pub(in crate::db) fn sponsor(
        by: &SecretKey,
        c: CommunityId,
        post: &SignedObject,
        t: i64,
    ) -> SignedObject {
        let body = CommunityBody::Sponsorship(Sponsorship {
            post: post.id(),
            author: post.signer(),
            writer_basis: WriterBasis::Founding,
            member_basis: IssuerBasis::Founding,
        });
        sign_at(by, Some(c), body, t)
    }

    pub(in crate::db) fn withdraw(
        by: &SecretKey,
        c: CommunityId,
        s: &SignedObject,
        t: i64,
    ) -> SignedObject {
        let body = CommunityBody::SponsorshipWithdrawal(SponsorshipWithdrawal {
            sponsorship: s.id(),
        });
        sign_at(by, Some(c), body, t)
    }

    pub(in crate::db) fn take(db: &Db, obj: &SignedObject, now: i64) -> Result<Received> {
        db.receive_community(obj, None, now, |o| o.verify())
    }

    pub(in crate::db) fn take_placed(
        db: &Db,
        placed: &SignedObject,
        post: &SignedObject,
        now: i64,
    ) -> Result<Received> {
        db.receive_placement(placed, post, None, now, |o| o.verify())
    }

    pub(in crate::db) fn refused(got: Result<Received>, why: &str) {
        let err = got.unwrap_err();
        assert!(format!("{err:#}").contains(why), "{err:#}");
    }

    pub(in crate::db) fn state(db: &Db, placed: &SignedObject) -> PlacementState {
        db.placement_state(&placed.id()).unwrap().unwrap()
    }

    pub(in crate::db) fn held(db: &Db, obj: &SignedObject) -> bool {
        db.community_stored(&obj.id()).unwrap()
    }

    pub(in crate::db) fn served(db: &Db, c: &CommunityId, obj: &SignedObject) -> bool {
        db.community_servable(c, &obj.id()).unwrap().is_some()
    }

    /// The IDs a peer is given of the community's posts, in order.
    fn listed(db: &Db, c: &CommunityId) -> Vec<ObjectId> {
        db.community_ids(c, Scope::Content, 0, 1000)
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect()
    }

    pub(in crate::db) fn waiting(db: &Db) -> i64 {
        db.conn()
            .query_row("SELECT COUNT(*) FROM community_pending", [], |r| r.get(0))
            .unwrap()
    }

    /// How many files the node wants for the record.
    fn files_wanted(db: &Db, obj: &SignedObject) -> i64 {
        db.conn()
            .query_row(
                "SELECT COUNT(*) FROM community_media WHERE record = ?1",
                params![obj.id().to_string()],
                |r| r.get(0),
            )
            .unwrap()
    }

    pub(in crate::db) fn essential_bytes(db: &Db, c: &CommunityId) -> i64 {
        db.conn()
            .query_row(
                "SELECT essential FROM community_record_totals WHERE community = ?1",
                params![c.to_string()],
                |r| r.get(0),
            )
            .unwrap()
    }

    /// Bob, a Writer, places his post. A node takes the placement only
    /// with that post, and shows and serves both at once. It counts with
    /// Kim's and Jo's receipts: not with Kim's alone, nor with two of
    /// Kim's, nor with Bob's own, nor with Mallory's, who is no member,
    /// nor with one dated outside the day after it.
    #[test]
    fn a_placement_counts_with_two_members_receipts() {
        let w = world();
        let (_dir, db) = node(&w);
        let c = w.c;
        let p = post(&w.bob, "Tomatoes", at(1));
        let placed = place(&w.bob, c, &p, writer(), None, at(1));
        let now = at(1) + 3 * HOUR;

        // Passed by, and not held against whoever sent it: from stage 6.3
        // an honest peer may hold a placement without its post, when its
        // author took it out or deleted it.
        assert_eq!(
            take(&db, &placed, now).unwrap(),
            Received::NotHeld {
                why: community_threads::NO_POST
            }
        );
        assert!(db.placement_state(&placed.id()).unwrap().is_none());
        let beans = post(&w.bob, "Beans", at(1));
        refused(
            take_placed(&db, &placed, &beans, now),
            "isn't the one it names",
        );
        let mut reply = post(&w.bob, "And you?", at(1));
        if let Ok(Payload::Note(mut note)) = reply.stored_payload() {
            note.in_reply_to = Some(p.id());
            reply = SignedObject::sign(&w.bob, &Payload::Note(note)).unwrap();
        }
        let as_thread = place(&w.bob, c, &reply, writer(), None, at(1));
        refused(take_placed(&db, &as_thread, &reply, now), "a reply");
        assert_eq!(waiting(&db), 0);

        assert_eq!(
            take_placed(&db, &placed, &p, now).unwrap(),
            Received::Stored { woke: 0 }
        );
        let s = state(&db, &placed);
        assert!(s.shown && !s.confirmed && s.receipts == 0, "{s:?}");
        assert!(served(&db, &c, &placed));
        assert_eq!(db.community_post_beside(&placed.id()).unwrap(), Some(p));

        for (bad, by) in [
            (receipt(&w.bob, c, &placed, at(1) + HOUR), "its author"),
            (
                receipt(&w.kim, c, &placed, at(1) - HOUR),
                "dated an hour before it",
            ),
        ] {
            let err = take(&db, &bad, now).unwrap_err();
            assert!(
                format!("{err:#}").contains("other than the placement's author"),
                "{by}: {err:#}"
            );
        }
        refused(
            take(&db, &receipt(&w.mallory, c, &placed, at(1) + HOUR), now),
            "doesn't count",
        );
        // Dated 25 hours after it, whenever it comes.
        refused(
            take(
                &db,
                &receipt(&w.kim, c, &placed, at(2) + HOUR),
                at(2) + 2 * HOUR,
            ),
            "24 hours after",
        );

        let first = receipt(&w.kim, c, &placed, at(1) + HOUR);
        assert_eq!(
            take(&db, &first, now).unwrap(),
            Received::Stored { woke: 0 }
        );
        let s = state(&db, &placed);
        assert!(!s.confirmed && s.receipts == 1, "{s:?}");

        // A second of Kim's: one a witness, the lower ID of the two.
        let second = receipt(&w.kim, c, &placed, at(1) + 2 * HOUR);
        let (kept, gone) = match first.id() < second.id() {
            true => (&first, &second),
            false => (&second, &first),
        };
        let got = take(&db, &second, now).unwrap();
        assert_eq!(
            got == Received::Unneeded,
            kept.id() == first.id(),
            "{got:?}"
        );
        assert!(held(&db, kept) && !held(&db, gone));
        let s = state(&db, &placed);
        assert!(!s.confirmed && s.receipts == 1, "{s:?}");

        // Jo's: two members saw it, and it stays.
        take(&db, &receipt(&w.jo, c, &placed, at(1) + 2 * HOUR), now).unwrap();
        let s = state(&db, &placed);
        assert!(s.confirmed && s.receipts == 2, "{s:?}");
        assert!(served(&db, &c, &placed));
    }

    /// Jimmy, who only subscribes, places a post Bob sponsored, and it's
    /// shown at once. Bob's own receipt never counts, though the placement
    /// names him only as its sponsor. A placement that claims Jimmy is a
    /// Writer, or names Alice as the sponsor of Bob's sponsorship, isn't
    /// refused, and isn't taken either: a node that can't find the
    /// authority good goes by the receipts.
    #[test]
    fn a_sponsored_placement_and_its_sponsor_s_receipt() {
        let w = world();
        let (_dir, db) = node(&w);
        let c = w.c;
        let p = post(&w.jimmy, "Jimmy's beans", at(1));
        let s = sponsor(&w.bob, c, &p, at(1));
        let now = at(2) + HOUR;
        take(&db, &s, now).unwrap();

        let claims = place(&w.jimmy, c, &p, writer(), None, at(2));
        let wrong = Authority::Sponsorship {
            sponsorship: s.id(),
            sponsor: w.alice.public(),
        };
        let misnamed = place(&w.jimmy, c, &p, wrong, None, at(2));
        for bad in [&claims, &misnamed] {
            assert_eq!(
                take_placed(&db, bad, &p, now).unwrap(),
                Received::Waiting {
                    missing: Vec::new()
                }
            );
            assert!(!held(&db, bad));
        }

        let placed = place(&w.jimmy, c, &p, sponsored(&s), None, at(2));
        assert_eq!(
            take_placed(&db, &placed, &p, now).unwrap(),
            Received::Stored { woke: 0 }
        );
        assert!(state(&db, &placed).shown);
        refused(
            take(&db, &receipt(&w.bob, c, &placed, at(2) + HOUR), now),
            "author or sponsor",
        );
        for by in [&w.kim, &w.jo] {
            take(&db, &receipt(by, c, &placed, at(2) + HOUR), now).unwrap();
        }
        assert!(state(&db, &placed).confirmed);
        assert_eq!(waiting(&db), 2);

        // Bob withdraws afterwards: this placement stands. The two that
        // waited were dropped after their 20 minutes.
        take(&db, &withdraw(&w.bob, c, &s, at(3)), at(3)).unwrap();
        assert!(state(&db, &placed).confirmed && served(&db, &c, &placed));
        assert_eq!(waiting(&db), 0);
        assert!(!held(&db, &claims) && !held(&db, &misnamed));
    }

    /// Bob sponsors Jimmy's post and withdraws; Jimmy places it. Kim's
    /// and Jo's nodes saw the placement first and signed. A node that saw
    /// the placement first, and one that saw the withdrawal first, reach
    /// the same answer from the same receipts, in whatever order they
    /// come: it stands. With Kim's receipt alone it stands on neither:
    /// the first shows it for 72 hours and then stops.
    #[test]
    fn a_race_with_a_withdrawal_comes_out_the_same_on_every_node() {
        let w = world();
        let c = w.c;
        let p = post(&w.jimmy, "Jimmy's beans", at(1));
        let s = sponsor(&w.bob, c, &p, at(1));
        let placed = place(&w.jimmy, c, &p, sponsored(&s), None, at(2));
        let gone = withdraw(&w.bob, c, &s, at(2) - HOUR);
        let by_kim = receipt(&w.kim, c, &placed, at(2) + HOUR);
        let by_jo = receipt(&w.jo, c, &placed, at(2) + HOUR);
        let now = at(2) + 2 * HOUR;

        // The placement first.
        let (_d1, first) = node(&w);
        take(&first, &s, now).unwrap();
        take_placed(&first, &placed, &p, now).unwrap();
        assert!(state(&first, &placed).shown);
        for r in [&by_kim, &by_jo, &gone] {
            take(&first, r, now).unwrap();
        }

        // The withdrawal first: the placement waits for its receipts.
        let (_d2, second) = node(&w);
        for r in [&s, &gone] {
            take(&second, r, now).unwrap();
        }
        assert_eq!(
            take_placed(&second, &placed, &p, now).unwrap(),
            Received::Waiting {
                missing: Vec::new()
            }
        );
        assert_eq!(
            take(&second, &by_kim, now).unwrap(),
            Received::Waiting {
                missing: vec![placed.id()]
            }
        );
        assert!(!held(&second, &placed));
        assert!(matches!(
            take(&second, &by_jo, now).unwrap(),
            Received::Stored { .. }
        ));

        // The withdrawal and both receipts before the placement.
        let (_d3, third) = node(&w);
        for r in [&s, &gone, &by_jo, &by_kim] {
            take(&third, r, now).unwrap();
        }
        assert_eq!(
            take_placed(&third, &placed, &p, now).unwrap(),
            Received::Stored { woke: 2 }
        );

        for db in [&first, &second, &third] {
            let s = state(db, &placed);
            assert!(s.confirmed && s.receipts == 2, "{s:?}");
            assert!(served(db, &c, &placed));
            assert!(held(db, &by_kim) && held(db, &by_jo));
            assert_eq!(waiting(db), 0);
        }

        // One receipt: it stands nowhere.
        let (_d4, saw) = node(&w);
        take(&saw, &s, now).unwrap();
        take_placed(&saw, &placed, &p, now).unwrap();
        take(&saw, &by_kim, now).unwrap();
        take(&saw, &gone, now).unwrap();
        let (_d5, missed) = node(&w);
        for r in [&s, &gone] {
            take(&missed, r, now).unwrap();
        }
        take_placed(&missed, &placed, &p, now).unwrap();
        take(&missed, &by_kim, now).unwrap();
        assert!(!held(&missed, &placed));
        let s = state(&saw, &placed);
        assert!(s.shown && !s.confirmed, "{s:?}");
        assert_eq!(
            saw.placements_round(&c, at(5)).unwrap(),
            PlacementsRound {
                unshown: 1,
                ..Default::default()
            }
        );
        assert!(!served(&saw, &c, &placed));
        assert!(!listed(&saw, &c).contains(&placed.id()));
    }

    /// Jo was a Writer and resigned. Afterwards she signs a sponsorship
    /// of Jimmy's post dated back to when she was one. Her basis covers
    /// that date, so the sponsorship is kept. No honest witness signs for
    /// the placement: by its own records she can't sponsor now. On a node
    /// that holds no resignation of hers, Kim's would.
    #[test]
    fn a_backdated_sponsorship_gets_no_honest_receipt() {
        let w = world();
        let c = w.c;
        let recognition = sign_at(
            &w.alice,
            Some(c),
            CommunityBody::WriterRecognition(WriterRecognition {
                subject: w.jo.public(),
                moderator_basis: ModeratorBasis::Founding,
                member_basis: IssuerBasis::Founding,
            }),
            at(5),
        );
        let acceptance = sign_at(
            &w.jo,
            Some(c),
            CommunityBody::WriterAcceptance(WriterAcceptance {
                recognition: recognition.id(),
            }),
            at(5),
        );
        let resignation = sign_at(
            &w.jo,
            Some(c),
            CommunityBody::WriterResignation(WriterResignation {
                recognition: recognition.id(),
            }),
            at(10),
        );
        let p = post(&w.jimmy, "Jimmy's beans", at(19));
        let backdated = sign_at(
            &w.jo,
            Some(c),
            CommunityBody::Sponsorship(Sponsorship {
                post: p.id(),
                author: w.jimmy.public(),
                writer_basis: WriterBasis::Recognition {
                    recognition: recognition.id(),
                    acceptance: acceptance.id(),
                },
                member_basis: IssuerBasis::Founding,
            }),
            at(8),
        );
        let placed = place(&w.jimmy, c, &p, sponsored(&backdated), None, at(20));
        let now = at(20) + HOUR;
        let kim = w.kim.public();

        let (_d1, honest) = node(&w);
        for r in [&recognition, &acceptance, &resignation, &backdated] {
            take(&honest, r, now).unwrap();
        }
        assert_eq!(
            take_placed(&honest, &placed, &p, now).unwrap(),
            Received::Waiting {
                missing: Vec::new()
            }
        );
        assert!(
            honest
                .placements_to_witness(&c, &kim, now)
                .unwrap()
                .is_empty()
        );

        let (_d2, unaware) = node(&w);
        for r in [&recognition, &acceptance, &backdated] {
            take(&unaware, r, now).unwrap();
        }
        take_placed(&unaware, &placed, &p, now).unwrap();
        assert_eq!(
            unaware.placements_to_witness(&c, &kim, now).unwrap(),
            vec![(placed.id(), IssuerBasis::Founding)]
        );
    }

    /// Whose receipt a node would sign, and when: a recognized member's,
    /// for a placement of the last 24 hours that fewer than two receipts
    /// are held for, never its author's or its sponsor's, and only one of
    /// theirs. And only on news an hour old at most, in each of the four
    /// scopes authority is read from.
    #[test]
    fn a_witness_signs_only_what_it_could_have_refused() {
        let w = world();
        let (_dir, db) = node(&w);
        let c = w.c;
        let p = post(&w.jimmy, "Jimmy's beans", at(1));
        let s = sponsor(&w.bob, c, &p, at(1));
        let placed = place(&w.jimmy, c, &p, sponsored(&s), None, at(1));
        let now = at(1) + HOUR;
        take(&db, &s, now).unwrap();
        take_placed(&db, &placed, &p, now).unwrap();
        let due = |who: &SecretKey, now: i64| -> Vec<ObjectId> {
            db.placements_to_witness(&c, &who.public(), now)
                .unwrap()
                .into_iter()
                .map(|(id, _)| id)
                .collect()
        };
        for member in [&w.alice, &w.kim, &w.jo] {
            assert_eq!(due(member, now), vec![placed.id()]);
        }
        assert!(due(&w.jimmy, now).is_empty(), "its author");
        assert!(due(&w.bob, now).is_empty(), "its sponsor");
        assert!(due(&w.mallory, now).is_empty(), "no member");
        assert!(due(&w.kim, at(2) + 2 * HOUR).is_empty(), "a day old");

        take(&db, &receipt(&w.kim, c, &placed, now), now).unwrap();
        assert!(due(&w.kim, now).is_empty(), "one of hers is held");
        assert_eq!(due(&w.jo, now), vec![placed.id()]);
        take(&db, &receipt(&w.jo, c, &placed, now), now).unwrap();
        assert!(due(&w.alice, now).is_empty(), "two are held");

        // A withdrawal the node holds: nobody signs for a later placement.
        let again = post(&w.jimmy, "Jimmy's peas", at(1));
        let s2 = sponsor(&w.bob, c, &again, at(1));
        let placed2 = place(&w.jimmy, c, &again, sponsored(&s2), None, at(1));
        take(&db, &s2, now).unwrap();
        take_placed(&db, &placed2, &again, now).unwrap();
        assert_eq!(due(&w.alice, now), vec![placed2.id()]);
        take(&db, &withdraw(&w.bob, c, &s2, now), now).unwrap();
        assert!(due(&w.alice, now).is_empty(), "withdrawn here");

        assert!(!db.authority_lists_read(&c, now).unwrap());
        for scope in &AUTHORITY_SCOPES[..3] {
            db.list_read(&c, *scope, now).unwrap();
        }
        assert!(!db.authority_lists_read(&c, now).unwrap(), "not content");
        db.list_read(&c, Scope::Content, now).unwrap();
        assert!(db.authority_lists_read(&c, now + HOUR - 1).unwrap());
        assert!(!db.authority_lists_read(&c, now + HOUR).unwrap());
    }

    /// Bob's placement of a post with a photo gets Kim's receipt and no
    /// second. After 72 hours the node stops showing and serving it, and
    /// no longer wants its file. Jo's receipt, signed in the first day,
    /// arrives a week late: it counts, the placement is served again, at
    /// a new place in the node's list so a peer that passed it finds it,
    /// and its file is wanted again.
    #[test]
    fn unconfirmed_for_72_hours_it_stops_being_shown_and_a_late_receipt_counts() {
        let w = world();
        let (_dir, db) = node(&w);
        let c = w.c;
        let p = post_with(&w.bob, "Tomatoes", at(1), vec![photo(9, 1000)]);
        let placed = place(&w.bob, c, &p, writer(), None, at(1));
        let now = at(1) + HOUR;
        take_placed(&db, &placed, &p, now).unwrap();
        let by_kim = receipt(&w.kim, c, &placed, now);
        take(&db, &by_kim, now).unwrap();
        assert_eq!(files_wanted(&db, &placed), 1);
        assert_eq!(listed(&db, &c), vec![placed.id(), by_kim.id()]);

        assert_eq!(
            db.placements_round(&c, at(4) - 1).unwrap(),
            PlacementsRound::default()
        );
        assert_eq!(
            db.placements_round(&c, at(4)).unwrap(),
            PlacementsRound {
                unshown: 1,
                ..Default::default()
            }
        );
        let s = state(&db, &placed);
        assert!(!s.shown && !s.confirmed, "{s:?}");
        assert!(!served(&db, &c, &placed) && held(&db, &placed));
        assert_eq!(files_wanted(&db, &placed), 0);
        // Its receipt is still passed on.
        assert_eq!(listed(&db, &c), vec![by_kim.id()]);

        let by_jo = receipt(&w.jo, c, &placed, at(1) + 2 * HOUR);
        assert_eq!(
            take(&db, &by_jo, at(8)).unwrap(),
            Received::Stored { woke: 0 }
        );
        let s = state(&db, &placed);
        assert!(s.confirmed && s.receipts == 2, "{s:?}");
        assert!(served(&db, &c, &placed));
        assert_eq!(files_wanted(&db, &placed), 1);
        assert_eq!(listed(&db, &c), vec![by_kim.id(), by_jo.id(), placed.id()]);
        // And nothing later stops it.
        assert_eq!(
            db.placements_round(&c, at(30)).unwrap(),
            PlacementsRound::default()
        );
        assert!(served(&db, &c, &placed));
    }

    /// Bob's placement gets no receipts. His node won't place the post
    /// again in the first 24 hours, and after that names the first in
    /// `after`. Both are placements of one thread. The second is
    /// confirmed; the first stops being shown at its 72 hours, and is
    /// still served with the second, which is kept with it. Receipts
    /// that then confirm the first change nothing, and a confirmed post
    /// isn't placed again.
    #[test]
    fn a_second_placement_of_the_post_is_the_same_thread() {
        let w = world();
        let (_dir, db) = node(&w);
        let c = w.c;
        let bob = w.bob.public();
        let p = post(&w.bob, "Tomatoes", at(1));
        let first = place(&w.bob, c, &p, writer(), None, at(1));
        take_placed(&db, &first, &p, at(1)).unwrap();

        let err = db.check_place(&c, &bob, &p.id(), at(2) - HOUR).unwrap_err();
        assert!(err.to_string().contains("less than 24 hours ago"), "{err}");
        assert_eq!(
            db.check_place(&c, &bob, &p.id(), at(2)).unwrap(),
            Placing {
                authority: writer(),
                after: Some(first.id()),
            }
        );
        // Kim, a Reader with no sponsorship, can't place hers.
        let hers = post(&w.kim, "Kim's peas", at(1));
        let err = db
            .check_place(&c, &w.kim.public(), &hers.id(), at(2))
            .unwrap_err();
        assert!(err.to_string().contains("only a Writer"), "{err}");

        // `after` names the author's earlier placement of the same post.
        let beans = post(&w.bob, "Beans", at(2));
        let of_another = place(&w.bob, c, &beans, writer(), Some(&first), at(2));
        refused(
            take_placed(&db, &of_another, &beans, at(2)),
            "earlier placement of the same post",
        );

        let second = place(&w.bob, c, &p, writer(), Some(&first), at(2));
        assert_eq!(
            take_placed(&db, &second, &p, at(2)).unwrap(),
            Received::Stored { woke: 0 }
        );
        let both = db.placements_of(&c, &p.id()).unwrap();
        assert_eq!(
            both.iter().map(|s| s.id).collect::<Vec<_>>(),
            vec![first.id(), second.id()]
        );
        let threads: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(DISTINCT thread) FROM community_placements",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(threads, 1);

        for by in [&w.kim, &w.jo] {
            take(&db, &receipt(by, c, &second, at(2) + HOUR), at(2) + HOUR).unwrap();
        }
        assert_eq!(db.placements_round(&c, at(4)).unwrap().unshown, 1);
        let (one, two) = (state(&db, &first), state(&db, &second));
        assert!(!one.shown && !one.confirmed, "{one:?}");
        assert!(two.confirmed, "{two:?}");
        assert!(served(&db, &c, &first), "with the one that names it");
        let err = db.check_place(&c, &bob, &p.id(), at(5)).unwrap_err();
        assert!(err.to_string().contains("already placed"), "{err}");

        // Receipts of the first day, late: the first counts as well.
        for by in [&w.kim, &w.jo] {
            take(&db, &receipt(by, c, &first, at(1) + HOUR), at(6)).unwrap();
        }
        assert!(state(&db, &first).confirmed && state(&db, &second).confirmed);
    }

    /// Jo's node subscribes a week after Bob's post was placed and
    /// confirmed. It can't know what Bob was then from a first day it
    /// never saw, so it goes by the receipts alone: the placement waits
    /// until both have come, in either order, and then it's held,
    /// confirmed and served, with nothing left waiting. So is a second
    /// placement that names a first one nobody confirmed: the first is
    /// taken with it, held and not shown.
    #[test]
    fn a_node_that_meets_a_placement_later_goes_by_the_receipts() {
        let w = world();
        let c = w.c;
        let p = post(&w.bob, "Tomatoes", at(1));
        let first = place(&w.bob, c, &p, writer(), None, at(1));
        let second = place(&w.bob, c, &p, writer(), Some(&first), at(2) + HOUR);
        let by_kim = receipt(&w.kim, c, &second, at(2) + 2 * HOUR);
        let by_jo = receipt(&w.jo, c, &second, at(2) + 2 * HOUR);
        let now = at(9);

        // As a peer lists them: the first, the second, its receipts.
        let (_d1, late) = node(&w);
        for placed in [&first, &second] {
            assert!(matches!(
                take_placed(&late, placed, &p, now).unwrap(),
                Received::Waiting { .. }
            ));
        }
        assert!(matches!(
            take(&late, &by_kim, now).unwrap(),
            Received::Waiting { .. }
        ));
        assert!(!held(&late, &first) && !held(&late, &second));
        assert!(matches!(
            take(&late, &by_jo, now).unwrap(),
            Received::Stored { .. }
        ));

        // The receipts and the second before the first, which is asked
        // for by its ID as what the second waits for.
        let (_d2, other) = node(&w);
        for r in [&by_kim, &by_jo] {
            take(&other, r, now).unwrap();
        }
        assert_eq!(
            take_placed(&other, &second, &p, now).unwrap(),
            Received::Waiting {
                missing: vec![first.id()]
            }
        );
        assert_eq!(
            take_placed(&other, &first, &p, now).unwrap(),
            Received::Stored { woke: 3 }
        );

        for db in [&late, &other] {
            let (one, two) = (state(db, &first), state(db, &second));
            assert!(!one.shown && !one.confirmed, "{one:?}");
            assert!(!two.shown && two.confirmed && two.receipts == 2, "{two:?}");
            assert!(served(db, &c, &first) && served(db, &c, &second));
            assert_eq!(waiting(db), 0);
        }

        // The first alone, a week old: nothing proves it, and it's
        // dropped after its 20 minutes, with nothing stored.
        let (_d3, alone) = node(&w);
        take_placed(&alone, &first, &p, now).unwrap();
        assert!(!held(&alone, &first));
        assert_eq!(
            alone
                .expire_community_pending(now + 20 * 60 * 1000)
                .unwrap(),
            1
        );
        assert!(listed(&alone, &c).is_empty());
    }

    /// A node keeps four receipts for a placement, the lowest IDs,
    /// whatever order they come in.
    #[test]
    fn four_receipts_are_kept_the_lowest_ids() {
        let members: Vec<SecretKey> = (10..17).map(key).collect();
        let alice = key(1);
        let body = CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: std::iter::once(&alice)
                .chain(&members)
                .map(|k| k.public())
                .collect(),
            rules: String::new(),
            founders: vec![alice.public()],
            writers: Vec::new(),
            restricted: Vec::new(),
        });
        let found = sign_at(&alice, None, body, T0);
        let c = CommunityId::of_founding(found.id());
        let p = post(&alice, "Tomatoes", at(1));
        let placed = place(&alice, c, &p, writer(), None, at(1));
        let now = at(1) + HOUR;
        let receipts: Vec<SignedObject> = members
            .iter()
            .map(|m| receipt(m, c, &placed, now))
            .collect();
        let mut lowest: Vec<ObjectId> = receipts.iter().map(|r| r.id()).collect();
        lowest.sort();
        lowest.truncate(placement::MAX_RECEIPTS);

        for reversed in [false, true] {
            let (_dir, db) = open();
            subscribed(&db, &found, &c);
            take_placed(&db, &placed, &p, now).unwrap();
            let mut order: Vec<&SignedObject> = receipts.iter().collect();
            if reversed {
                order.reverse();
            }
            for r in order {
                take(&db, r, now).unwrap();
            }
            let mut kept: Vec<ObjectId> = receipts
                .iter()
                .filter(|r| held(&db, r))
                .map(|r| r.id())
                .collect();
            kept.sort();
            assert_eq!(kept, lowest);
            let s = state(&db, &placed);
            assert!(s.confirmed && s.receipts == 4, "{s:?}");
        }
    }

    /// What a node keeps of its list of posts being read is the
    /// community and a time, written at most every 10 minutes: nothing
    /// of who read it. Nothing for a community it doesn't subscribe to,
    /// and it goes with the subscription, as what the owner asked to be
    /// placed there does.
    #[test]
    fn a_read_of_the_list_of_posts_keeps_a_time_and_nothing_else() {
        let w = world();
        let (_dir, db) = node(&w);
        let c = w.c;
        let kept = |db: &Db| -> Vec<(String, i64)> {
            db.conn()
                .prepare("SELECT * FROM community_list_served")
                .unwrap()
                .query_map([], |r| {
                    assert_eq!(r.as_ref().column_count(), 2);
                    Ok((r.get(0)?, r.get(1)?))
                })
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        let t = at(1);
        assert!(!db.list_served_since(&c, 0).unwrap());
        db.list_served(&c, t).unwrap();
        assert_eq!(kept(&db), vec![(c.to_string(), t)]);
        db.list_served(&c, t + 9 * 60 * 1000).unwrap();
        assert_eq!(kept(&db), vec![(c.to_string(), t)]);
        db.list_served(&c, t + 10 * 60 * 1000).unwrap();
        assert_eq!(kept(&db), vec![(c.to_string(), t + 10 * 60 * 1000)]);
        // Read after a moment, as an author's node asks.
        let read = t + 10 * 60 * 1000;
        assert!(db.list_served_since(&c, read - 1).unwrap());
        assert!(!db.list_served_since(&c, read).unwrap());

        // A community the node doesn't subscribe to.
        let other = CommunityId::of_founding(post(&w.alice, "x", t).id());
        db.list_served(&other, t).unwrap();
        assert_eq!(kept(&db).len(), 1);

        let p = post(&w.bob, "Tomatoes", t);
        db.ask_placing(&c, &p.id(), t).unwrap();
        db.ask_placing(&c, &p.id(), t + HOUR).unwrap();
        // Said again, it's from then: what was known by then counts.
        let asked = db.placing_asked_at(&c, &p.id()).unwrap();
        assert_eq!(asked, Some(t + HOUR));
        assert!(db.end_subscription(&c).unwrap().is_some());
        assert!(kept(&db).is_empty());
        assert_eq!(db.placing_asked(&c).unwrap(), Vec::new());
    }

    /// A receipt a node keeps and can't check, by `by`, who is nobody
    /// in Gardeners: its basis names two vouchers for them by keys of
    /// their own, `friends`, whose own basis names vouchers that never
    /// come. So the walk waits on those for good, and the receipt neither
    /// counts nor is refused. Keys are free, so anyone can make one. With
    /// `below`, its date is moved a millisecond at a time until its ID is
    /// lower than those: a few thousand signatures at most.
    fn unchecked(
        db: &Db,
        w: &World,
        by: &SecretKey,
        friends: [u8; 2],
        placed: &SignedObject,
        below: &[ObjectId],
        t: i64,
    ) -> SignedObject {
        let never = [
            voucher(&key(90), w.c, &key(friends[0]), &[], 2),
            voucher(&key(91), w.c, &key(friends[0]), &[], 2),
        ];
        let named: Vec<&SignedObject> = never.iter().collect();
        let vouchers: Vec<ObjectId> = friends
            .iter()
            .map(|f| {
                let v = voucher(&key(*f), w.c, by, &named, 3);
                take(db, &v, t).unwrap();
                v.id()
            })
            .collect();
        walk_all(db, &w.c);
        let basis = IssuerBasis::Vouchers { vouchers };
        (0..20_000)
            .map(|ms| receipt_on(by, w.c, placed, basis.clone(), t + ms))
            .find(|r| below.iter().all(|b| r.id() < *b))
            .expect("an ID below the others")
    }

    fn counts(db: &Db, r: &SignedObject) -> bool {
        db.conn()
            .query_row(
                "SELECT counts FROM community_receipts WHERE id = ?1",
                params![r.id().to_string()],
                |row| row.get(0),
            )
            .unwrap()
    }

    /// Bob's placement is on Kim's node, an hour old. Mallory, nobody in
    /// Gardeners, sends the node two receipts it can't check. They stand
    /// for nothing: Kim's node still finds the placement one to witness.
    #[test]
    fn receipts_a_node_cant_check_dont_stand_in_for_witnesses() {
        let w = world();
        let (_dir, db) = node(&w);
        let c = w.c;
        let p = post(&w.bob, "Tomatoes", at(5));
        let placed = place(&w.bob, c, &p, writer(), None, at(5));
        let now = at(5) + HOUR;
        take_placed(&db, &placed, &p, now).unwrap();
        let due = |db: &Db| -> Vec<ObjectId> {
            db.placements_to_witness(&c, &w.kim.public(), now)
                .unwrap()
                .into_iter()
                .map(|(id, _)| id)
                .collect()
        };
        assert_eq!(due(&db), vec![placed.id()]);

        for (who, friends) in [(&w.mallory, [30, 31]), (&key(7), [32, 33])] {
            let r = unchecked(&db, &w, who, friends, &placed, &[], now);
            assert_eq!(take(&db, &r, now).unwrap(), Received::Stored { woke: 0 });
            assert!(held(&db, &r) && !counts(&db, &r) && !served(&db, &c, &r));
        }
        let s = state(&db, &placed);
        assert!(!s.confirmed && s.receipts == 2, "{s:?}");
        assert_eq!(due(&db), vec![placed.id()]);

        // Kim's and Jo's: confirmed, and nothing left to witness.
        take(&db, &receipt(&w.kim, c, &placed, now), now).unwrap();
        take(&db, &receipt(&w.jo, c, &placed, now), now).unwrap();
        assert!(state(&db, &placed).confirmed);
        assert!(due(&db).is_empty());
    }

    /// Kim's node holds Bob's placement, confirmed by Kim's and Jo's
    /// receipts. Mallory sends it four receipts it can't check, each with
    /// a lower ID than theirs. Kim's and Jo's stay, and are what the node
    /// passes on: a node that meets the placement two weeks later takes
    /// it from what Kim's node serves. And on a node Mallory's four
    /// reached first, Kim's and Jo's still take their places and
    /// confirm it. Four are kept, one a witness, as before.
    #[test]
    fn receipts_a_node_cant_check_dont_take_a_checked_one_s_place() {
        let w = world();
        let (_dir, db) = node(&w);
        let c = w.c;
        let p = post(&w.bob, "Tomatoes", at(5));
        let placed = place(&w.bob, c, &p, writer(), None, at(5));
        let now = at(5) + HOUR;
        take_placed(&db, &placed, &p, now).unwrap();
        let honest = [
            receipt(&w.kim, c, &placed, now),
            receipt(&w.jo, c, &placed, now),
        ];
        for r in &honest {
            take(&db, r, now).unwrap();
        }
        assert!(state(&db, &placed).confirmed);
        let below: Vec<ObjectId> = honest.iter().map(|r| r.id()).collect();
        let hers: Vec<SignedObject> = [
            (w.mallory.clone(), [30, 31]),
            (key(7), [32, 33]),
            (key(8), [34, 35]),
            (key(9), [36, 37]),
        ]
        .iter()
        .map(|(who, friends)| {
            let r = unchecked(&db, &w, who, *friends, &placed, &below, now);
            take(&db, &r, now).unwrap();
            r
        })
        .collect();

        for r in &honest {
            assert!(held(&db, r) && served(&db, &c, r), "a checked receipt went");
        }
        let s = state(&db, &placed);
        assert!(
            s.confirmed && s.receipts == placement::MAX_RECEIPTS,
            "{s:?}"
        );
        assert_eq!(hers.iter().filter(|r| held(&db, r)).count(), 2);

        // Jo's cousin's node subscribes two weeks later and is sent what
        // Kim's node serves for the placement.
        let (_dir2, late) = node(&w);
        let later = at(19);
        assert!(matches!(
            take_placed(&late, &placed, &p, later).unwrap(),
            Received::Waiting { .. }
        ));
        for r in honest.iter().chain(&hers) {
            if served(&db, &c, r) {
                take(&late, r, later).unwrap();
            }
        }
        late.retry_unproved(&c, later, |o| o.verify()).unwrap();
        assert!(state(&late, &placed).confirmed);

        // Mallory's four first, on another node.
        let (_dir3, other) = node(&w);
        take_placed(&other, &placed, &p, now).unwrap();
        for (who, friends) in [
            (&w.mallory, [30, 31]),
            (&key(7), [32, 33]),
            (&key(8), [34, 35]),
            (&key(9), [36, 37]),
        ] {
            // The same four: the vouchers they name come to this node too.
            unchecked(&other, &w, who, friends, &placed, &below, now);
        }
        for r in &hers {
            assert_eq!(take(&other, r, now).unwrap(), Received::Stored { woke: 0 });
        }
        for r in &honest {
            assert_eq!(take(&other, r, now).unwrap(), Received::Stored { woke: 0 });
        }
        let s = state(&other, &placed);
        assert!(
            s.confirmed && s.receipts == placement::MAX_RECEIPTS,
            "{s:?}"
        );
        assert_eq!(hers.iter().filter(|r| held(&other, r)).count(), 2);

        // One a witness still: a second of Kim's with a lower ID takes
        // her first one's place, and a higher one isn't kept.
        let again = (1..20_000)
            .map(|ms| receipt(&w.kim, c, &placed, now + ms))
            .find(|r| r.id() < honest[0].id())
            .unwrap();
        take(&other, &again, now).unwrap();
        assert!(held(&other, &again) && !held(&other, &honest[0]));
        assert_eq!(take(&other, &honest[0], now).unwrap(), Received::Unneeded);
        assert_eq!(state(&other, &placed).receipts, placement::MAX_RECEIPTS);
    }

    /// Jo isn't a founding member here: Alice and Bob vouched for her.
    /// Her receipt names their vouchers and waits for them. Kept, it
    /// doesn't count until the vouchers are walked, and then the round
    /// confirms the placement. Nothing a placement or a receipt names
    /// is essential, and none of it adds an essential byte (6.0a). The
    /// receipt is kept with its placement and the vouchers it names; the
    /// placement with nothing, so neither its sponsorship nor what that
    /// names is kept for its sake.
    #[test]
    fn a_receipt_counts_once_its_vouchers_are_walked_and_nothing_is_essential() {
        let [alice, bob, kim, jo, jimmy] = [1, 2, 3, 4, 5].map(key);
        let body = CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: [&alice, &bob, &kim].map(|k| k.public()).to_vec(),
            rules: String::new(),
            founders: vec![alice.public()],
            writers: vec![bob.public()],
            restricted: Vec::new(),
        });
        let found = sign_at(&alice, None, body, T0);
        let c = CommunityId::of_founding(found.id());
        let (_dir, db) = open();
        subscribed(&db, &found, &c);
        let now = at(5) + HOUR;
        let (va, vb) = (
            voucher(&alice, c, &jo, &[], 3),
            voucher(&bob, c, &jo, &[], 4),
        );
        let p = post(&jimmy, "Jimmy's beans", at(5));
        let s = sponsor(&bob, c, &p, at(5));
        take(&db, &s, now).unwrap();
        let before = essential_bytes(&db, &c);

        let placed = place(&jimmy, c, &p, sponsored(&s), None, at(5));
        take_placed(&db, &placed, &p, now).unwrap();
        take(&db, &receipt(&kim, c, &placed, now), now).unwrap();
        let basis = IssuerBasis::Vouchers {
            vouchers: vec![va.id(), vb.id()],
        };
        let by_jo = receipt_on(&jo, c, &placed, basis, now);
        assert!(matches!(
            take(&db, &by_jo, now).unwrap(),
            Received::Waiting { .. }
        ));
        take(&db, &va, now).unwrap();
        take(&db, &vb, now).unwrap();
        assert!(held(&db, &by_jo) && !served(&db, &c, &by_jo));
        let state_now = state(&db, &placed);
        assert!(
            !state_now.confirmed && state_now.receipts == 2,
            "{state_now:?}"
        );

        walk_all(&db, &c);
        assert_eq!(
            db.placements_round(&c, now).unwrap(),
            PlacementsRound {
                confirmed: 1,
                ..Default::default()
            }
        );
        assert!(state(&db, &placed).confirmed);
        // Checked, Jo's receipt is passed on, at a new place in the list.
        assert_eq!(listed(&db, &c).last(), Some(&by_jo.id()));

        // The same essential bytes as on a node that holds the
        // sponsorship and the two vouchers, and no placement or receipt.
        let (_dir2, plain) = open();
        subscribed(&plain, &found, &c);
        take(&plain, &s, now).unwrap();
        assert_eq!(essential_bytes(&plain, &c), before);
        take(&plain, &va, now).unwrap();
        take(&plain, &vb, now).unwrap();
        walk_all(&plain, &c);
        assert_eq!(essential_bytes(&db, &c), essential_bytes(&plain, &c));
        let kept_with = |record: &SignedObject| -> Vec<String> {
            let mut needs: Vec<String> = db
                .conn()
                .prepare("SELECT needs FROM community_kept_with WHERE record = ?1")
                .unwrap()
                .query_map(params![record.id().to_string()], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            needs.sort();
            needs
        };
        assert!(kept_with(&placed).is_empty());
        let mut named = vec![
            placed.id().to_string(),
            va.id().to_string(),
            vb.id().to_string(),
        ];
        named.sort();
        assert_eq!(kept_with(&by_jo), named);
    }
}
