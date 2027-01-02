//! One budget (ADR 0047 §4.5): what a community's records take of the
//! community budget, and removing them when it's short.
//!
//! **Essential records** are those others are checked against: the founding
//! record, deletes, the owner's own declarations, and any record a kept
//! record depends on (`community_deps`). The rest are ordinary.
//!
//! **Removing records** (`OrdinaryRecords`, asked by the budget as every
//! part that gives room is: `GivesRoom`): only ordinary ones, and
//! none a kept record depends on; others' before the owner's, which never
//! go for a record of her own (ADR 0047, amended 2026-12-11); deleted
//! records' targets first, as they're never shown anyway, then the oldest.
//! It repeats, so a record that depended on another goes before it. If
//! even the essential records don't fit, the subscription is paused and all
//! the community's records go, the founding record last, and it too if it
//! doesn't fit (`pause_for_room`).
//! Each removal is one transaction, and resets this node's own cursors
//! for the community, so with room again its pulls fetch only what went.
//! It picks no new epoch (ADR 0049, 6.0f): a record's place in this node's
//! list comes from a counter that only goes up, so a removal leaves a gap
//! behind a peer's cursor, and a record taken back gets a later place,
//! ahead of it.
//!
//! **Copies for records** (`release_copies_in`): records come before
//! copies (amended 2026-12-11), so a checked record that fits its
//! community's room, but not the budget, lets the community's copies go:
//! the automatic ones before the files the owner opened, the least lately
//! used first. The owner's own files stay, as ever.
//!
//! **Catching up:** after its records were all removed, or on subscribing
//! again, a community shows and serves nothing but its founding record
//! until, for each scope this node may read, one peer's list has been read
//! to its end (`community_catch_up`). A delete removed with everything else
//! so comes back before what it removed can show again.
//!
//! **Former subscriptions** keep their founding record and the owner's own
//! declaration and withdrawal, within the budget and at most 100 of them,
//! the oldest going first. Removing them is only removing records: whether
//! the node subscribes lives in `community_subscriptions`, which only the
//! owner's subscribe request fills.

use anyhow::Result;
use osp_proto::{
    BlobHash, ObjectId,
    community::{CommunityId, Scope},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::{Db, community_discussion::DISCUSSION, community_holds::NOT_OWN, refresh_class};

/// Most former subscriptions whose remains are kept.
pub(crate) const MAX_FORMER: usize = 100;

/// What one tombstone counts for in the budget: a target's and an author's
/// IDs, and the row around them.
pub(crate) const TOMBSTONE_BYTES: u64 = 192;

/// The room the node gave a record before checking it (ADR 0047 §4.5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Admission {
    /// Bytes of records to remove first, by community, in the record's
    /// own transaction once it has passed every check: discussion is
    /// asked before the ordinary records, which come before it in the
    /// order of room (ADR 0049, 6.0d).
    pub removals: Vec<(CommunityId, u64)>,
    /// Only discussion is asked for `removals`: an ordinary record takes
    /// discussion's room and never another ordinary record's.
    pub only_discussion: bool,
    /// Discussion's half in each community of `removals`, which the
    /// newcomers' sure tenth is reckoned from. One not given counts as
    /// nothing: every newcomer's reply goes before a member's.
    pub halves: Vec<(CommunityId, u64)>,
    /// Former subscriptions whose remains go first, the same way.
    pub former: Vec<CommunityId>,
    /// Bytes of copies to let go, the same way: records come before copies
    /// (ADR 0047, amended 2026-12-11, room in order). Only the record's
    /// own community's: the automatic copies, and the files the owner
    /// opened past their share, go before those within it, the least
    /// lately used first.
    pub copies: Vec<(CommunityId, u64)>,
    /// The record's community's room for media, its share less its
    /// records: the opened files within their share of it go last
    /// (amended 2026-12-12).
    pub media_room: u64,
    /// The owner's identity: her records are the last ordinary records
    /// removed for room.
    pub owner: Option<String>,
    /// The record is the owner's own: her records aren't removed for it.
    pub own: bool,
    /// Bytes of the record the budget didn't have when room was taken for
    /// it, which what's removed for it makes up. The node's count of the
    /// budget left settles by it; the store doesn't read it.
    pub short: u64,
    /// No room at all: check it, store nothing, and say whether it passed.
    pub check_only: bool,
    /// The record is discussion's, and this is its community's room
    /// for it this round: the store makes the room by discussion's own
    /// rules, once the record has passed its checks (ADR 0049, 6.0d).
    pub discussion: Option<super::community_discussion::DiscussionRoom>,
    /// What of discussion's that is here needs the record.
    pub needed: Needed,
    /// Whoever asks has it in hand while what it lacks is fetched: a reply
    /// that could be stored but for that waits only in room nothing uses
    /// (`Received::NoRoomToWait`).
    pub in_hand: bool,
}

/// Whether a reply that is here needs a record of discussion, and how it
/// then takes its room (ADR 0049, 6.0d, amended 2026-12-30).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Needed {
    /// None does: a list offered it, say.
    #[default]
    No,
    /// A reply waits here for it, or for one under it: it was fetched as
    /// that one's context, and is stored by itself. It takes room in its
    /// own part, and no newer reply of its author's is held against it.
    Context,
    /// It's of a line that's stored whole or not at all, and the room for
    /// it was made (`community_line`). `members`: as a member's reply has
    /// it, whoever's this is.
    Line { members: bool },
}

/// A part of a community's records that gives room back when the budget
/// asks (ADR 0049, 6.0d; Doc 43, "The budget asks, each part answers").
///
/// The budget alone decides when room is wanted and how much. It never
/// reaches into a part to pick what goes: it asks, and the part answers by
/// its own rules. There are three questions.
///
/// 1. **How many bytes it holds, and in which part.** The store keeps this
///    for every community as its records change (`community_record_totals`,
///    read by `Db::community_record_bytes`): all its records' bytes, and the
///    essential ones among them. Whatever a part holds is in those two
///    numbers already, so no part is asked again, and no round adds up
///    records to know them.
/// 2. **What it would let go next** (`would_give`).
/// 3. **Let go of this many bytes** (`give`).
///
/// The parts today are the community's ordinary records
/// ([`OrdinaryRecords`]) and standing's expired vouchers
/// (`community_walk::ExpiredVouchers`). Stage 6's discussion is the third.
///
/// What a part does beside removing is its own to say, in `give`. Ordinary
/// records start this node's cursors for the community again, so with room
/// they're fetched back. Vouchers don't: the node keeps only recent
/// membership history from then. Discussion won't either: its horizon
/// moves forward instead (ADR 0049, 6.0c).
pub(crate) trait GivesRoom {
    /// What the part would let go if asked for `need` bytes of
    /// `community`'s now, in bytes, and nothing goes: `need` or more if it
    /// has that much to give, and otherwise all it has. It's never less
    /// than `give` would then free.
    fn would_give(&self, tx: &Transaction, community: &str, need: u64) -> Result<u64>;

    /// Lets go of at least `need` bytes of `community`'s, or of all it has
    /// to give, in the part's own order.
    fn give(&self, tx: &Transaction, community: &str, need: u64) -> Result<Given>;
}

/// What a part gave when the budget asked it for room.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Given {
    /// Bytes of the records it removed.
    pub removed: u64,
    /// Bytes of records still held that it handed over to the records kept
    /// with them: essential before, and ordinary from now (ADR 0049, 6.0a).
    /// Only standing's vouchers are ever handed over.
    pub handed_over: u64,
}

/// A community's ordinary records, as a part the budget asks for room:
/// deleted targets first, then the oldest, others' before the owner's
/// (`owner`), and hers not at all when the room is for a record of her own
/// (`keep_owner`). See `remove_ordinary_in`. Discussion's records aren't
/// among them: it answers for itself (`community_discussion::Discussion`),
/// and is asked first.
pub(crate) struct OrdinaryRecords<'a> {
    pub owner: Option<&'a str>,
    pub keep_owner: bool,
}

impl GivesRoom for OrdinaryRecords<'_> {
    /// All it may give, whatever is asked: its records go whole, and which
    /// go first depends on what names what, so the bytes one request would
    /// free aren't known without making it.
    fn would_give(&self, tx: &Transaction, community: &str, _need: u64) -> Result<u64> {
        let ordinary = format!(
            "SELECT COALESCE(SUM(r.bytes), 0) FROM community_records r
             WHERE r.community = ?1 AND NOT {ESSENTIAL} AND NOT {DISCUSSION}"
        );
        let bytes: i64 = match self.owner.filter(|_| self.keep_owner) {
            Some(owner) => tx.query_row(
                &format!("{ordinary} AND r.actor <> ?2"),
                params![community, owner],
                |r| r.get(0),
            )?,
            None => tx.query_row(&ordinary, params![community], |r| r.get(0))?,
        };
        Ok(bytes.max(0) as u64)
    }

    fn give(&self, tx: &Transaction, community: &str, need: u64) -> Result<Given> {
        let removed = remove_ordinary_in(tx, community, need, self.owner, self.keep_owner)?;
        Ok(Given {
            removed,
            handed_over: 0,
        })
    }
}

/// What became of an admitted record, and the bytes removed for it.
#[derive(Debug)]
pub(crate) struct Admitted {
    pub received: crate::community::Received,
    pub freed: Vec<(CommunityId, u64)>,
    /// Of `freed`, what discussion gave to a record that isn't its own.
    pub talk: Vec<(CommunityId, u64)>,
    /// The copies let go for it.
    pub copies: Vec<LetGo>,
}

/// Copies one community let go for a record (`Admission::copies`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LetGo {
    pub community: CommunityId,
    /// Their bytes, as the budget counts them.
    pub bytes: u64,
    /// How many copies went.
    pub count: u64,
    /// Each copy that went, and when it was last used, or came.
    pub released: Vec<(BlobHash, Option<i64>)>,
    /// Those no hold keeps now: the store lets them go.
    pub files: Vec<BlobHash>,
}

/// What a record's checked admission removed: ordinary records' bytes, by
/// community, and the copies let go.
#[derive(Debug, Default)]
pub(crate) struct Freed {
    pub records: Vec<(CommunityId, u64)>,
    /// Of `records`, what discussion gave to a record that isn't its own.
    pub talk: Vec<(CommunityId, u64)>,
    pub copies: Vec<LetGo>,
}

/// The scopes a community catches up in: those with kinds a node may read
/// from another (ADR 0045 §2.2), membership since vouchers (ADR 0048
/// §5.2). The others are closed until their stages, so no peer would list
/// them, and they aren't waited for.
pub(crate) const CATCH_UP_SCOPES: [Scope; 3] =
    [Scope::Administration, Scope::Membership, Scope::Content];

/// Whether `community_records r` is essential: its community's founding
/// record, a delete, one of the owner's declarations (kinds kept only from
/// the owner), one a kept record depends on, a membership voucher its
/// walk found valid (ADR 0048, "Keeping the chain"), which standing is
/// derived from, or a membership withdrawal or reactivation, without which
/// a leaver would count as a member again (§5.3), or a Writer
/// recognition, acceptance or resignation, which Writer is derived from
/// (§5.4), or a sponsorship withdrawal, without which a withdrawn
/// sponsorship would let placements through again (§5.5; the sponsorship
/// it names is kept with it, as a dependency). Expired vouchers among those go before the community is
/// paused for room (`community_walk::ExpiredVouchers`).
///
/// Two things are never read here (ADR 0049, 6.0a). A link in
/// `community_kept_with` makes nothing essential: those are the links of
/// stage 6's kinds. And a voucher standing has let go, which stays only
/// because a held record is kept with it (`community_walk.handed_over`),
/// isn't essential whatever names it or whatever its walk found.
///
/// Two more aren't essential from stage 6.2 (change 2). A delete in the
/// discussion scope is a delete of a reply: it's held with its record,
/// counted as discussion and let go with it (6.0g). And a participation
/// declaration is essential only when it's the owner's own: another
/// subscriber's is here as the evidence of her replies
/// (`community_records.evidence`) and goes with the last of them.
///
/// And one from stage 6.3: a delete of a placement that was stored with
/// it (`community_records.with_target`) is held with the placement, an
/// ordinary record, and goes with it. One that came before its placement,
/// which only a founder's or a member's can, is essential as any early
/// delete is, and stays so.
///
/// The triggers of `THREADS_STEP` say the same in SQL of their own, as
/// those of `REPLIES_STEP` and `KEPT_WITH_STEP` did before it.
const ESSENTIAL: &str = "(r.id = r.community
    OR r.kind IN ('withdrawal', 'membership_withdrawal', 'membership_reactivation',
                  'writer_recognition', 'writer_acceptance', 'writer_resignation',
                  'sponsorship_withdrawal')
    OR (r.kind = 'delete' AND r.scope IS NOT 'discussion' AND NOT r.with_target)
    OR (r.kind = 'participation' AND NOT r.evidence)
    OR ((EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = r.id)
         OR (r.kind = 'membership_voucher'
             AND EXISTS (SELECT 1 FROM community_walk w
                         WHERE w.id = r.id AND w.verdict = 'valid')))
        AND NOT EXISTS (SELECT 1 FROM community_walk w WHERE w.id = r.id AND w.handed_over)))";

/// Whether a held record is kept with `community_records r`: `r` is named
/// by a link that makes nothing essential and still keeps it here, as a
/// reply keeps its parent and the vouchers it names (ADR 0049, 6.0a and
/// 6.0c). Such a record isn't removed for room while the one that names
/// it stays, so what's kept together goes from its tips.
const KEPT_WITH_ONE: &str = "EXISTS (SELECT 1 FROM community_kept_with k WHERE k.needs = r.id)";

/// The migration that starts keeping each community's record bytes as its
/// records change (ADR 0052): `community_record_bytes` reads one row where
/// it added up every record the community holds, several times a round and
/// once for each record taken in.
///
/// The table holds, for a community, the bytes of its stored records and
/// of the essential ones among them (as `ESSENTIAL` says), the bytes of
/// those waiting for a record they depend on and of the essential ones
/// among those, and its tombstones, counted. Triggers keep it, in the
/// transaction of the change itself, so it is never behind the rows:
///
/// - A record stored or removed adds or takes its bytes, and its bytes as
///   essential if it is essential then. Its removal is reckoned before the
///   row goes, with what depends on it and its walk as they stand, since
///   removing a voucher removes its walk's verdict after it.
/// - What makes a stored record essential can change while it stays: the
///   first record that depends on it arriving, the last one going, and its
///   walk finding it valid or no longer so. Each adds or takes its bytes
///   as essential, unless it is essential anyway.
/// - A stored record's size, kind and community never change, and neither
///   does a dependency or a walk's voucher: a statement that tried would
///   leave the totals wrong, so it is refused.
///
/// A migration's text is fixed: if `ESSENTIAL` ever changes, a new
/// migration makes these triggers again and fills the table again
/// (`KEPT_WITH_STEP` is the first). A test
/// build compares the kept totals with the sums at every read
/// (`community_record_bytes`), and a node does once each time it starts.
pub(super) const RECORD_TOTALS_STEP: &str = "
    CREATE TABLE community_record_totals (
        community         TEXT PRIMARY KEY,
        records           INTEGER NOT NULL DEFAULT 0,
        essential         INTEGER NOT NULL DEFAULT 0,
        pending           INTEGER NOT NULL DEFAULT 0,
        pending_essential INTEGER NOT NULL DEFAULT 0,
        tombstones        INTEGER NOT NULL DEFAULT 0
    ) WITHOUT ROWID;
    INSERT INTO community_record_totals
        (community, records, essential, pending, pending_essential, tombstones)
    SELECT community, SUM(records), SUM(essential), SUM(pending), SUM(pending_essential),
           SUM(tombstones)
    FROM (SELECT r.community AS community, r.bytes AS records,
                 CASE WHEN (r.id = r.community
            OR r.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
            OR EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = r.id)
            OR (r.kind = 'membership_voucher'
                AND EXISTS (SELECT 1 FROM community_walk w
                            WHERE w.id = r.id AND w.verdict = 'valid')))
                      THEN r.bytes ELSE 0 END AS essential,
                 0 AS pending, 0 AS pending_essential, 0 AS tombstones
          FROM community_records r
          UNION ALL
          SELECT community, 0, 0, bytes, CASE WHEN essential THEN bytes ELSE 0 END, 0
          FROM community_pending
          UNION ALL
          SELECT community, 0, 0, 0, 0, 1 FROM community_tombstones)
    GROUP BY community;

    CREATE TRIGGER community_totals_record_in AFTER INSERT ON community_records
    BEGIN
        INSERT OR IGNORE INTO community_record_totals (community) VALUES (NEW.community);
        UPDATE community_record_totals
           SET records = records + NEW.bytes,
               essential = essential + CASE WHEN (NEW.id = NEW.community
            OR NEW.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
            OR EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = NEW.id)
            OR (NEW.kind = 'membership_voucher'
                AND EXISTS (SELECT 1 FROM community_walk w
                            WHERE w.id = NEW.id AND w.verdict = 'valid')))
                   THEN NEW.bytes ELSE 0 END
         WHERE community = NEW.community;
    END;
    CREATE TRIGGER community_totals_record_out BEFORE DELETE ON community_records
    BEGIN
        UPDATE community_record_totals
           SET records = records - OLD.bytes,
               essential = essential - CASE WHEN (OLD.id = OLD.community
            OR OLD.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
            OR EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = OLD.id)
            OR (OLD.kind = 'membership_voucher'
                AND EXISTS (SELECT 1 FROM community_walk w
                            WHERE w.id = OLD.id AND w.verdict = 'valid')))
                   THEN OLD.bytes ELSE 0 END
         WHERE community = OLD.community;
    END;
    CREATE TRIGGER community_totals_record_fixed
        BEFORE UPDATE OF id, community, kind, bytes ON community_records
    BEGIN
        SELECT RAISE(ABORT, 'a stored community record keeps its size, kind and community');
    END;

    CREATE TRIGGER community_totals_dep_in AFTER INSERT ON community_deps
    BEGIN
        UPDATE community_record_totals
           SET essential = essential +
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.needs)
         WHERE community = (SELECT x.community FROM community_records x WHERE x.id = NEW.needs)
           AND NOT EXISTS (SELECT 1 FROM community_deps d
                           WHERE d.needs = NEW.needs AND d.record <> NEW.record)
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = NEW.needs AND (x.id = x.community
                 OR x.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
                 OR (x.kind = 'membership_voucher'
                     AND EXISTS (SELECT 1 FROM community_walk w
                                 WHERE w.id = x.id AND w.verdict = 'valid'))));
    END;
    CREATE TRIGGER community_totals_dep_out AFTER DELETE ON community_deps
    BEGIN
        UPDATE community_record_totals
           SET essential = essential -
               (SELECT x.bytes FROM community_records x WHERE x.id = OLD.needs)
         WHERE community = (SELECT x.community FROM community_records x WHERE x.id = OLD.needs)
           AND NOT EXISTS (SELECT 1 FROM community_deps d
                           WHERE d.needs = OLD.needs)
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = OLD.needs AND (x.id = x.community
                 OR x.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
                 OR (x.kind = 'membership_voucher'
                     AND EXISTS (SELECT 1 FROM community_walk w
                                 WHERE w.id = x.id AND w.verdict = 'valid'))));
    END;
    CREATE TRIGGER community_totals_dep_fixed BEFORE UPDATE ON community_deps
    BEGIN
        SELECT RAISE(ABORT, 'a community record dependency is added or removed, never changed');
    END;

    CREATE TRIGGER community_totals_walk_in AFTER INSERT ON community_walk WHEN NEW.verdict = 'valid'
    BEGIN
        UPDATE community_record_totals
           SET essential = essential +
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.id)
         WHERE community = (SELECT x.community FROM community_records x
                            WHERE x.id = NEW.id AND x.kind = 'membership_voucher')
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = NEW.id AND (x.id = x.community
                 OR x.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
                 OR EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)));
    END;
    CREATE TRIGGER community_totals_walk_valid AFTER UPDATE OF verdict ON community_walk\n        WHEN NEW.verdict = 'valid' AND OLD.verdict <> 'valid'
    BEGIN
        UPDATE community_record_totals
           SET essential = essential +
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.id)
         WHERE community = (SELECT x.community FROM community_records x
                            WHERE x.id = NEW.id AND x.kind = 'membership_voucher')
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = NEW.id AND (x.id = x.community
                 OR x.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
                 OR EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)));
    END;
    CREATE TRIGGER community_totals_walk_not_valid AFTER UPDATE OF verdict ON community_walk\n        WHEN OLD.verdict = 'valid' AND NEW.verdict <> 'valid'
    BEGIN
        UPDATE community_record_totals
           SET essential = essential -
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.id)
         WHERE community = (SELECT x.community FROM community_records x
                            WHERE x.id = NEW.id AND x.kind = 'membership_voucher')
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = NEW.id AND (x.id = x.community
                 OR x.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
                 OR EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)));
    END;
    CREATE TRIGGER community_totals_walk_out AFTER DELETE ON community_walk WHEN OLD.verdict = 'valid'
    BEGIN
        UPDATE community_record_totals
           SET essential = essential -
               (SELECT x.bytes FROM community_records x WHERE x.id = OLD.id)
         WHERE community = (SELECT x.community FROM community_records x
                            WHERE x.id = OLD.id AND x.kind = 'membership_voucher')
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = OLD.id AND (x.id = x.community
                 OR x.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
                 OR EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)));
    END;
    CREATE TRIGGER community_totals_walk_fixed BEFORE UPDATE OF id ON community_walk
    BEGIN
        SELECT RAISE(ABORT, 'a walk keeps its voucher');
    END;

    CREATE TRIGGER community_totals_pending_in AFTER INSERT ON community_pending
    BEGIN
        INSERT OR IGNORE INTO community_record_totals (community) VALUES (NEW.community);
        UPDATE community_record_totals
           SET pending = pending + NEW.bytes,
               pending_essential = pending_essential
                   + CASE WHEN NEW.essential THEN NEW.bytes ELSE 0 END
         WHERE community = NEW.community;
    END;
    CREATE TRIGGER community_totals_pending_out AFTER DELETE ON community_pending
    BEGIN
        UPDATE community_record_totals
           SET pending = pending - OLD.bytes,
               pending_essential = pending_essential
                   - CASE WHEN OLD.essential THEN OLD.bytes ELSE 0 END
         WHERE community = OLD.community;
    END;
    CREATE TRIGGER community_totals_pending_changed
        AFTER UPDATE OF community, bytes, essential ON community_pending
    BEGIN
        UPDATE community_record_totals
           SET pending = pending - OLD.bytes,
               pending_essential = pending_essential
                   - CASE WHEN OLD.essential THEN OLD.bytes ELSE 0 END
         WHERE community = OLD.community;
        INSERT OR IGNORE INTO community_record_totals (community) VALUES (NEW.community);
        UPDATE community_record_totals
           SET pending = pending + NEW.bytes,
               pending_essential = pending_essential
                   + CASE WHEN NEW.essential THEN NEW.bytes ELSE 0 END
         WHERE community = NEW.community;
    END;

    CREATE TRIGGER community_totals_tombstone_in AFTER INSERT ON community_tombstones
    BEGIN
        INSERT OR IGNORE INTO community_record_totals (community) VALUES (NEW.community);
        UPDATE community_record_totals SET tombstones = tombstones + 1
         WHERE community = NEW.community;
    END;
    CREATE TRIGGER community_totals_tombstone_out AFTER DELETE ON community_tombstones
    BEGIN
        UPDATE community_record_totals SET tombstones = tombstones - 1
         WHERE community = OLD.community;
    END;
    CREATE TRIGGER community_totals_tombstone_fixed
        BEFORE UPDATE OF community ON community_tombstones
    BEGIN
        SELECT RAISE(ABORT, 'a tombstone keeps its community');
    END;";

/// The migration for links that make nothing essential (ADR 0049, 6.0a,
/// change 1), which stage 6's kinds are built on.
///
/// - `community_kept_with` has, for a record, what's kept with it: what it
///   names that must be here while it is, as `community_deps` has, but
///   `ESSENTIAL` never reads it. No kind writes a row before stage 6.1.
/// - `community_walk.handed_over` marks a voucher that standing let go,
///   at its 60 days or for room, while a held record was kept with it. It
///   stays for that record, not essential, and goes when nothing is kept
///   with it any more. Its verdict stays: a record signed while it was
///   valid is still checked by it.
/// - A voucher whose last such record goes is looked at by the next sweep
///   (`community_sweep_again`), as one whose last dependent went is.
/// - The triggers that keep `community_record_totals` read `ESSENTIAL`,
///   which now reads `handed_over`, so those that read a walk are made
///   again, and four are new: the mark set, the mark cleared, a row
///   added with it and a row removed with it. A statement that changes a
///   row's verdict and its mark together is counted as the mark changing
///   first: the mark's triggers read the verdict as it was, the verdict's
///   the mark as it is. No row is marked when this runs, so the totals
///   stand as they are.
pub(super) const KEPT_WITH_STEP: &str = "
    CREATE TABLE community_kept_with (
        record TEXT NOT NULL,
        needs  TEXT NOT NULL,
        PRIMARY KEY (needs, record)
    ) WITHOUT ROWID;
    CREATE INDEX community_kept_with_by_record ON community_kept_with(record);
    CREATE TRIGGER community_kept_with_fixed BEFORE UPDATE ON community_kept_with
    BEGIN
        SELECT RAISE(ABORT, 'what a community record is kept with is added or removed, never changed');
    END;
    ALTER TABLE community_walk ADD COLUMN handed_over INTEGER NOT NULL DEFAULT 0;
    CREATE TRIGGER community_sweep_kept_out AFTER DELETE ON community_kept_with
    WHEN NOT EXISTS (SELECT 1 FROM community_kept_with k WHERE k.needs = OLD.needs)
    BEGIN
        INSERT OR IGNORE INTO community_sweep_again (id)
        SELECT OLD.needs WHERE EXISTS (SELECT 1 FROM community_walk w
                                       WHERE w.id = OLD.needs AND w.handed_over);
    END;

    DROP TRIGGER community_totals_record_in;
    DROP TRIGGER community_totals_record_out;
    DROP TRIGGER community_totals_dep_in;
    DROP TRIGGER community_totals_dep_out;
    DROP TRIGGER community_totals_walk_in;
    DROP TRIGGER community_totals_walk_valid;
    DROP TRIGGER community_totals_walk_not_valid;
    DROP TRIGGER community_totals_walk_out;

    CREATE TRIGGER community_totals_record_in AFTER INSERT ON community_records
    BEGIN
        INSERT OR IGNORE INTO community_record_totals (community) VALUES (NEW.community);
        UPDATE community_record_totals
           SET records = records + NEW.bytes,
               essential = essential + CASE WHEN (NEW.id = NEW.community
            OR NEW.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
            OR ((EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = NEW.id)
                 OR (NEW.kind = 'membership_voucher'
                     AND EXISTS (SELECT 1 FROM community_walk w
                                 WHERE w.id = NEW.id AND w.verdict = 'valid')))
                AND NOT EXISTS (SELECT 1 FROM community_walk w
                                WHERE w.id = NEW.id AND w.handed_over)))
                   THEN NEW.bytes ELSE 0 END
         WHERE community = NEW.community;
    END;
    CREATE TRIGGER community_totals_record_out BEFORE DELETE ON community_records
    BEGIN
        UPDATE community_record_totals
           SET records = records - OLD.bytes,
               essential = essential - CASE WHEN (OLD.id = OLD.community
            OR OLD.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
            OR ((EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = OLD.id)
                 OR (OLD.kind = 'membership_voucher'
                     AND EXISTS (SELECT 1 FROM community_walk w
                                 WHERE w.id = OLD.id AND w.verdict = 'valid')))
                AND NOT EXISTS (SELECT 1 FROM community_walk w
                                WHERE w.id = OLD.id AND w.handed_over)))
                   THEN OLD.bytes ELSE 0 END
         WHERE community = OLD.community;
    END;

    CREATE TRIGGER community_totals_dep_in AFTER INSERT ON community_deps
    BEGIN
        UPDATE community_record_totals
           SET essential = essential +
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.needs)
         WHERE community = (SELECT x.community FROM community_records x WHERE x.id = NEW.needs)
           AND NOT EXISTS (SELECT 1 FROM community_deps d
                           WHERE d.needs = NEW.needs AND d.record <> NEW.record)
           AND NOT EXISTS (SELECT 1 FROM community_walk w
                           WHERE w.id = NEW.needs AND w.handed_over)
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = NEW.needs AND (x.id = x.community
                 OR x.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
                 OR (x.kind = 'membership_voucher'
                     AND EXISTS (SELECT 1 FROM community_walk w
                                 WHERE w.id = x.id AND w.verdict = 'valid'))));
    END;
    CREATE TRIGGER community_totals_dep_out AFTER DELETE ON community_deps
    BEGIN
        UPDATE community_record_totals
           SET essential = essential -
               (SELECT x.bytes FROM community_records x WHERE x.id = OLD.needs)
         WHERE community = (SELECT x.community FROM community_records x WHERE x.id = OLD.needs)
           AND NOT EXISTS (SELECT 1 FROM community_deps d
                           WHERE d.needs = OLD.needs)
           AND NOT EXISTS (SELECT 1 FROM community_walk w
                           WHERE w.id = OLD.needs AND w.handed_over)
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = OLD.needs AND (x.id = x.community
                 OR x.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
                 OR (x.kind = 'membership_voucher'
                     AND EXISTS (SELECT 1 FROM community_walk w
                                 WHERE w.id = x.id AND w.verdict = 'valid'))));
    END;

    CREATE TRIGGER community_totals_walk_in AFTER INSERT ON community_walk
        WHEN NEW.verdict = 'valid' AND NOT NEW.handed_over
    BEGIN
        UPDATE community_record_totals
           SET essential = essential +
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.id)
         WHERE community = (SELECT x.community FROM community_records x
                            WHERE x.id = NEW.id AND x.kind = 'membership_voucher')
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = NEW.id AND (x.id = x.community
                 OR x.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
                 OR EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)));
    END;
    CREATE TRIGGER community_totals_walk_valid AFTER UPDATE OF verdict ON community_walk
        WHEN NEW.verdict = 'valid' AND OLD.verdict <> 'valid' AND NOT NEW.handed_over
    BEGIN
        UPDATE community_record_totals
           SET essential = essential +
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.id)
         WHERE community = (SELECT x.community FROM community_records x
                            WHERE x.id = NEW.id AND x.kind = 'membership_voucher')
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = NEW.id AND (x.id = x.community
                 OR x.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
                 OR EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)));
    END;
    CREATE TRIGGER community_totals_walk_not_valid AFTER UPDATE OF verdict ON community_walk
        WHEN OLD.verdict = 'valid' AND NEW.verdict <> 'valid' AND NOT NEW.handed_over
    BEGIN
        UPDATE community_record_totals
           SET essential = essential -
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.id)
         WHERE community = (SELECT x.community FROM community_records x
                            WHERE x.id = NEW.id AND x.kind = 'membership_voucher')
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = NEW.id AND (x.id = x.community
                 OR x.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
                 OR EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)));
    END;
    CREATE TRIGGER community_totals_walk_out AFTER DELETE ON community_walk
        WHEN OLD.verdict = 'valid' AND NOT OLD.handed_over
    BEGIN
        UPDATE community_record_totals
           SET essential = essential -
               (SELECT x.bytes FROM community_records x WHERE x.id = OLD.id)
         WHERE community = (SELECT x.community FROM community_records x
                            WHERE x.id = OLD.id AND x.kind = 'membership_voucher')
           AND NOT EXISTS (SELECT 1 FROM community_records x
                           WHERE x.id = OLD.id AND (x.id = x.community
                 OR x.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal')
                 OR EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)));
    END;

    CREATE TRIGGER community_totals_walk_handed AFTER UPDATE OF handed_over ON community_walk
        WHEN NEW.handed_over AND NOT OLD.handed_over
    BEGIN
        UPDATE community_record_totals
           SET essential = essential -
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.id)
         WHERE community = (SELECT x.community FROM community_records x WHERE x.id = NEW.id)
           AND EXISTS (SELECT 1 FROM community_records x
                       WHERE x.id = NEW.id AND NOT (x.id = x.community
                 OR x.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal'))
                         AND (EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)
                              OR (x.kind = 'membership_voucher' AND OLD.verdict = 'valid')));
    END;
    CREATE TRIGGER community_totals_walk_not_handed AFTER UPDATE OF handed_over ON community_walk
        WHEN OLD.handed_over AND NOT NEW.handed_over
    BEGIN
        UPDATE community_record_totals
           SET essential = essential +
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.id)
         WHERE community = (SELECT x.community FROM community_records x WHERE x.id = NEW.id)
           AND EXISTS (SELECT 1 FROM community_records x
                       WHERE x.id = NEW.id AND NOT (x.id = x.community
                 OR x.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal'))
                         AND (EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)
                              OR (x.kind = 'membership_voucher' AND OLD.verdict = 'valid')));
    END;
    CREATE TRIGGER community_totals_walk_in_handed AFTER INSERT ON community_walk
        WHEN NEW.handed_over
    BEGIN
        UPDATE community_record_totals
           SET essential = essential -
               (SELECT x.bytes FROM community_records x WHERE x.id = NEW.id)
         WHERE community = (SELECT x.community FROM community_records x WHERE x.id = NEW.id)
           AND EXISTS (SELECT 1 FROM community_records x
                       WHERE x.id = NEW.id AND NOT (x.id = x.community
                 OR x.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal'))
                         AND (EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)
                              OR (x.kind = 'membership_voucher' AND 0)));
    END;
    CREATE TRIGGER community_totals_walk_out_handed AFTER DELETE ON community_walk
        WHEN OLD.handed_over
    BEGIN
        UPDATE community_record_totals
           SET essential = essential +
               (SELECT x.bytes FROM community_records x WHERE x.id = OLD.id)
         WHERE community = (SELECT x.community FROM community_records x WHERE x.id = OLD.id)
           AND EXISTS (SELECT 1 FROM community_records x
                       WHERE x.id = OLD.id AND NOT (x.id = x.community
                 OR x.kind IN ('delete', 'participation', 'withdrawal', 'membership_withdrawal',
                'membership_reactivation', 'writer_recognition', 'writer_acceptance',
                'writer_resignation', 'sponsorship_withdrawal'))
                         AND (EXISTS (SELECT 1 FROM community_deps d WHERE d.needs = x.id)
                              OR (x.kind = 'membership_voucher' AND 0)));
    END;";

/// What a former subscription may keep at most: its founding record, the
/// owner's own declarations and, from 5.3c, the owner's own membership
/// withdrawals and reactivations (ADR 0047 §4.5 item 6).
const REMAINS: &str = "(r.id = r.community
    OR (r.kind IN ('participation', 'withdrawal') AND NOT r.evidence)
    OR r.id IN (SELECT id FROM membership_own))";

/// Bytes of a community's records.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RecordBytes {
    pub all: u64,
    pub essential: u64,
}

/// `community`'s record bytes as the database keeps them.
fn kept_record_bytes(conn: &Connection, community: &CommunityId) -> Result<RecordBytes> {
    let kept: Option<(i64, i64)> = conn
        .prepare_cached(
            "SELECT records + pending + tombstones * ?2,
                    essential + pending_essential + tombstones * ?2
             FROM community_record_totals WHERE community = ?1",
        )?
        .query_row(
            params![community.to_string(), TOMBSTONE_BYTES as i64],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (all, essential) = kept.unwrap_or((0, 0));
    // With what discussion holds beside its records: replies' texts and
    // its tombstones (ADR 0049, 6.0d). None of it is essential.
    let beside = super::community_discussion::held(conn, &community.to_string())?.beside_records();
    Ok(RecordBytes {
        all: all.max(0) as u64 + beside,
        essential: essential.max(0) as u64,
    })
}

/// `community`'s record bytes added up from its rows: what the kept totals
/// must equal. It visits every record the community holds, so nothing a
/// round or a request runs may call it.
#[cfg(any(test, debug_assertions))]
fn summed_record_bytes(conn: &Connection, community: &CommunityId) -> Result<RecordBytes> {
    let (all, essential): (i64, i64) = conn.query_row(
        &format!(
            "/* check */ SELECT
               (SELECT COALESCE(SUM(r.bytes), 0) FROM community_records r
                WHERE r.community = ?1)
               + (SELECT COALESCE(SUM(bytes), 0) FROM community_pending
                  WHERE community = ?1)
               + (SELECT COUNT(*) * ?2 FROM community_tombstones WHERE community = ?1),
               (SELECT COALESCE(SUM(r.bytes), 0) FROM community_records r
                WHERE r.community = ?1 AND {ESSENTIAL})
               + (SELECT COALESCE(SUM(bytes), 0) FROM community_pending
                  WHERE community = ?1 AND essential)
               + (SELECT COUNT(*) * ?2 FROM community_tombstones WHERE community = ?1)"
        ),
        params![community.to_string(), TOMBSTONE_BYTES as i64],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let beside =
        super::community_discussion::summed(conn, &community.to_string())?.beside_records();
    Ok(RecordBytes {
        all: all.max(0) as u64 + beside,
        essential: essential.max(0) as u64,
    })
}

/// Every community's totals as its rows add up to, in the columns of
/// `community_record_totals`, by `ESSENTIAL` as the code has it.
fn summed_totals_sql() -> String {
    format!(
        "SELECT community, SUM(records), SUM(essential), SUM(pending),
                SUM(pending_essential), SUM(tombstones)
         FROM (SELECT r.community AS community, r.bytes AS records,
                      CASE WHEN {ESSENTIAL} THEN r.bytes ELSE 0 END AS essential,
                      0 AS pending, 0 AS pending_essential, 0 AS tombstones
               FROM community_records r
               UNION ALL
               SELECT community, 0, 0, bytes, CASE WHEN essential THEN bytes ELSE 0 END, 0
               FROM community_pending
               UNION ALL
               SELECT community, 0, 0, 0, 0, 1 FROM community_tombstones)
         GROUP BY community"
    )
}

/// How many communities' kept totals differ from the sums of their rows.
/// A community with no row left may keep totals of nothing. It reads
/// every record, so nothing a round or a request runs may call it.
pub(super) fn record_totals_differing(conn: &Connection) -> Result<usize> {
    type Totals = std::collections::BTreeMap<String, [i64; 5]>;
    let read = |sql: &str| -> Result<Totals> {
        Ok(conn
            .prepare(sql)?
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    [r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?],
                ))
            })?
            .collect::<rusqlite::Result<_>>()?)
    };
    let mut summed = read(&summed_totals_sql())?;
    // Rows that add up to nothing and no totals kept are the same.
    summed.retain(|_, totals| *totals != [0; 5]);
    let mut kept = read(
        "SELECT community, records, essential, pending, pending_essential, tombstones
         FROM community_record_totals",
    )?;
    kept.retain(|_, totals| *totals != [0; 5]);
    Ok(summed
        .keys()
        .chain(kept.keys())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .filter(|c| summed.get(*c) != kept.get(*c))
        .count())
}

/// Checks every community's kept totals against the sums of its rows, and
/// sets them all from the rows if any differs. Returns how many differed.
///
/// Once as a node starts: a pass over every record, which a round never
/// makes (ADR 0052, rule 5). Nothing is known to make the two differ. If
/// something ever did, the owner's budget would be reckoned wrongly from
/// then on, so a start puts it right and says so, and a test build stops.
pub(super) fn audit_record_totals(conn: &Connection) -> Result<usize> {
    let tx = conn.unchecked_transaction()?;
    let differing = record_totals_differing(&tx)?;
    if differing > 0 {
        tracing::warn!(
            communities = differing,
            "the totals kept for community records differed from their rows: set from the rows"
        );
        tx.execute("DELETE FROM community_record_totals", [])?;
        tx.execute(
            &format!(
                "INSERT INTO community_record_totals
                     (community, records, essential, pending, pending_essential, tombstones)
                 {}",
                summed_totals_sql()
            ),
            [],
        )?;
    }
    tx.commit()?;
    Ok(differing)
}

impl Db {
    /// Bytes of the records this node keeps for `community`, and of the
    /// essential ones among them: those stored, those waiting for one they
    /// depend on, and its tombstones, which are essential.
    ///
    /// Read from the totals the database keeps as the rows change
    /// (`RECORD_TOTALS_STEP`, ADR 0052): one row by its key, however many
    /// records the community holds. A test build also adds the rows up, as
    /// every build did before, and stops at any difference.
    pub(crate) fn community_record_bytes(&self, community: &CommunityId) -> Result<RecordBytes> {
        let conn = self.conn();
        let kept = kept_record_bytes(&conn, community)?;
        #[cfg(debug_assertions)]
        {
            let summed = summed_record_bytes(&conn, community)?;
            assert_eq!(
                kept, summed,
                "the totals kept for {community}'s records differ from their sum"
            );
        }
        Ok(kept)
    }

    /// What `community` would keep if paused for room with its founding
    /// record: that record, and a tombstone for each of its deletes. None
    /// if the founding record isn't here.
    pub(crate) fn paused_remains_bytes(&self, community: &CommunityId) -> Result<Option<u64>> {
        let Some(founding) = self.founding_bytes(community)? else {
            return Ok(None);
        };
        let tombstones: i64 = self.conn().query_row(
            "SELECT (SELECT COUNT(*) FROM community_records
                     WHERE community = ?1 AND kind = 'delete')
                  + (SELECT COUNT(*) FROM community_tombstones WHERE community = ?1)",
            params![community.to_string()],
            |r| r.get(0),
        )?;
        Ok(Some(founding + tombstones.max(0) as u64 * TOMBSTONE_BYTES))
    }

    /// The size of `community`'s founding record, if it's here.
    pub(crate) fn founding_bytes(&self, community: &CommunityId) -> Result<Option<u64>> {
        let bytes: Option<i64> = self
            .conn()
            .query_row(
                "SELECT bytes FROM community_records WHERE id = ?1 AND community = ?1",
                params![community.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(bytes.map(|b| b.max(0) as u64))
    }

    /// The budget asks `part` for `need` bytes of `community`'s room
    /// (`GivesRoom`), in one transaction. First what the part would give:
    /// if that's nothing, or it's short of `need` and only the `whole` of
    /// it helps, nothing goes and the answer is None. Otherwise the part
    /// lets go, and says what it gave.
    pub(crate) fn ask_for_room(
        &self,
        part: &dyn GivesRoom,
        community: &CommunityId,
        need: u64,
        whole: bool,
    ) -> Result<Option<Given>> {
        if need == 0 {
            return Ok(None);
        }
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let would = part.would_give(&tx, &c, need)?;
        if would == 0 || (whole && would < need) {
            return Ok(None);
        }
        let given = part.give(&tx, &c, need)?;
        tx.commit()?;
        Ok(Some(given))
    }

    /// Removes `community`'s ordinary records, others' before the owner's
    /// (`owner`), deleted targets first, then the oldest, never one a kept
    /// record depends on or is kept with, until at least `need` bytes are
    /// freed or none is left. One transaction. Returns the bytes freed.
    /// What the budget does by `ask_for_room`, for the tests.
    #[cfg(test)]
    pub(crate) fn remove_ordinary_records(
        &self,
        community: &CommunityId,
        need: u64,
        owner: Option<&str>,
    ) -> Result<u64> {
        let ordinary = OrdinaryRecords {
            owner,
            keep_owner: false,
        };
        let given = self.ask_for_room(&ordinary, community, need, false)?;
        Ok(given.map_or(0, |g| g.removed))
    }

    /// Pauses the subscription to `community` because its essential records
    /// don't fit its share, and removes all its records, all but the
    /// founding record if `keep_founding`. It shows nothing once resumed
    /// until it has caught up, and takes in its whole voucher chain again
    /// if there's room. Returns the bytes freed.
    ///
    /// `needed` is what its essential records take, in bytes. It's kept
    /// for a subscription that was active, which the node resumes once the
    /// room has returned (`room_returned`). One paused already keeps what
    /// it had: the owner's own pause stays hers to end, and a second pass
    /// over a paused one, with only its founding record left, doesn't
    /// lower what it needs. An active one is paused from `now`
    /// (`back_from_pause`); one paused already keeps its time.
    pub(crate) fn pause_for_room(
        &self,
        community: &CommunityId,
        keep_founding: bool,
        needed: u64,
        now: i64,
    ) -> Result<u64> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        tx.execute(
            "UPDATE community_subscriptions
             SET room_needed = CASE WHEN state = 'active' THEN ?2 ELSE room_needed END,
                 paused_ms = CASE WHEN state = 'active' THEN ?3 ELSE paused_ms END,
                 news_from_ms = COALESCE(paused_ms, ?3),
                 state = 'paused', room_paused = 1, behind = 0, history_from_ms = NULL
             WHERE community = ?1 AND state != 'checking'",
            params![c, needed.clamp(1, i64::MAX as u64) as i64, now],
        )?;
        let keep = if keep_founding {
            "r.id = r.community"
        } else {
            "0"
        };
        let freed = remove_all_but(&tx, &c, keep, keep_founding)?;
        begin_catch_up(&tx, &c)?;
        tx.commit()?;
        Ok(freed.unwrap_or(0))
    }

    /// Takes the room pause off `community`'s subscription, if it had one.
    /// What it needed stays until it has caught up (`settle_room_needs`),
    /// so the budget reckons with it while its records come back.
    pub(crate) fn clear_room_pause(&self, community: &CommunityId) -> Result<()> {
        self.conn().execute(
            "UPDATE community_subscriptions SET room_paused = 0 WHERE community = ?1",
            params![community.to_string()],
        )?;
        Ok(())
    }

    /// The owner paused `community` herself: the node doesn't resume it,
    /// whether or not it had paused it for room. If it had, her resume
    /// still finds it paused for room, and has it catch up.
    pub(crate) fn keep_room_pause(&self, community: &CommunityId) -> Result<()> {
        self.conn().execute(
            "UPDATE community_subscriptions SET room_needed = NULL WHERE community = ?1",
            params![community.to_string()],
        )?;
        Ok(())
    }

    /// Notes that the node resumed `community` by itself at `now`.
    pub(crate) fn note_room_resumed(&self, community: &CommunityId, now: i64) -> Result<()> {
        self.conn().execute(
            "UPDATE community_subscriptions SET room_resumed_ms = ?2 WHERE community = ?1",
            params![community.to_string(), now],
        )?;
        Ok(())
    }

    /// Forgets what the subscriptions resumed after a room pause needed,
    /// once each is active and has caught up: its records are back, and
    /// say what it needs.
    pub(crate) fn settle_room_needs(&self) -> Result<()> {
        self.conn().execute(
            "UPDATE community_subscriptions SET room_needed = NULL
             WHERE state = 'active' AND room_needed IS NOT NULL
               AND community NOT IN (SELECT community FROM community_catch_up)",
            [],
        )?;
        Ok(())
    }

    /// After unsubscribing: `community`'s records go but for its founding
    /// record, the owner's `declaration` and its withdrawal, and it's a
    /// former subscription from `now`. Earlier declarations go, so
    /// subscribing again and again leaves nothing that builds up. Past 100
    /// former subscriptions, the oldest one's remains go too, in the same
    /// transaction.
    pub(crate) fn leave_remains(
        &self,
        community: &CommunityId,
        declaration: Option<&ObjectId>,
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        // An ID is hex, so it's safe in the condition.
        let keep = match declaration {
            Some(d) => format!(
                "r.id = r.community OR r.id = '{d}'
                 OR r.id IN (SELECT record FROM community_deps WHERE needs = '{d}')
                 OR r.id IN (SELECT id FROM membership_own)"
            ),
            None => "r.id = r.community OR r.id IN (SELECT id FROM membership_own)".to_string(),
        };
        remove_all_but(&tx, &c, &keep, true)?;
        tx.execute(
            "INSERT INTO community_former (community, ended_ms) VALUES (?1, ?2)
             ON CONFLICT (community) DO UPDATE SET ended_ms = excluded.ended_ms",
            params![c, now],
        )?;
        let over: Vec<String> = tx
            .prepare(
                "SELECT community FROM community_former
                 ORDER BY ended_ms DESC, community DESC LIMIT -1 OFFSET ?1",
            )?
            .query_map(params![MAX_FORMER as i64], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for o in over {
            tx.execute(
                "DELETE FROM community_former WHERE community = ?1",
                params![o],
            )?;
            remove_all_but(&tx, &o, "0", false)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Former subscriptions, the oldest first, with the bytes their remains
    /// take. Any keeping more than remains, as from before 4.5, is trimmed
    /// to them first, in one transaction.
    pub(crate) fn former_subscriptions(&self) -> Result<Vec<(CommunityId, u64)>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let untrimmed: Vec<String> = tx
            // `CROSS JOIN` holds SQLite to this order: each former
            // subscription, then its own records by their community. Left
            // to choose, it read every record the node holds to find that
            // none belonged to a former subscription, in every round (ADR
            // 0052).
            .prepare_cached(&format!(
                "SELECT DISTINCT f.community FROM community_former f
                 CROSS JOIN community_records r ON r.community = f.community
                 WHERE NOT {REMAINS}"
            ))?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for c in untrimmed {
            remove_all_but(&tx, &c, REMAINS, true)?;
        }
        let rows: Vec<(String, i64)> = tx
            .prepare(
                "SELECT f.community,
                        (SELECT COALESCE(SUM(bytes), 0) FROM community_records r
                         WHERE r.community = f.community)
                        + (SELECT COUNT(*) * ?1 FROM community_tombstones t
                           WHERE t.community = f.community)
                 FROM community_former f ORDER BY f.ended_ms, f.community",
            )?
            .query_map(params![TOMBSTONE_BYTES as i64], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        tx.commit()?;
        rows.into_iter()
            .map(|(c, bytes)| Ok((c.parse()?, bytes.max(0) as u64)))
            .collect()
    }

    /// Removes a former subscription's remains. It changes nothing about
    /// whether the node subscribes, or any role.
    pub(crate) fn remove_former(&self, community: &CommunityId) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        remove_former_in(&tx, &community.to_string())?;
        tx.commit()?;
        Ok(())
    }

    /// The owner subscribes to `community` again: it's no longer a former
    /// subscription. True if it was one, with remains here, so it catches
    /// up before it shows anything.
    pub(crate) fn subscribe_again(&self, community: &CommunityId) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let was = tx.execute(
            "DELETE FROM community_former WHERE community = ?1",
            params![c],
        )? > 0;
        let has_records = tx
            .query_row(
                "SELECT 1 FROM community_records WHERE community = ?1",
                params![c],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if was && has_records {
            begin_catch_up(&tx, &c)?;
        }
        tx.commit()?;
        Ok(was && has_records)
    }

    /// Whether `community` shows nothing until it has caught up.
    pub(crate) fn catching_up(&self, community: &CommunityId) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT 1 FROM community_catch_up WHERE community = ?1",
                params![community.to_string()],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// A peer's list of `community` in `scope` was read to its end. True if
    /// that caught the community up.
    pub(crate) fn scope_read(&self, community: &CommunityId, scope: Scope) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let taken = tx
            .prepare_cached("DELETE FROM community_catch_up WHERE community = ?1 AND scope = ?2")?
            .execute(params![c, scope.as_str()])?;
        let left: i64 = tx
            .prepare_cached("SELECT COUNT(*) FROM community_catch_up WHERE community = ?1")?
            .query_row(params![c], |r| r.get(0))?;
        let caught_up = taken > 0 && left == 0;
        if caught_up {
            tx.execute(
                "UPDATE community_subscriptions SET out_of_date = 0 WHERE community = ?1",
                params![c],
            )?;
        }
        tx.commit()?;
        Ok(caught_up)
    }

    /// An essential record of an active subscription to `community`,
    /// checked, found no room: it's out of date, and shows and serves nothing but its founding record until
    /// it has room and has caught up again.
    pub(crate) fn mark_out_of_date(&self, community: &CommunityId) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        let marked = tx.execute(
            "UPDATE community_subscriptions SET out_of_date = 1
             WHERE community = ?1 AND state = 'active'",
            params![c],
        )?;
        if marked > 0 {
            begin_catch_up(&tx, &c)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Sets the owner's cap on `community`, in megabytes, or takes it away.
    /// False if it isn't subscribed to.
    pub(crate) fn set_community_limit(
        &self,
        community: &CommunityId,
        mb: Option<u64>,
    ) -> Result<bool> {
        Ok(self.conn().execute(
            "UPDATE community_subscriptions SET limit_mb = ?2 WHERE community = ?1",
            params![
                community.to_string(),
                mb.map(|mb| i64::try_from(mb).unwrap_or(i64::MAX))
            ],
        )? > 0)
    }

    /// Notes whether `community`'s ordinary records were passed over for
    /// room, so its cursors start again once room comes.
    pub(crate) fn set_behind(&self, community: &CommunityId, behind: bool) -> Result<()> {
        self.conn().execute(
            "UPDATE community_subscriptions SET behind = ?2 WHERE community = ?1",
            params![community.to_string(), behind],
        )?;
        Ok(())
    }

    /// Whether `community`'s ordinary records were passed over for room.
    pub(crate) fn behind(&self, community: &CommunityId) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT behind FROM community_subscriptions WHERE community = ?1",
                params![community.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false))
    }

    /// Room came back for `community`: its cursors start again, so its
    /// pulls fetch, by the have/want comparison, what was passed over.
    pub(crate) fn catch_up_passed_over(&self, community: &CommunityId) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let c = community.to_string();
        tx.execute(
            "UPDATE community_subscriptions SET behind = 0 WHERE community = ?1",
            params![c],
        )?;
        // Not discussion's lists: none of its records makes a community
        // behind, and it lists again by its own rule, once the room that
        // was short is free (`Db::discussion_room_given`). Started over
        // here, every reply refused for room was fetched again from every
        // peer.
        tx.execute(
            "DELETE FROM community_cursors WHERE community = ?1 AND scope <> 'discussion'",
            params![c],
        )?;
        tx.commit()?;
        Ok(())
    }
}

/// Marks `community` to catch up in every scope it may read.
fn begin_catch_up(tx: &Transaction, community: &str) -> Result<()> {
    for scope in CATCH_UP_SCOPES {
        tx.execute(
            "INSERT OR IGNORE INTO community_catch_up (community, scope) VALUES (?1, ?2)",
            params![community, scope.as_str()],
        )?;
    }
    Ok(())
}

/// Removes every record of `community` but those `keep` (a condition on
/// `r`) holds for, and those waiting for anything, the founding record
/// last, and resets this node's cursors for it. With `tombstones`, each
/// delete removed leaves its target's and author's IDs, so what it deleted
/// never shows again; without, the community's tombstones go too. The
/// bytes freed, if anything went.
fn remove_all_but(
    tx: &Transaction,
    community: &str,
    keep: &str,
    tombstones: bool,
) -> Result<Option<u64>> {
    if tombstones {
        tx.execute(
            &format!(
                "INSERT OR IGNORE INTO community_tombstones (community, target, actor)
                 SELECT r.community, r.target, r.actor FROM community_records r
                 WHERE r.community = ?1 AND r.kind = 'delete' AND r.target IS NOT NULL
                   AND r.scope IS NOT 'discussion' AND NOT r.with_target AND NOT ({keep})"
            ),
            params![community],
        )?;
    } else {
        tx.execute(
            "DELETE FROM community_tombstones WHERE community = ?1",
            params![community],
        )?;
    }
    let rows: Vec<(String, i64)> = tx
        .prepare(&format!(
            "SELECT r.id, r.bytes FROM community_records r
             WHERE r.community = ?1 AND NOT ({keep})
             ORDER BY r.id = r.community, r.published_ms DESC, r.seq DESC"
        ))?
        .query_map(params![community], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut freed = 0u64;
    for (id, bytes) in &rows {
        remove_record(tx, community, id)?;
        freed += (*bytes).max(0) as u64;
    }
    // Discussion's tombstones go with it: they're its own, bounded by its
    // room, and a community with no records has none (ADR 0049, 6.0a:
    // stage 6 adds nothing that outlasts a pause). After the records: a
    // deleted post's placement leaves its tombstone as it goes (6.3).
    tx.execute(
        "DELETE FROM community_reply_tombstones WHERE community = ?1",
        params![community],
    )?;
    // And what was kept about reading its threads (6.4): the entries for
    // replies let go, the marks, and the peers remembered.
    super::community_reading::forget(tx, community)?;
    // Whose talk went for room, and wouldn't come in another's place.
    super::community_horizon::forget(tx, community)?;
    let waiting: Vec<String> = tx
        .prepare("DELETE FROM community_pending WHERE community = ?1 RETURNING id")?
        .query_map(params![community], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in waiting {
        tx.execute(
            "DELETE FROM community_waits WHERE waiting = ?1",
            params![id],
        )?;
    }
    if rows.is_empty() {
        return Ok(None);
    }
    reset_cursors(tx, community)?;
    Ok(Some(freed))
}

/// Removes a former subscription's remains, and the bytes they freed, if
/// any went; only a former one, never a community subscribed to
/// meanwhile.
pub(super) fn remove_former_in(tx: &Transaction, community: &str) -> Result<Option<u64>> {
    let former = tx.execute(
        "DELETE FROM community_former WHERE community = ?1
           AND community NOT IN (SELECT community FROM community_subscriptions)",
        params![community],
    )?;
    if former == 0 {
        return Ok(None);
    }
    let tombstones: i64 = tx.query_row(
        "SELECT COUNT(*) FROM community_tombstones WHERE community = ?1",
        params![community],
        |r| r.get(0),
    )?;
    let freed = remove_all_but(tx, community, "0", false)?.unwrap_or(0);
    Ok(Some(freed + tombstones.max(0) as u64 * TOMBSTONE_BYTES))
}

/// Removes `community`'s ordinary records, deleted targets first, then the
/// oldest, never one a kept record depends on, until at least `need` bytes
/// are freed or none is left, and resets this node's cursors for it if any
/// went. Returns the bytes freed.
///
/// A record that a held one is kept with isn't essential, and doesn't go
/// before the one that names it (ADR 0049, 6.0a): of records kept
/// together, the one nothing names goes first, and then what it named
/// can. So a chain of them goes from its tip, whatever their dates.
fn remove_ordinary_in(
    tx: &Transaction,
    community: &str,
    need: u64,
    owner: Option<&str>,
    keep_owner: bool,
) -> Result<u64> {
    if need == 0 {
        return Ok(0);
    }
    let keep = if keep_owner && owner.is_some() {
        "AND r.actor <> ?2"
    } else {
        ""
    };
    let sql = format!(
        "SELECT r.id, r.bytes FROM community_records r
         WHERE r.community = ?1 AND NOT {ESSENTIAL} AND NOT {KEPT_WITH_ONE}
           AND NOT {DISCUSSION} {keep}
         ORDER BY r.actor = ?2,
                  EXISTS (SELECT 1 FROM community_records d
                          WHERE d.kind = 'delete' AND d.target = r.id
                            AND d.actor = r.actor AND d.community = r.community) DESC,
                  r.published_ms, r.seq
         LIMIT 256"
    );
    let owner = owner.unwrap_or_default();
    let mut freed = 0u64;
    'removing: loop {
        let batch: Vec<(String, i64)> = tx
            .prepare(&sql)?
            .query_map(params![community, owner], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        if batch.is_empty() {
            break;
        }
        for (id, bytes) in batch {
            if freed >= need {
                break 'removing;
            }
            remove_record(tx, community, &id)?;
            freed += bytes.max(0) as u64;
        }
    }
    if freed > 0 {
        reset_cursors(tx, community)?;
    }
    Ok(freed)
}

/// Lets go of `community`'s copies, the least lately used first, until at
/// least `need` bytes went or none is left (ADR 0047, amended 2026-12-11:
/// records come before copies). The files the owner opened within their
/// share of `media_room`, the community's room less its records, go last;
/// those past it go with the automatic copies (amended 2026-12-12). The
/// owner's own files stay, as ever. With `spare_opened`, those opened
/// files within their share stay too: discussion never takes their place
/// (ADR 0049, 6.0d). Returns what went.
pub(super) fn release_copies_in(
    tx: &Transaction,
    community: &CommunityId,
    need: u64,
    media_room: u64,
    spare_opened: bool,
) -> Result<LetGo> {
    let mut gone = LetGo {
        community: *community,
        bytes: 0,
        count: 0,
        released: Vec::new(),
        files: Vec::new(),
    };
    if need == 0 {
        return Ok(gone);
    }
    let c = community.to_string();
    let in_place = super::community_distribution::opened_in_place(tx, &c, media_room)?;
    let mut rows: Vec<(String, i64, Option<i64>)> = tx
        .prepare(&format!(
            "SELECT h.hash, b.size, u.used_ms FROM holds h JOIN blobs b ON b.hash = h.hash
             LEFT JOIN community_use u ON u.community = h.post AND u.blob = h.hash
             WHERE h.kind = 'community' AND h.post = ?1 AND {NOT_OWN}
             ORDER BY COALESCE(u.used_ms, 0), COALESCE(u.fetched_ms, 0), h.hash"
        ))?
        .query_map(params![c], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    // Stable: each group keeps the least lately used first.
    rows.sort_by_key(|(hash, _, _)| in_place.contains(hash));
    if spare_opened {
        rows.retain(|(hash, _, _)| !in_place.contains(hash));
    }
    for (hash, size, used_ms) in rows {
        if gone.bytes >= need {
            break;
        }
        tx.execute(
            "DELETE FROM holds WHERE kind = 'community' AND post = ?1 AND hash = ?2",
            params![c, hash],
        )?;
        gone.bytes += size.max(0) as u64;
        gone.count += 1;
        let blob: BlobHash = hash.parse()?;
        gone.released.push((blob, used_ms));
        if !refresh_class(tx, &hash)? {
            gone.files.push(blob);
        }
    }
    Ok(gone)
}

/// Removes one record and what the views derived from it.
pub(super) fn remove_record(tx: &Transaction, community: &str, id: &str) -> Result<()> {
    #[cfg(feature = "sim")]
    super::discussion_gone::receipt(tx, community, id)?;
    tx.execute("DELETE FROM community_records WHERE id = ?1", params![id])?;
    tx.execute("DELETE FROM community_live WHERE id = ?1", params![id])?;
    tx.execute("DELETE FROM community_media WHERE record = ?1", params![id])?;
    tx.execute("DELETE FROM community_deps WHERE record = ?1", params![id])?;
    tx.execute(
        "DELETE FROM community_kept_with WHERE record = ?1",
        params![id],
    )?;
    tx.execute("DELETE FROM community_places WHERE id = ?1", params![id])?;
    if id == community {
        tx.execute(
            "DELETE FROM community_founding WHERE community = ?1",
            params![community],
        )?;
        tx.execute(
            "DELETE FROM community_members WHERE community = ?1",
            params![community],
        )?;
    }
    Ok(())
}

/// This node's own cursors for `community` start again, so with room it
/// fetches back what it removed.
pub(super) fn reset_cursors(tx: &Transaction, community: &str) -> Result<()> {
    tx.execute(
        "DELETE FROM community_cursors WHERE community = ?1",
        params![community],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use rusqlite::params;

    use super::*;
    use crate::db::community::Draw;

    /// The kept totals are the sums of the rows after every change, over
    /// 4,000 changes made at random to each of 5 databases: records of
    /// every kind stored and removed in three communities, records named
    /// as needed before and after they come and no longer needed,
    /// vouchers walked to every verdict and back, handed over by standing
    /// and taken back, alone and in one statement with a verdict, records
    /// kept with others, records waiting, and tombstones. A total that
    /// follows one order of changes and not another shows here.
    #[test]
    fn the_kept_totals_are_the_sums_after_any_changes_in_any_order() {
        const KINDS: [&str; 8] = [
            "fixture_note",
            "membership_voucher",
            "membership_voucher",
            "delete",
            "participation",
            "membership_withdrawal",
            "writer_recognition",
            "nomination",
        ];
        const VERDICTS: [&str; 5] = ["todo", "waiting", "valid", "refused", "displaced"];
        for seed in 1..=5 {
            let dir = tempfile::tempdir().unwrap();
            let db = Db::open(&dir.path().join("t.db")).unwrap();
            let conn = db.conn();
            let mut draw = Draw(seed);
            let communities = ["c0", "c1", "c2"];
            // 40 record IDs, the first three the communities' founding
            // records: each is stored, removed and stored again in turn.
            let id = |n: u64| {
                if n < 3 {
                    communities[n as usize].to_string()
                } else {
                    format!("r{n}")
                }
            };
            let (mut seq, mut mixed, mut handed) = (0, false, false);
            for step in 0..4000 {
                let n = draw.below(40);
                let done = match draw.below(14) {
                    0..=2 => {
                        seq += 1;
                        let community = if n < 3 {
                            communities[n as usize]
                        } else {
                            communities[draw.below(3) as usize]
                        };
                        let kind = if n < 3 {
                            "fixture_founding"
                        } else {
                            KINDS[draw.below(8) as usize]
                        };
                        conn.execute(
                            "INSERT OR IGNORE INTO community_records
                                 (id, seq, community, kind, scope, actor, published_ms,
                                  received_ms, signed, bytes)
                             VALUES (?1, ?2, ?3, ?4, 'content', 'a', 0, 0, '', ?5)",
                            params![id(n), seq, community, kind, 1 + draw.below(900) as i64],
                        )
                    }
                    3 => conn.execute("DELETE FROM community_records WHERE id = ?1", [id(n)]),
                    4 | 5 => conn.execute(
                        "INSERT OR IGNORE INTO community_deps (record, needs) VALUES (?1, ?2)",
                        params![id(draw.below(40)), id(n)],
                    ),
                    6 if draw.one_in(2) => conn.execute(
                        "DELETE FROM community_deps WHERE needs = ?1 AND record = ?2",
                        params![id(n), id(draw.below(40))],
                    ),
                    // Every record that needs it at once: one pair at a
                    // time, few records are ever left with none again.
                    6 => conn.execute("DELETE FROM community_deps WHERE needs = ?1", [id(n)]),
                    7 => conn.execute(
                        "INSERT OR IGNORE INTO community_walk
                             (id, community, issuer, subject, period, published_ms, basis, verdict,
                              handed_over)
                         VALUES (?1, 'c0', 'i', 's', 0, 0, '', ?2, ?3)",
                        params![id(n), VERDICTS[draw.below(5) as usize], draw.one_in(4)],
                    ),
                    8 if draw.one_in(3) => {
                        conn.execute("DELETE FROM community_walk WHERE id = ?1", [id(n)])
                    }
                    8 => conn.execute(
                        "UPDATE community_walk SET verdict = ?2 WHERE id = ?1",
                        params![id(n), VERDICTS[draw.below(5) as usize]],
                    ),
                    9 => match draw.below(3) {
                        0 => conn.execute(
                            "INSERT OR IGNORE INTO community_pending
                                 (id, community, arrived_ms, signed, bytes, essential)
                             VALUES (?1, ?2, 0, '', ?3, ?4)",
                            params![
                                format!("p{n}"),
                                communities[draw.below(3) as usize],
                                draw.below(500) as i64,
                                draw.one_in(2)
                            ],
                        ),
                        1 => conn.execute(
                            "DELETE FROM community_pending WHERE id = ?1",
                            [format!("p{n}")],
                        ),
                        _ => conn.execute(
                            "UPDATE community_pending SET bytes = ?2, essential = ?3
                             WHERE id = ?1",
                            params![format!("p{n}"), draw.below(500) as i64, draw.one_in(2)],
                        ),
                    },
                    10 if draw.one_in(2) => conn.execute(
                        "INSERT OR IGNORE INTO community_tombstones (community, target, actor)
                         VALUES (?1, ?2, 'a')",
                        params![communities[draw.below(3) as usize], id(n)],
                    ),
                    10 => conn.execute(
                        "DELETE FROM community_tombstones WHERE target = ?1",
                        [id(n)],
                    ),
                    11 if draw.one_in(2) => conn.execute(
                        "UPDATE community_walk SET handed_over = ?2 WHERE id = ?1",
                        params![id(n), draw.one_in(2)],
                    ),
                    11 => conn.execute(
                        "UPDATE community_walk SET handed_over = ?2, verdict = ?3 WHERE id = ?1",
                        params![id(n), draw.one_in(2), VERDICTS[draw.below(5) as usize]],
                    ),
                    12 => conn.execute(
                        "INSERT OR IGNORE INTO community_kept_with (record, needs)
                         VALUES (?1, ?2)",
                        params![id(draw.below(40)), id(n)],
                    ),
                    _ => conn.execute(
                        "DELETE FROM community_kept_with WHERE needs = ?1 AND record = ?2",
                        params![id(n), id(draw.below(40))],
                    ),
                };
                done.unwrap_or_else(|e| panic!("seed {seed}, step {step}: {e}"));
                assert_eq!(
                    record_totals_differing(&conn).unwrap(),
                    0,
                    "seed {seed}, after step {step}"
                );
                mixed |= conn
                    .query_row(
                        "SELECT COUNT(*) FROM community_record_totals
                         WHERE essential > 0 AND essential < records AND pending > 0
                           AND tombstones > 0",
                        [],
                        |r| r.get::<_, i64>(0),
                    )
                    .unwrap()
                    > 0;
                // A voucher that would be essential but for standing having
                // let it go: what the mark changes.
                handed |= conn
                    .query_row(
                        "SELECT COUNT(*) FROM community_walk w
                         JOIN community_records r ON r.id = w.id
                         WHERE w.handed_over AND w.verdict = 'valid'
                           AND r.kind = 'membership_voucher'",
                        [],
                        |r| r.get::<_, i64>(0),
                    )
                    .unwrap()
                    > 0;
            }
            // Not a comparison of nothing with nothing.
            assert!(
                mixed,
                "seed {seed}: no community had every kind of row at once"
            );
            assert!(handed, "seed {seed}: no valid voucher was ever handed over");
        }
    }

    /// Totals that have come apart from their rows, as a fault or a hand
    /// on the database could leave them, are found when the database is
    /// opened and written again from the rows.
    #[test]
    fn totals_that_differ_from_their_rows_are_put_right() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let conn = db.conn();
        conn.execute(
            "INSERT INTO community_records
                 (id, seq, community, kind, scope, actor, published_ms, received_ms, signed,
                  bytes)
             VALUES ('r1', 1, 'c0', 'fixture_note', 'content', 'a', 0, 0, '', 700),
                    ('r2', 2, 'c0', 'participation', 'content', 'a', 0, 0, '', 50)",
            [],
        )
        .unwrap();
        assert_eq!(record_totals_differing(&conn).unwrap(), 0);
        conn.execute(
            "UPDATE community_record_totals SET records = 1, essential = 999",
            [],
        )
        .unwrap();
        assert_eq!(record_totals_differing(&conn).unwrap(), 1);
        assert_eq!(audit_record_totals(&conn).unwrap(), 1);
        assert_eq!(record_totals_differing(&conn).unwrap(), 0);
        let (records, essential): (i64, i64) = conn
            .query_row(
                "SELECT records, essential FROM community_record_totals WHERE community = 'c0'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((records, essential), (750, 50));
        // And nothing to put right the second time.
        assert_eq!(audit_record_totals(&conn).unwrap(), 0);
    }
}
