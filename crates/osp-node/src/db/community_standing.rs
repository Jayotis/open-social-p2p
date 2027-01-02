//! Derived standing (ADR 0048 §5.3, part 5.3b): each identity's standing in
//! each community this node subscribes to, from the records and the walk's
//! verdicts alone, kept up to date a few identities at a time.
//!
//! Triggers note in `community_standing_dirty` every identity a change
//! names: a voucher for it taken in, walked, displaced or gone; a
//! withdrawal or reactivation of its own stored or gone; a whole community
//! ('*') when its founding record comes or goes. A voucher that becomes
//! known re-walks those whose basis named it, and their verdicts name their
//! subjects in turn. [`Db::refresh_standing`] recomputes only those, the
//! identities whose `next_change_ms` has come (the timer: a voucher
//! starting or expiring, founding standing ending, a link coming into
//! effect), and those whose link stopped or started waiting. Nothing is
//! scanned.
//!
//! [`Db::rebuild_standing`] derives the same from scratch; a test holds the
//! two to each other, across shuffled arrival orders and a restart.
//!
//! An identity the records say nothing about has no row, and reads as a
//! Visitor who was never a member. Subscriber is known only on the
//! subscriber's own node, and is the node's to add for its owner.

use std::collections::BTreeSet;

use anyhow::{Context, Result, bail};
use iroh::PublicKey;
use osp_proto::{
    Payload, SignedObject,
    community::CommunityId,
    object::ObjectId,
    rpc::{MemberRole, MembershipStatus},
    standing::{
        self, BasisCheck, Facts, IssuerBasis, Level, LinkFacts, Office, Standing, Status,
        VoucherFacts,
    },
    writer::{self, AnswerFacts, RecognitionFacts, WriterTerm},
};
use rusqlite::{OptionalExtension, Transaction, params};

use super::{Db, community_walk};

/// The dirty mark for a whole community.
const ALL: &str = "*";

/// What a refresh did.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Refreshed {
    /// Rows read to find what to recompute: dirty marks and standing rows
    /// whose time has come. A refresh with nothing to do reads none.
    pub examined: usize,
    /// Identities recomputed.
    pub derived: usize,
}

/// What every identity's standing in one community reads alike, from its
/// founding record alone: activation and a fixture's roles. Loaded only
/// when there's something to recompute.
struct Community {
    id: CommunityId,
    /// Activation, from the founding record's own date.
    activation: Option<i64>,
    founders: BTreeSet<PublicKey>,
    writers: BTreeSet<PublicKey>,
    restricted: BTreeSet<PublicKey>,
}

impl Community {
    fn load(tx: &Transaction, id: &CommunityId) -> Result<Self> {
        let mut c = Self {
            id: *id,
            activation: None,
            founders: BTreeSet::new(),
            writers: BTreeSet::new(),
            restricted: BTreeSet::new(),
        };
        let signed: Option<String> = tx
            .query_row(
                "SELECT signed FROM community_records WHERE id = ?1",
                params![id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        let Some(signed) = signed else {
            return Ok(c);
        };
        let obj: SignedObject =
            serde_json::from_str(&signed).context("corrupt community record")?;
        let Payload::Community(record) = obj.stored_payload()? else {
            bail!("a stored community record isn't one");
        };
        c.activation = Some(
            osp_proto::parse_rfc3339_ms(&record.published)
                .context("a founding record's date can't be read")?,
        );
        c.roles(record);
        Ok(c)
    }

    /// A fixture's founders, writers and restricted identities, standing in
    /// for certified offices, recognitions (5.4) and discipline (stage 10).
    #[cfg(feature = "community-fixtures")]
    fn roles(&mut self, record: osp_proto::community::CommunityRecord) {
        if let osp_proto::community::CommunityBody::FixtureFounding(f) = record.body {
            self.founders = f.founders.into_iter().collect();
            self.writers = f.writers.into_iter().collect();
            self.restricted = f.restricted.into_iter().collect();
        }
    }

    #[cfg(not(feature = "community-fixtures"))]
    fn roles(&mut self, _record: osp_proto::community::CommunityRecord) {}

    /// Every identity the records say something about, for a rebuild.
    fn named(&self, tx: &Transaction) -> Result<BTreeSet<String>> {
        let mut who: BTreeSet<String> = self.restricted.iter().map(|k| k.to_string()).collect();
        let rows: Vec<String> = tx
            .prepare(
                "SELECT member FROM community_members WHERE community = ?1
                 UNION
                 SELECT subject FROM community_walk
                 WHERE community = ?1 AND verdict IN ('valid', 'todo', 'waiting')
                 UNION
                 SELECT actor FROM community_records
                 WHERE community = ?1
                   AND kind IN ('membership_withdrawal', 'membership_reactivation')
                 UNION
                 SELECT author FROM community_pending_links WHERE community = ?1",
            )?
            .query_map(params![self.id.to_string()], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        who.extend(rows);
        Ok(who)
    }
}

/// Whether `identity` founded `community` by its founding record: in stage
/// 5, one of a fixture's `founders`, who inherit Moderator (ADR 0048 §5.4).
pub(super) fn is_founder_by_record(
    tx: &Transaction,
    community: &CommunityId,
    identity: &PublicKey,
) -> Result<bool> {
    Ok(Community::load(tx, community)?.founders.contains(identity))
}

/// Whether the founding record makes `identity` a founder it doesn't
/// restrict: the office basis a founding recognition reads (ADR 0048
/// §5.4). A fixture's restrictions stand for the community's life, so
/// they're evidence at any date, not a later record.
pub(super) fn office_by_record(
    tx: &Transaction,
    community: &CommunityId,
    identity: &PublicKey,
) -> Result<bool> {
    let c = Community::load(tx, community)?;
    Ok(c.founders.contains(identity) && !c.restricted.contains(identity))
}

/// Whether the founding record makes `identity` a founder or a Writer it
/// doesn't restrict: the Writer basis a founding sponsorship reads (ADR
/// 0048 §5.5).
pub(super) fn writer_by_record(
    tx: &Transaction,
    community: &CommunityId,
    identity: &PublicKey,
) -> Result<bool> {
    let c = Community::load(tx, community)?;
    Ok(
        (c.founders.contains(identity) || c.writers.contains(identity))
            && !c.restricted.contains(identity),
    )
}

/// Whether `identity` has a withdrawal or reactivation in `community`
/// waiting for the link it names.
pub(super) fn link_pending(
    conn: &rusqlite::Connection,
    community: &CommunityId,
    identity: &PublicKey,
) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM community_pending_links WHERE community = ?1 AND author = ?2",
            params![community.to_string(), identity.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

fn is_member(tx: &Transaction, community: &CommunityId, identity: &PublicKey) -> Result<bool> {
    Ok(tx
        .query_row(
            "SELECT 1 FROM community_members WHERE community = ?1 AND member = ?2",
            params![community.to_string(), identity.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// A link's facts from its stored signed bytes, if it's a link.
fn link_of(id: &str, signed: &str) -> Result<Option<LinkFacts>> {
    let obj: SignedObject = serde_json::from_str(signed).context("corrupt community record")?;
    let Payload::Community(record) = obj.stored_payload()? else {
        bail!("a stored community record isn't one");
    };
    Ok(LinkFacts::of(id.parse()?, &record))
}

/// One identity's row, as derived.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    standing: Standing,
    link_pending: bool,
    next_change: Option<i64>,
}

/// What the rules read of one identity, owned.
struct Known {
    founding: Option<(i64, i64)>,
    /// Its links stored here, in any order; `chain` is what they make.
    links: Vec<LinkFacts>,
    vouchers: Vec<VoucherFacts>,
    undecided: Vec<VoucherFacts>,
    chain: Vec<LinkFacts>,
    link_pending: bool,
    writer: Vec<WriterTerm>,
    office: Option<(Office, i64)>,
    restricted: bool,
}

impl Known {
    fn facts(&self) -> Facts<'_> {
        Facts {
            founding: self.founding,
            vouchers: &self.vouchers,
            undecided: &self.undecided,
            chain: &self.chain,
            link_pending: self.link_pending,
            writer: &self.writer,
            office: self.office,
            restricted: self.restricted,
            subscribed: false,
        }
    }

    /// The records say nothing about it.
    fn is_empty(&self) -> bool {
        self.founding.is_none()
            && self.vouchers.is_empty()
            && self.undecided.is_empty()
            && self.chain.is_empty()
            && !self.link_pending
            && !self.restricted
    }
}

/// Reads standing at any time from the records of one community, as the
/// rules do, rather than from the table, which holds only the last refresh.
pub(super) struct StandingAt(Community);

impl StandingAt {
    pub(super) fn load(tx: &Transaction, community: &CommunityId) -> Result<Self> {
        Ok(Self(Community::load(tx, community)?))
    }

    /// The founders and Writers the founding record makes, but for those it
    /// restricts.
    pub(super) fn writers_by_record(&self) -> BTreeSet<PublicKey> {
        let c = &self.0;
        c.founders
            .union(&c.writers)
            .filter(|who| !c.restricted.contains(*who))
            .copied()
            .collect()
    }

    /// `identity`'s standing at `t`.
    pub(super) fn of(&self, tx: &Transaction, identity: &PublicKey, t: i64) -> Result<Standing> {
        let k = known(tx, &self.0, identity)?;
        Ok(standing::standing(identity, t, &k.facts()))
    }
}

/// Keeps a Writer recognition just stored, by subject and by moderator.
pub(super) fn keep_recognition(
    tx: &Transaction,
    community: &CommunityId,
    r: &RecognitionFacts,
) -> Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO community_recognitions
         (id, community, moderator, subject, published_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            r.id.to_string(),
            community.to_string(),
            r.moderator.to_string(),
            r.subject.to_string(),
            r.published_ms
        ],
    )?;
    Ok(())
}

/// Fills `community_recognitions` from the recognitions already held, when
/// the table comes.
pub(super) fn backfill_recognitions(tx: &Transaction) -> Result<()> {
    let rows: Vec<(String, String, String)> = tx
        .prepare(
            "SELECT id, community, signed FROM community_records
             WHERE kind = 'writer_recognition'",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, community, signed) in rows {
        let record = parsed(&signed)?;
        if let Some(r) = RecognitionFacts::of(id.parse()?, &record) {
            keep_recognition(tx, &community.parse()?, &r)?;
        }
    }
    Ok(())
}

/// A stored community record, parsed from its signed bytes.
fn parsed(signed: &str) -> Result<osp_proto::community::CommunityRecord> {
    let obj: SignedObject = serde_json::from_str(signed).context("corrupt community record")?;
    let Payload::Community(record) = obj.stored_payload()? else {
        bail!("a stored community record isn't one");
    };
    Ok(record)
}

/// `subject`'s Writer terms in `c` from the recognitions and answers held: a
/// recognition counts if what it names shows its moderator one with
/// standing at its `published` ([`writer::recognition_check`]): its office
/// by the founding record and its member basis, never the moderator's later
/// records, so it's the same whenever it's read and nothing the moderator
/// signs afterwards takes it back.
/// A fixture's writers are open terms from activation.
fn writer_terms(
    tx: &Transaction,
    c: &Community,
    subject: &PublicKey,
    since: Option<i64>,
) -> Result<Vec<WriterTerm>> {
    let community = c.id.to_string();
    let who = subject.to_string();
    let recognitions: Vec<RecognitionFacts> = tx
        .prepare(
            "SELECT r.id, r.signed FROM community_recognitions g
             JOIN community_records r ON r.id = g.id
             WHERE g.community = ?1 AND g.subject = ?2",
        )?
        .query_map(params![community, who], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .map(|(id, signed)| Ok(RecognitionFacts::of(id.parse()?, &parsed(&signed)?)))
        .filter_map(Result::transpose)
        .collect::<Result<_>>()?;
    let mut terms: Vec<WriterTerm> = since
        .filter(|_| c.writers.contains(subject))
        .map(WriterTerm::open)
        .into_iter()
        .collect();
    if recognitions.is_empty() {
        return Ok(terms);
    }
    let answers: Vec<AnswerFacts> = tx
        .prepare(
            "SELECT id, signed FROM community_records
             WHERE community = ?1 AND actor = ?2
               AND kind IN ('writer_acceptance', 'writer_resignation')",
        )?
        .query_map(params![community, who], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .map(|(id, signed)| Ok(AnswerFacts::of(id.parse()?, &parsed(&signed)?)))
        .filter_map(Result::transpose)
        .collect::<Result<_>>()?;
    let mut counts = BTreeSet::new();
    for r in &recognitions {
        let office = c.founders.contains(&r.moderator) && !c.restricted.contains(&r.moderator);
        let evidence = community_walk::evidence(tx, &c.id, &r.member_basis)?;
        if writer::recognition_check(r, office, &evidence) == BasisCheck::Holds {
            counts.insert(r.id);
        }
    }
    terms.extend(writer::writer_terms(
        subject,
        &recognitions,
        &answers,
        |r| counts.contains(&r.id),
    ));
    terms.sort_unstable_by_key(|t| (t.from, t.recognized, t.until));
    Ok(terms)
}

/// `identity`'s withdrawals and reactivations in `community` held here: at
/// most a pair a day, as rejoining takes 24 hours.
fn links_of(
    tx: &Transaction,
    community: &CommunityId,
    identity: &PublicKey,
) -> Result<Vec<LinkFacts>> {
    tx.prepare(
        "SELECT id, signed FROM community_records
         WHERE community = ?1 AND actor = ?2
           AND kind IN ('membership_withdrawal', 'membership_reactivation')",
    )?
    .query_map(params![community.to_string(), identity.to_string()], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?
    .collect::<rusqlite::Result<Vec<_>>>()?
    .into_iter()
    .filter_map(|(id, signed)| link_of(&id, &signed).transpose())
    .collect()
}

/// When `identity` last left `community` publicly, at or before `t`, by the
/// links held here. A Writer recognition dated by then ended with it for
/// good, accepted or not (ADR 0048 §5.4).
pub(super) fn last_left(
    tx: &Transaction,
    community: &CommunityId,
    identity: &PublicKey,
    t: i64,
) -> Result<Option<i64>> {
    let chain = standing::chain(identity, &links_of(tx, community, identity)?);
    Ok(last_withdrawal(&chain, t))
}

/// The latest withdrawal of `chain` dated at or before `t`.
fn last_withdrawal(chain: &[LinkFacts], t: i64) -> Option<i64> {
    chain
        .iter()
        .rev()
        .find(|l| l.kind == standing::LinkKind::Withdrawal && l.published_ms <= t)
        .map(|l| l.published_ms)
}

/// Everything the records and the walk say of `identity` in `c`.
fn known(tx: &Transaction, c: &Community, identity: &PublicKey) -> Result<Known> {
    let mut k = known_but_writer(tx, c, identity)?;
    let since = k.founding.map(|(a, _)| a);
    k.writer = writer_terms(tx, c, identity, since)?;
    Ok(k)
}

/// Everything the records and the walk say of `identity` in `c`, but its
/// Writer terms.
fn known_but_writer(tx: &Transaction, c: &Community, identity: &PublicKey) -> Result<Known> {
    let community = c.id.to_string();
    let who = identity.to_string();
    let mut vouchers = Vec::new();
    let mut undecided = Vec::new();
    {
        let mut stmt = tx.prepare(
            "SELECT id, issuer, published_ms, basis, verdict FROM community_walk
             WHERE community = ?1 AND subject = ?2
               AND verdict IN ('valid', 'todo', 'waiting')",
        )?;
        let mut q = stmt.query(params![community, who])?;
        while let Some(r) = q.next()? {
            let facts = VoucherFacts {
                id: r.get::<_, String>(0)?.parse()?,
                issuer: r.get::<_, String>(1)?.parse()?,
                subject: *identity,
                published_ms: r.get(2)?,
                basis: serde_json::from_str::<IssuerBasis>(&r.get::<_, String>(3)?)?,
            };
            if r.get::<_, String>(4)? == "valid" {
                vouchers.push(facts);
            } else {
                undecided.push(facts);
            }
        }
    }
    let links = links_of(tx, &c.id, identity)?;
    // Founding standing, and a fixture's roles, are its members', from
    // activation.
    let since = match c.activation {
        Some(a) if is_member(tx, &c.id, identity)? => Some(a),
        _ => None,
    };
    Ok(Known {
        founding: since.map(|a| (a, standing::founding_until(&c.id, identity, a))),
        vouchers,
        undecided,
        chain: standing::chain(identity, &links),
        links,
        link_pending: link_pending(tx, &c.id, identity)?,
        writer: Vec::new(),
        office: since
            .filter(|_| c.founders.contains(identity))
            .map(|s| (Office::Founder, s)),
        restricted: c.restricted.contains(identity),
    })
}

/// `identity`'s standing in `c` at `now`, or None if the records say
/// nothing about it.
fn derive(tx: &Transaction, c: &Community, identity: &PublicKey, now: i64) -> Result<Option<Row>> {
    let k = known(tx, c, identity)?;
    if k.is_empty() {
        return Ok(None);
    }
    let facts = k.facts();
    Ok(Some(Row {
        standing: standing::standing(identity, now, &facts),
        link_pending: k.link_pending,
        next_change: standing::next_change(now, &facts),
    }))
}

/// What the owner's unsubscribing from `community` takes (ADR 0048, "Signed
/// by the node, on the owner's word").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leave {
    /// They haven't held recognized membership since their last withdrawal,
    /// or never did: nothing is signed, and leaving stays private.
    Private,
    /// A public withdrawal, naming the link it follows (none to start the
    /// chain).
    Public { after: Option<ObjectId> },
    /// A link of theirs waits for one this node never signed, so their
    /// chain can't be known: decided on subscribing again.
    Undecided,
}

/// What the owner's unsubscribing from `community` at `t` takes. Their
/// chain is read from the links stored here and the ones their node signed
/// (`membership_own`), so a link of theirs waiting for one this node signed
/// is placed all the same. Held membership is read by founding standing and
/// vouchers, whatever a restriction says, or from the node's own note of
/// when it last saw them hold it (`membership_held`), which outlasts the
/// vouchers that showed it.
pub(super) fn departure(
    tx: &Transaction,
    community: &CommunityId,
    owner: &PublicKey,
    t: i64,
) -> Result<Leave> {
    let c = Community::load(tx, community)?;
    leave(tx, community, owner, &known(tx, &c, owner)?, t)
}

/// `departure`, from what the records show of the owner, `k`.
fn leave(
    tx: &Transaction,
    community: &CommunityId,
    owner: &PublicKey,
    k: &Known,
    t: i64,
) -> Result<Leave> {
    let mut links = k.links.clone();
    for l in own_links(tx, community, owner)? {
        if !links.iter().any(|x| x.id == l.id) {
            links.push(l);
        }
    }
    let chain = standing::chain(owner, &links);
    if k.link_pending {
        let waiting: Vec<String> = tx
            .prepare("SELECT id FROM community_pending_links WHERE community = ?1 AND author = ?2")?
            .query_map(params![community.to_string(), owner.to_string()], |r| {
                r.get(0)
            })?
            .collect::<rusqlite::Result<_>>()?;
        if !waiting
            .iter()
            .all(|w| chain.iter().any(|l| l.id.to_string() == *w))
        {
            return Ok(Leave::Undecided);
        }
    }
    // Withdrawn already: nothing to add.
    if chain
        .last()
        .is_some_and(|l| l.kind == standing::LinkKind::Withdrawal)
    {
        return Ok(Leave::Private);
    }
    let facts = Facts {
        chain: &chain,
        link_pending: false,
        ..k.facts()
    };
    let left = last_withdrawal(&chain, t);
    let noted = held_ms(tx, community)?.is_some_and(|h| h <= t && left.is_none_or(|w| h > w));
    Ok(
        if noted || standing::held_since_last_withdrawal(owner, t, &facts) {
            Leave::Public {
                after: chain.last().map(|l| l.id),
            }
        } else {
            Leave::Private
        },
    )
}

/// What the owner is told of their own place in a community, by the records
/// their node holds (ADR 0048 §5.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OwnerView {
    /// Unsubscribing now would sign a public withdrawal.
    pub leaving_public: bool,
    pub status: MembershipStatus,
    /// What they are as a member, or will be again (`standing::role`). None
    /// where there's none to tell of (`CommunityMembership::role`).
    pub role: Option<MemberRole>,
}

/// The owner's place in `community` at `t`: what leaving takes, and where
/// their membership stands, from one reading of the records.
///
/// The records lose a lapse: the vouchers that showed the membership go 60
/// days after their dates, or sooner for room. What's left then says
/// "never", or dates it by an older end, as a founding member's who went on
/// by vouchers. The node's own note of when it last saw them a member
/// outlasts those (`membership_held`), so the owner is told that it lapsed,
/// and the day only while the records still give it. The note itself isn't
/// told as the day: a node that was off when the membership ran out noted
/// an earlier one. Standing is read from the records alone, as before.
pub(super) fn owner_view(
    tx: &Transaction,
    community: &CommunityId,
    owner: &PublicKey,
    t: i64,
) -> Result<OwnerView> {
    let c = Community::load(tx, community)?;
    let k = known(tx, &c, owner)?;
    let facts = k.facts();
    let held = held_ms(tx, community)?.filter(|h| *h <= t);
    let status = match standing::standing(owner, t, &facts).status {
        Status::Member { .. } => MembershipStatus::Member,
        Status::Lapsed { at } => MembershipStatus::Lapsed {
            at_ms: held.is_none_or(|h| h <= at).then_some(at),
        },
        Status::Never if held.is_some() => MembershipStatus::Lapsed { at_ms: None },
        Status::Withdrawn { since } => {
            // Their node signs the reactivation at its first round after 24
            // hours. It makes them a member only if founding standing or
            // unexpired vouchers would then: otherwise they're back with
            // nothing, as after a lapse, and mustn't be told an hour.
            let again = since + standing::REJOIN_AFTER_MS;
            let member = !k.restricted
                && standing::valid_until(owner, again.max(t), k.founding, &k.vouchers).is_some();
            MembershipStatus::Withdrawn {
                since_ms: since,
                again_ms: member.then_some(again),
            }
        }
        Status::Restricted => MembershipStatus::Restricted,
        Status::Pending => MembershipStatus::Pending,
        Status::Never => MembershipStatus::Never,
    };
    let role = match status {
        MembershipStatus::Pending | MembershipStatus::Never | MembershipStatus::Restricted => None,
        _ => Some(match standing::role(t, &facts) {
            Level::Founder => MemberRole::Founder,
            Level::Moderator => MemberRole::Moderator,
            Level::Writer => MemberRole::Writer,
            Level::Reader | Level::Subscriber | Level::Visitor => MemberRole::Reader,
        }),
    };
    Ok(OwnerView {
        leaving_public: matches!(leave(tx, community, owner, &k, t)?, Leave::Public { .. }),
        status,
        role,
    })
}

/// The owner's links in `community` its node signed.
fn own_links(
    tx: &Transaction,
    community: &CommunityId,
    owner: &PublicKey,
) -> Result<Vec<LinkFacts>> {
    let rows: Vec<(String, String)> = tx
        .prepare("SELECT id, signed FROM membership_own WHERE community = ?1")?
        .query_map(params![community.to_string()], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows
        .iter()
        .map(|(id, signed)| link_of(id, signed))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .flatten()
        .filter(|l| l.author == *owner)
        .collect())
}

/// When the node last saw its owner hold recognized membership of
/// `community`, if it ever did.
fn held_ms(tx: &Transaction, community: &CommunityId) -> Result<Option<i64>> {
    Ok(tx
        .query_row(
            "SELECT held_ms FROM membership_held WHERE community = ?1",
            params![community.to_string()],
            |r| r.get(0),
        )
        .optional()?)
}

/// Notes that the owner held recognized membership of `community` up to
/// `now`, or up to when it lapsed, as the refreshed table shows: read by
/// founding standing and vouchers, whatever a restriction says. Kept after
/// those vouchers go, so leaving later is still known to be public.
///
/// True the first time this node sees them a member by vouchers, for them to
/// be told once (ADR 0048 §5.7): never for a founding member, who was one
/// from the start, nor for a membership that came back.
pub(super) fn note_held(
    tx: &Transaction,
    community: &CommunityId,
    owner: &PublicKey,
    now: i64,
) -> Result<bool> {
    let row: Option<(String, Option<i64>)> = tx
        .query_row(
            "SELECT status, status_ms FROM community_standing
             WHERE community = ?1 AND identity = ?2",
            params![community.to_string(), owner.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let held = match row.as_ref().map(|(s, at)| (s.as_str(), *at)) {
        // The row was brought up to date a moment ago: it may have run out
        // since.
        Some(("member", until)) => Some(until.map_or(now, |until| until.min(now))),
        Some(("lapsed", at)) => at,
        Some(("restricted", _)) => {
            let k = known(tx, &Community::load(tx, community)?, owner)?;
            (standing::withdrawn_since(&k.chain, now).is_none()
                && standing::valid_until(owner, now, k.founding, &k.vouchers).is_some())
            .then_some(now)
        }
        _ => None,
    };
    let Some(at) = held else {
        return Ok(false);
    };
    let first = held_ms(tx, community)?.is_none();
    tx.execute(
        "INSERT INTO membership_held (community, held_ms) VALUES (?1, ?2)
         ON CONFLICT (community) DO UPDATE SET held_ms = max(held_ms, excluded.held_ms)",
        params![community.to_string(), at],
    )?;
    Ok(first
        && row.is_some_and(|(status, _)| status == "member")
        && !is_member(tx, community, owner)?)
}

/// The owner's withdrawal a reactivation would name in `community` at
/// `now`, and when it may be signed: the chain ends with it, and no link of
/// the owner's waits. None if the owner isn't withdrawn.
pub(super) fn reactivation_due(
    tx: &Transaction,
    community: &CommunityId,
    owner: &PublicKey,
) -> Result<Option<(ObjectId, i64)>> {
    let c = Community::load(tx, community)?;
    let k = known(tx, &c, owner)?;
    if k.link_pending {
        return Ok(None);
    }
    Ok(k.chain
        .last()
        .filter(|l| l.kind == standing::LinkKind::Withdrawal)
        .map(|l| (l.id, l.published_ms + standing::REJOIN_AFTER_MS)))
}

fn status_cols(s: &Status) -> (&'static str, Option<i64>) {
    match *s {
        Status::Member { valid_until } => ("member", Some(valid_until)),
        Status::Lapsed { at } => ("lapsed", Some(at)),
        Status::Withdrawn { since } => ("withdrawn", Some(since)),
        Status::Restricted => ("restricted", None),
        Status::Pending => ("pending", None),
        Status::Never => ("never", None),
    }
}

fn status_from(name: &str, at: Option<i64>) -> Result<Status> {
    let at = || at.context("a standing's time is missing");
    Ok(match name {
        "member" => Status::Member { valid_until: at()? },
        "lapsed" => Status::Lapsed { at: at()? },
        "withdrawn" => Status::Withdrawn { since: at()? },
        "restricted" => Status::Restricted,
        "pending" => Status::Pending,
        "never" => Status::Never,
        other => bail!("unknown standing {other}"),
    })
}

fn level_name(l: Level) -> &'static str {
    match l {
        Level::Visitor => "visitor",
        Level::Subscriber => "subscriber",
        Level::Reader => "reader",
        Level::Writer => "writer",
        Level::Moderator => "moderator",
        Level::Founder => "founder",
    }
}

fn level_from(name: &str) -> Result<Level> {
    Ok(match name {
        "visitor" => Level::Visitor,
        "subscriber" => Level::Subscriber,
        "reader" => Level::Reader,
        "writer" => Level::Writer,
        "moderator" => Level::Moderator,
        "founder" => Level::Founder,
        other => bail!("unknown level {other}"),
    })
}

fn office_name(o: Office) -> &'static str {
    match o {
        Office::Moderator => "moderator",
        Office::Founder => "founder",
    }
}

fn office_from(name: &str) -> Result<Office> {
    Ok(match name {
        "moderator" => Office::Moderator,
        "founder" => Office::Founder,
        other => bail!("unknown office {other}"),
    })
}

/// Recomputes `identity`'s row.
fn store(tx: &Transaction, c: &Community, identity: &str, now: i64) -> Result<()> {
    let key: PublicKey = identity.parse()?;
    let community = c.id.to_string();
    match derive(tx, c, &key, now)? {
        None => {
            tx.execute(
                "DELETE FROM community_standing WHERE community = ?1 AND identity = ?2",
                params![community, identity],
            )?;
        }
        Some(row) => {
            let (status, status_ms) = status_cols(&row.standing.status);
            tx.execute(
                "INSERT OR REPLACE INTO community_standing
                 (community, identity, status, status_ms, level, office, link_pending,
                  next_change_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    community,
                    identity,
                    status,
                    status_ms,
                    level_name(row.standing.level),
                    row.standing.office.map(office_name),
                    row.link_pending,
                    row.next_change
                ],
            )?;
        }
    }
    Ok(())
}

/// Brings `community`'s standing up to `now`, which only runs forward: the
/// identities marked dirty (a link starting or stopping waiting marks its
/// author), and those whose `next_change_ms` has come, read by its index.
/// Nothing else is read; with nothing to do, nothing is loaded.
pub(super) fn refresh(tx: &Transaction, community: &CommunityId, now: i64) -> Result<Refreshed> {
    let cs = community.to_string();
    let dirty: Vec<String> = tx
        .prepare("SELECT identity FROM community_standing_dirty WHERE community = ?1")?
        .query_map(params![cs], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let due: Vec<String> = tx
        .prepare(
            "SELECT identity FROM community_standing
             WHERE community = ?1 AND next_change_ms <= ?2",
        )?
        .query_map(params![cs, now], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut done = Refreshed {
        examined: dirty.len() + due.len(),
        derived: 0,
    };
    if dirty.is_empty() && due.is_empty() {
        return Ok(done);
    }
    let mut who: BTreeSet<String> = due.into_iter().collect();
    // A moderator's records changed: their standing when they recognized
    // someone may have too. The clock alone changes no past standing.
    if !dirty.iter().any(|d| d == ALL) {
        let mut stmt = tx.prepare(
            "SELECT subject FROM community_recognitions
             WHERE community = ?1 AND moderator = ?2",
        )?;
        for moderator in &dirty {
            let subjects: Vec<String> = stmt
                .query_map(params![cs, moderator], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            done.examined += subjects.len();
            who.extend(subjects);
        }
    }
    who.extend(dirty);
    let c = Community::load(tx, community)?;
    if who.remove(ALL) {
        // A whole community: everyone named, and every row held, so one
        // the records no longer name goes.
        let held: Vec<String> = tx
            .prepare("SELECT identity FROM community_standing WHERE community = ?1")?
            .query_map(params![cs], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        done.examined += held.len();
        who.extend(held);
        who.extend(c.named(tx)?);
    }
    for identity in &who {
        store(tx, &c, identity, now)?;
    }
    done.derived = who.len();
    tx.execute(
        "DELETE FROM community_standing_dirty WHERE community = ?1",
        params![cs],
    )?;
    Ok(done)
}

/// `identity`'s standing in `community` as last refreshed: a Visitor who
/// was never a member if the records say nothing of it.
pub(super) fn read(
    conn: &rusqlite::Connection,
    community: &CommunityId,
    identity: &PublicKey,
) -> Result<Standing> {
    let row: Option<(String, Option<i64>, String, Option<String>)> = conn
        .query_row(
            "SELECT status, status_ms, level, office FROM community_standing
             WHERE community = ?1 AND identity = ?2",
            params![community.to_string(), identity.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    Ok(match row {
        None => Standing {
            level: Level::Visitor,
            status: Status::Never,
            office: None,
        },
        Some((status, at, level, office)) => Standing {
            level: level_from(&level)?,
            status: status_from(&status, at)?,
            office: office.as_deref().map(office_from).transpose()?,
        },
    })
}

/// Whether `identity` is a recognized member of `community` as last
/// refreshed: one row by its key.
pub(super) fn recognized(
    conn: &rusqlite::Connection,
    community: &str,
    identity: &str,
) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT status = 'member' FROM community_standing
             WHERE community = ?1 AND identity = ?2",
        )?
        .query_row(params![community, identity], |r| r.get(0))
        .optional()?
        .unwrap_or(false))
}

impl Db {
    /// Brings `community`'s derived standing up to `now` (ADR 0048 §5.3):
    /// a pull round does it after walking the vouchers.
    pub(crate) fn refresh_standing(&self, community: &CommunityId, now: i64) -> Result<Refreshed> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let done = refresh(&tx, community, now)?;
        tx.commit()?;
        Ok(done)
    }

    #[cfg(test)]
    /// Derives `community`'s standing from scratch at `now`, as a refresh
    /// after a restart from nothing would.
    pub(crate) fn rebuild_standing(&self, community: &CommunityId, now: i64) -> Result<Refreshed> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM community_standing WHERE community = ?1",
            params![community.to_string()],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO community_standing_dirty VALUES (?1, ?2)",
            params![community.to_string(), ALL],
        )?;
        let done = refresh(&tx, community, now)?;
        tx.commit()?;
        Ok(done)
    }

    #[cfg(any(test, feature = "community-fixtures"))]
    /// `identity`'s standing in `community` as last refreshed.
    pub(crate) fn community_standing(
        &self,
        community: &CommunityId,
        identity: &PublicKey,
    ) -> Result<Standing> {
        read(&self.conn(), community, identity)
    }

    /// Every identity's row of `community`'s standing, as `level status
    /// status_ms office link_pending next_change_ms`, for the standing
    /// event log (ADR 0048 §5.6).
    pub(crate) fn standing_snapshot(
        &self,
        community: &CommunityId,
    ) -> Result<std::collections::BTreeMap<String, String>> {
        let conn = self.conn();
        let rows = conn
            .prepare(
                "SELECT identity, level, status, status_ms, office, link_pending, next_change_ms
                 FROM community_standing WHERE community = ?1",
            )?
            .query_map(params![community.to_string()], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    format!(
                        "{} {} {:?} {:?} {} {:?}",
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<i64>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, bool>(5)?,
                        r.get::<_, Option<i64>>(6)?,
                    ),
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Every row of `community`'s standing, sorted, to compare.
    #[cfg(test)]
    pub(crate) fn standing_rows(&self, community: &CommunityId) -> Result<Vec<String>> {
        let conn = self.conn();
        let rows = conn
            .prepare(
                "SELECT identity, status, status_ms, level, office, link_pending, next_change_ms
                 FROM community_standing WHERE community = ?1 ORDER BY identity",
            )?
            .query_map(params![community.to_string()], |r| {
                Ok(format!(
                    "{} {} {:?} {} {:?} {} {:?}",
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, bool>(5)?,
                    r.get::<_, Option<i64>>(6)?,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }
}

#[cfg(all(test, feature = "community-fixtures"))]
pub(super) mod tests {
    use iroh::SecretKey;
    use osp_proto::{
        community::{CommunityBody, FixtureFounding},
        standing::{DAY_MS, MembershipReactivation, MembershipWithdrawal},
        writer::{ModeratorBasis, WriterAcceptance, WriterRecognition, WriterResignation},
    };

    use super::*;
    use crate::community::Received;
    use crate::db::community_walk::tests::{
        NOW, T0, key, open, receive, sign_at, subscribed, voucher, walk_all,
    };

    fn day(d: i64) -> i64 {
        T0 + d * DAY_MS
    }

    pub(in crate::db) fn leave(
        by: &SecretKey,
        c: CommunityId,
        after: Option<&SignedObject>,
        at: i64,
    ) -> SignedObject {
        let body = CommunityBody::MembershipWithdrawal(MembershipWithdrawal {
            after: after.map(|a| a.id()),
        });
        sign_at(by, Some(c), body, at)
    }

    pub(in crate::db) fn rejoin(
        by: &SecretKey,
        c: CommunityId,
        withdrawal: &SignedObject,
        at: i64,
    ) -> SignedObject {
        let body = CommunityBody::MembershipReactivation(MembershipReactivation {
            withdrawal: withdrawal.id(),
        });
        sign_at(by, Some(c), body, at)
    }

    /// Gardeners, founded at T0: Alice a founder, Bob a Writer, both
    /// founding members; Rita under discipline.
    pub(in crate::db) fn gardeners(
        alice: &SecretKey,
        bob: &SecretKey,
        rita: &SecretKey,
    ) -> (SignedObject, CommunityId) {
        let body = CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: vec![alice.public(), bob.public()],
            founders: vec![alice.public()],
            writers: vec![bob.public()],
            restricted: vec![rita.public()],
            rules: String::new(),
        });
        let obj = sign_at(alice, None, body, T0);
        let id = CommunityId::of_founding(obj.id());
        (obj, id)
    }

    fn at(db: &Db, c: &CommunityId, who: &SecretKey, t: i64) -> Standing {
        db.refresh_standing(c, t).unwrap();
        db.community_standing(c, &who.public()).unwrap()
    }

    /// Each standing's row, told apart: a founder, a Writer, a Reader by
    /// vouchers with `valid_until` at the second-latest expiry, one voucher
    /// that isn't enough, one being walked, one under discipline, one the
    /// records say nothing of. Then Kim leaves and rejoins, as Reader, and
    /// Alice's founding standing ends: she keeps the office, and can't act.
    #[test]
    fn each_standing_is_derived_and_told_apart() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy, lee, rita, nobody) =
            (key(1), key(2), key(3), key(4), key(5), key(6), key(7));
        let (found, c) = gardeners(&alice, &bob, &rita);
        subscribed(&db, &found, &c);
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let j = voucher(&alice, c, &jimmy, &[], 5);
        for v in [&a, &b, &j] {
            receive(&db, v).unwrap();
        }
        walk_all(&db, &c);
        // Kim's voucher for Lee, never walked: undecided.
        let l = voucher(&kim, c, &lee, &[&a, &b], 10);
        receive(&db, &l).unwrap();

        let t = day(12);
        let s = at(&db, &c, &alice, t);
        assert_eq!((s.level, s.office), (Level::Founder, Some(Office::Founder)));
        let until = standing::founding_until(&c, &alice.public(), T0);
        assert_eq!(s.status, Status::Member { valid_until: until });
        assert_eq!(at(&db, &c, &bob, t).level, Level::Writer);
        let s = at(&db, &c, &kim, t);
        assert_eq!(s.level, Level::Reader);
        assert_eq!(
            s.status,
            Status::Member {
                valid_until: day(33)
            }
        );
        let s = at(&db, &c, &jimmy, t);
        assert_eq!((s.level, s.status), (Level::Visitor, Status::Never));
        assert_eq!(at(&db, &c, &lee, t).status, Status::Pending);
        let s = at(&db, &c, &rita, t);
        assert_eq!((s.level, s.status), (Level::Visitor, Status::Restricted));
        assert_eq!(at(&db, &c, &nobody, t).status, Status::Never);
        assert!(
            !db.standing_rows(&c)
                .unwrap()
                .iter()
                .any(|r| r.starts_with(&nobody.public().to_string())),
            "no row for an identity the records say nothing of"
        );

        // Kim leaves on day 13: withdrawn from then, on her vouchers alone.
        let w = leave(&kim, c, None, day(13));
        receive(&db, &w).unwrap();
        assert_eq!(at(&db, &c, &kim, day(13) - 1).level, Level::Reader);
        assert_eq!(
            at(&db, &c, &kim, day(14)).status,
            Status::Withdrawn { since: day(13) }
        );
        // Back a day later: a Reader again on the same vouchers.
        receive(&db, &rejoin(&kim, c, &w, day(14))).unwrap();
        assert_eq!(
            at(&db, &c, &kim, day(15)).status,
            Status::Member {
                valid_until: day(33)
            }
        );
        // Lapsed at the second-latest expiry, with when.
        assert_eq!(
            at(&db, &c, &kim, day(33)).status,
            Status::Lapsed { at: day(33) }
        );

        // Alice's founding standing ends: lapsed, and still the founder,
        // who can't act on it until standing returns.
        let s = at(&db, &c, &alice, until);
        assert_eq!(s.status, Status::Lapsed { at: until });
        assert_eq!((s.level, s.office), (Level::Visitor, Some(Office::Founder)));
    }

    /// Bob, a Writer from the fixture, leaves and rejoins: a Reader again,
    /// never a Writer. A founder's office ends the same way.
    #[test]
    fn a_withdrawal_ends_a_role_for_good() {
        let (_dir, db) = open();
        let (alice, bob, rita) = (key(1), key(2), key(6));
        let (found, c) = gardeners(&alice, &bob, &rita);
        subscribed(&db, &found, &c);
        for who in [&alice, &bob] {
            let w = leave(who, c, None, day(2));
            receive(&db, &w).unwrap();
            receive(&db, &rejoin(who, c, &w, day(3))).unwrap();
        }
        let s = at(&db, &c, &bob, day(4));
        assert_eq!((s.level, s.office), (Level::Reader, None));
        let s = at(&db, &c, &alice, day(4));
        assert_eq!((s.level, s.office), (Level::Reader, None));
    }

    /// What each node tells its owner of their own place (ADR 0048 §5.7):
    /// what they are as a member; when a membership ran out, and what they
    /// are once it's back; and no role for someone never a member, still
    /// being checked, or restricted. Someone who has been a member leaves
    /// publicly.
    #[test]
    fn an_owner_is_told_where_they_stand_and_what_comes_back() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy, lee, rita) = (key(1), key(2), key(3), key(4), key(5), key(6));
        let (found, c) = gardeners(&alice, &bob, &rita);
        subscribed(&db, &found, &c);
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        for v in [&a, &b] {
            receive(&db, v).unwrap();
        }
        walk_all(&db, &c);
        // Kim's voucher for Lee, never walked: undecided.
        receive(&db, &voucher(&kim, c, &lee, &[&a, &b], 10)).unwrap();

        let told = |who: &SecretKey, t: i64| {
            let view = db.owner_view(&c, &who.public(), t).unwrap();
            (view.status, view.role, view.leaving_public)
        };
        let member = |role| (MembershipStatus::Member, Some(role), true);
        assert_eq!(told(&alice, day(12)), member(MemberRole::Founder));
        assert_eq!(told(&bob, day(12)), member(MemberRole::Writer));
        assert_eq!(told(&kim, day(12)), member(MemberRole::Reader));
        for (who, status) in [
            (&jimmy, MembershipStatus::Never),
            (&lee, MembershipStatus::Pending),
            (&rita, MembershipStatus::Restricted),
        ] {
            assert_eq!(told(who, day(12)), (status, None, false));
        }

        let lapsed = |at, role| {
            let at_ms = Some(at);
            (MembershipStatus::Lapsed { at_ms }, Some(role), true)
        };
        assert_eq!(told(&kim, day(40)), lapsed(day(33), MemberRole::Reader));
        let until = standing::founding_until(&c, &bob.public(), T0);
        assert_eq!(told(&bob, day(50)), lapsed(until, MemberRole::Writer));
    }

    /// A round of `owner`'s node at `t`, as far as their own membership
    /// goes: vouchers past their time go, standing is brought up to date,
    /// and that they're a member is noted.
    fn round(db: &Db, c: &CommunityId, owner: &SecretKey, t: i64) {
        db.walk_vouchers(c, standing::WALK_BATCH, t).unwrap();
        db.refresh_standing(c, t).unwrap();
        db.note_owner_held(c, &owner.public(), t).unwrap();
    }

    /// Kim's membership rested on two vouchers and ran out on day 33. Her
    /// node lets go of them 60 days after their dates, the day it ran out
    /// with them. It noted that she was a member, so from then she's told
    /// that it lapsed, and no day: neither that she never was one nor a day
    /// that's made up. Nothing else of her changes. By the records she was
    /// never a member, she has no standing and no offer, and her leaving is
    /// public as before. Jimmy, with one voucher, never was a member, and
    /// his node says so throughout.
    #[test]
    fn a_lapse_is_told_without_its_day_once_the_vouchers_that_gave_it_are_gone() {
        let (alice, bob, kim, jimmy, rita) = (key(1), key(2), key(3), key(4), key(6));
        let (found, c) = gardeners(&alice, &bob, &rita);
        let node = || {
            let (dir, db) = open();
            subscribed(&db, &found, &c);
            for v in [
                voucher(&alice, c, &kim, &[], 3),
                voucher(&bob, c, &kim, &[], 4),
                voucher(&alice, c, &jimmy, &[], 4),
            ] {
                receive(&db, &v).unwrap();
            }
            walk_all(&db, &c);
            (dir, db)
        };
        let told = |db: &Db, who: &SecretKey, t: i64| {
            round(db, &c, who, t);
            let view = db.owner_view(&c, &who.public(), t).unwrap();
            assert!(db.writer_offers(&c, &who.public(), t).unwrap().is_empty());
            (view.status, view.role, view.leaving_public)
        };
        let reader = Some(MemberRole::Reader);
        let lapsed = |at_ms| (MembershipStatus::Lapsed { at_ms }, reader, true);
        let (_dir, kims) = node();
        assert_eq!(
            told(&kims, &kim, day(6)),
            (MembershipStatus::Member, reader, true)
        );
        for d in [33, 45, 62] {
            assert_eq!(told(&kims, &kim, day(d)), lapsed(Some(day(33))), "day {d}");
        }
        // Alice's voucher goes on day 63 and Bob's on day 64.
        for d in [63, 64, 200] {
            assert_eq!(told(&kims, &kim, day(d)), lapsed(None), "day {d}");
            let s = at(&kims, &c, &kim, day(d));
            assert_eq!((s.level, s.status), (Level::Visitor, Status::Never));
        }

        let (_dir, jimmys) = node();
        for d in [6, 45, 64, 200] {
            assert_eq!(
                told(&jimmys, &jimmy, day(d)),
                (MembershipStatus::Never, None, false),
                "day {d}"
            );
        }
    }

    /// What's left of the records can't date a lapse that came later. Bob's
    /// founding standing ends between days 30 and 44, and he stays a member
    /// until day 50, by vouchers of Kim's and Jimmy's. Once those are gone
    /// his founding standing is all that's left, and the day it ended isn't
    /// the day his membership did: he's told none. He's still told that he's
    /// a Writer again when it's back.
    #[test]
    fn a_lapse_isnt_dated_by_an_older_end_that_is_still_known() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy, rita) = (key(1), key(2), key(3), key(4), key(6));
        let (found, c) = gardeners(&alice, &bob, &rita);
        subscribed(&db, &found, &c);
        for member in [&kim, &jimmy] {
            let theirs = [
                voucher(&alice, c, member, &[], 3),
                voucher(&bob, c, member, &[], 4),
            ];
            let his = voucher(member, c, &bob, &[&theirs[0], &theirs[1]], 20);
            for v in theirs.iter().chain([&his]) {
                receive(&db, v).unwrap();
            }
        }
        walk_all(&db, &c);
        let told = |t: i64| {
            round(&db, &c, &bob, t);
            let view = db.owner_view(&c, &bob.public(), t).unwrap();
            assert_eq!(
                (view.role, view.leaving_public),
                (Some(MemberRole::Writer), true)
            );
            view.status
        };
        let founding_ended = standing::founding_until(&c, &bob.public(), T0);
        assert!(founding_ended < day(50));
        assert_eq!(told(day(49)), MembershipStatus::Member);
        let lapsed = |at_ms| MembershipStatus::Lapsed { at_ms };
        assert_eq!(told(day(79)), lapsed(Some(day(50))));
        assert_eq!(told(day(80)), lapsed(None));
        assert_eq!(
            at(&db, &c, &bob, day(80)).status,
            Status::Lapsed { at: founding_ended },
            "the rules read the records alone, as before"
        );
    }

    /// A round notes that Kim is a member a moment after it read so, and
    /// her membership ran out in between. It's noted up to when it ran out,
    /// so that day stays the one she's told.
    #[test]
    fn a_membership_that_runs_out_as_it_is_noted_keeps_its_day() {
        let (_dir, db) = open();
        let (alice, bob, kim, rita) = (key(1), key(2), key(3), key(6));
        let (found, c) = gardeners(&alice, &bob, &rita);
        subscribed(&db, &found, &c);
        for v in [
            voucher(&alice, c, &kim, &[], 3),
            voucher(&bob, c, &kim, &[], 4),
        ] {
            receive(&db, &v).unwrap();
        }
        walk_all(&db, &c);
        db.refresh_standing(&c, day(33) - 1).unwrap();
        db.note_owner_held(&c, &kim.public(), day(33) + 20).unwrap();
        round(&db, &c, &kim, day(34));
        let status = db.owner_view(&c, &kim.public(), day(34)).unwrap().status;
        let at_ms = Some(day(33));
        assert_eq!(status, MembershipStatus::Lapsed { at_ms });
    }

    /// Back after leaving, an owner is told the hour their membership comes
    /// back only if they'd be a member then, by standing that still counts.
    /// Bob's founding standing does, so his is 24 hours after he left,
    /// though his node hasn't signed it yet. Kim's vouchers run out within
    /// those 24 hours: hers comes back as after a lapse, and she's told no
    /// hour. What each was went with leaving.
    #[test]
    fn an_owner_who_left_is_told_the_hour_only_if_it_brings_them_back() {
        let (_dir, db) = open();
        let (alice, bob, kim, rita) = (key(1), key(2), key(3), key(6));
        let (found, c) = gardeners(&alice, &bob, &rita);
        subscribed(&db, &found, &c);
        for v in [
            voucher(&alice, c, &kim, &[], 3),
            voucher(&bob, c, &kim, &[], 4),
        ] {
            receive(&db, &v).unwrap();
        }
        walk_all(&db, &c);
        receive(&db, &leave(&bob, c, None, day(5))).unwrap();
        receive(&db, &leave(&kim, c, None, day(32) + 1)).unwrap();

        let told = |who: &SecretKey, t: i64| db.owner_view(&c, &who.public(), t).unwrap();
        let left = |since_ms, again_ms| OwnerView {
            leaving_public: false,
            status: MembershipStatus::Withdrawn { since_ms, again_ms },
            role: Some(MemberRole::Reader),
        };
        assert_eq!(told(&bob, day(5) + 1), left(day(5), Some(day(6))));
        assert_eq!(told(&bob, day(7)), left(day(5), Some(day(6))));
        assert_eq!(told(&bob, day(50)), left(day(5), None), "that ended too");
        assert_eq!(told(&kim, day(32) + 2), left(day(32) + 1, None));
    }

    /// A reactivation that came before the withdrawal it names waits, and
    /// Kim's standing is unknown until the withdrawal comes.
    #[test]
    fn a_link_waiting_for_the_one_it_names_leaves_standing_unknown() {
        let (_dir, db) = open();
        let (alice, bob, kim, rita) = (key(1), key(2), key(3), key(6));
        let (found, c) = gardeners(&alice, &bob, &rita);
        subscribed(&db, &found, &c);
        for v in [
            voucher(&alice, c, &kim, &[], 3),
            voucher(&bob, c, &kim, &[], 4),
        ] {
            receive(&db, &v).unwrap();
        }
        walk_all(&db, &c);
        let w = leave(&kim, c, None, day(6));
        let r = rejoin(&kim, c, &w, day(8));
        let peer = Some(key(9).public());
        db.receive_community(&r, peer, NOW, |o| o.verify()).unwrap();
        assert_eq!(at(&db, &c, &kim, day(10)).status, Status::Pending);
        db.receive_community(&w, peer, NOW, |o| o.verify()).unwrap();
        assert_eq!(
            at(&db, &c, &kim, day(10)).status,
            Status::Member {
                valid_until: day(33)
            }
        );
        // Derived at day 7 from the same records: withdrawn then.
        db.rebuild_standing(&c, day(7)).unwrap();
        assert_eq!(
            db.community_standing(&c, &kim.public()).unwrap().status,
            Status::Withdrawn { since: day(6) }
        );
    }

    /// The refresh after a change and after nothing: the rows it reads to
    /// find its work, not only what it recomputes.
    fn work(db: &Db, c: &CommunityId, t: i64) -> (usize, usize) {
        let r = db.refresh_standing(c, t).unwrap();
        (r.examined, r.derived)
    }

    /// A refresh reads and recomputes only the identities a record or the
    /// clock named: none when nothing changed, Kim's alone for a new
    /// voucher of hers, and on her vouchers' expiry, by the timer.
    #[test]
    fn a_refresh_recomputes_only_what_changed() {
        let (_dir, db) = open();
        let (alice, bob, kim, rita) = (key(1), key(2), key(3), key(6));
        let (found, c) = gardeners(&alice, &bob, &rita);
        subscribed(&db, &found, &c);
        let (_, derived) = work(&db, &c, day(5));
        assert_eq!(derived, 3, "Alice, Bob and Rita: the whole community once");
        assert_eq!(work(&db, &c, day(5)), (0, 0));
        for v in [
            voucher(&alice, c, &kim, &[], 3),
            voucher(&bob, c, &kim, &[], 4),
        ] {
            receive(&db, &v).unwrap();
        }
        walk_all(&db, &c);
        assert_eq!(work(&db, &c, day(5)), (1, 1));
        assert_eq!(work(&db, &c, day(6)), (0, 0));
        // Day 33: Kim's second-latest voucher expires.
        assert_eq!(work(&db, &c, day(33)), (1, 1));
        assert_eq!(
            db.community_standing(&c, &kim.public()).unwrap().status,
            Status::Lapsed { at: day(33) }
        );
    }

    /// 200 founding members: once derived, a refresh with nothing due reads
    /// no row of theirs; one member's link, or a link of theirs starting
    /// and stopping waiting, reads that member alone; the day founding
    /// standing ends for some, it reads exactly those.
    #[test]
    fn a_refresh_reads_no_more_than_its_work_in_a_large_community() {
        let (_dir, db) = open();
        let members: Vec<SecretKey> = (0..200u8).map(|n| key(n.wrapping_add(20))).collect();
        let founder = &members[0];
        let body = CommunityBody::FixtureFounding(FixtureFounding {
            name: "Gardeners".into(),
            members: members.iter().map(|m| m.public()).collect(),
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
            rules: String::new(),
        });
        let found = sign_at(founder, None, body, T0);
        let c = CommunityId::of_founding(found.id());
        subscribed(&db, &found, &c);
        assert_eq!(work(&db, &c, day(1)).1, 200);
        assert_eq!(work(&db, &c, day(2)), (0, 0));

        // A reactivation before its withdrawal: waiting, then stored.
        let kim = &members[7];
        let w = leave(kim, c, None, day(3));
        let r = rejoin(kim, c, &w, day(5));
        let peer = Some(key(9).public());
        db.receive_community(&r, peer, NOW, |o| o.verify()).unwrap();
        assert_eq!(work(&db, &c, day(6)), (1, 1));
        assert_eq!(at(&db, &c, kim, day(6)).status, Status::Pending);
        db.receive_community(&w, peer, NOW, |o| o.verify()).unwrap();
        assert_eq!(work(&db, &c, day(6)), (1, 1));
        assert!(matches!(
            at(&db, &c, kim, day(6)).status,
            Status::Member { .. }
        ));
        assert_eq!(work(&db, &c, day(7)), (0, 0));

        // Founding standing ends over days 30 to 44: on day 33, those whose
        // end has come, and nobody else.
        let ended = members
            .iter()
            .filter(|m| standing::founding_until(&c, &m.public(), T0) <= day(33))
            .count();
        assert!(ended > 0 && ended < 200, "{ended}");
        assert_eq!(work(&db, &c, day(33)), (ended, ended));
        assert_eq!(work(&db, &c, day(33)), (0, 0));
    }

    /// A small shuffle, the same on every run.
    fn shuffled<T: Clone>(items: &[T], seed: u64) -> Vec<T> {
        let mut out = items.to_vec();
        let mut s = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        for i in (1..out.len()).rev() {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            out.swap(i, (s >> 33) as usize % (i + 1));
        }
        out
    }

    /// The same records in six arrival orders, refreshed after each one and
    /// at times between: every order ends with the same rows, they equal a
    /// rebuild from scratch, and both hold across a restart and as the
    /// clock runs on.
    #[test]
    fn incremental_equals_rebuild_in_any_order_and_across_a_restart() {
        let (alice, bob, kim, jimmy, rita) = (key(1), key(2), key(3), key(4), key(6));
        let (found, c) = gardeners(&alice, &bob, &rita);
        let a = voucher(&alice, c, &kim, &[], 3);
        let b = voucher(&bob, c, &kim, &[], 4);
        let k = voucher(&kim, c, &jimmy, &[&a, &b], 10);
        let a2 = voucher(&alice, c, &jimmy, &[], 11);
        let w = leave(&kim, c, None, day(12));
        let r = rejoin(&kim, c, &w, day(14));
        let w2 = leave(&kim, c, Some(&r), day(15));
        let bob_w = leave(&bob, c, None, day(16));
        // Alice recognizes Jimmy, who accepts: a Writer until his vouchers
        // run out.
        let rec = recognize(&alice, c, &jimmy, day(12));
        let acc = accept(&jimmy, c, &rec, day(13));
        let records = [a, b, k, a2, w, r, w2, bob_w, rec, acc];
        let peer = Some(key(9).public());

        let mut first: Option<Vec<String>> = None;
        for seed in 0..6 {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("t.db");
            {
                let db = Db::open(&path).unwrap();
                subscribed(&db, &found, &c);
                for (n, rec) in shuffled(&records, seed).iter().enumerate() {
                    db.receive_community(rec, peer, NOW, |o| o.verify())
                        .unwrap();
                    walk_all(&db, &c);
                    db.refresh_standing(&c, day(10 + n as i64)).unwrap();
                }
                db.refresh_standing(&c, day(20)).unwrap();
                let rows = db.standing_rows(&c).unwrap();
                db.rebuild_standing(&c, day(20)).unwrap();
                assert_eq!(db.standing_rows(&c).unwrap(), rows, "order {seed}: rebuild");
                match &first {
                    None => first = Some(rows),
                    Some(f) => assert_eq!(&rows, f, "order {seed}"),
                }
            }
            // Across a restart, and on as the clock runs.
            let db = Db::open(&path).unwrap();
            assert_eq!(db.refresh_standing(&c, day(20)).unwrap().derived, 0);
            assert_eq!(&db.standing_rows(&c).unwrap(), first.as_ref().unwrap());
            for t in [day(34), day(41), day(60)] {
                db.refresh_standing(&c, t).unwrap();
                let rows = db.standing_rows(&c).unwrap();
                db.rebuild_standing(&c, t).unwrap();
                assert_eq!(db.standing_rows(&c).unwrap(), rows, "order {seed} at {t}");
            }
        }
        let rows = first.unwrap();
        let kim_row = rows
            .iter()
            .find(|r| r.starts_with(&kim.public().to_string()))
            .unwrap();
        assert!(kim_row.contains(" withdrawn "), "{kim_row}");
        let bob_row = rows
            .iter()
            .find(|r| r.starts_with(&bob.public().to_string()))
            .unwrap();
        assert!(bob_row.contains(" withdrawn "), "{bob_row}");
        let jimmy_row = rows
            .iter()
            .find(|r| r.starts_with(&jimmy.public().to_string()))
            .unwrap();
        assert!(jimmy_row.contains(" writer "), "{jimmy_row}");
    }

    pub(in crate::db) fn recognize(
        by: &SecretKey,
        c: CommunityId,
        subject: &SecretKey,
        at: i64,
    ) -> SignedObject {
        recognize_on(by, c, subject, at, IssuerBasis::Founding)
    }

    fn recognize_on(
        by: &SecretKey,
        c: CommunityId,
        subject: &SecretKey,
        at: i64,
        member_basis: IssuerBasis,
    ) -> SignedObject {
        let body = CommunityBody::WriterRecognition(WriterRecognition {
            subject: subject.public(),
            moderator_basis: ModeratorBasis::Founding,
            member_basis,
        });
        sign_at(by, Some(c), body, at)
    }

    pub(in crate::db) fn accept(
        by: &SecretKey,
        c: CommunityId,
        recognition: &SignedObject,
        at: i64,
    ) -> SignedObject {
        let body = CommunityBody::WriterAcceptance(WriterAcceptance {
            recognition: recognition.id(),
        });
        sign_at(by, Some(c), body, at)
    }

    fn resign(by: &SecretKey, c: CommunityId, recognition: &SignedObject, at: i64) -> SignedObject {
        let body = CommunityBody::WriterResignation(WriterResignation {
            recognition: recognition.id(),
        });
        sign_at(by, Some(c), body, at)
    }

    /// The table and a rebuild from scratch at `t` agree.
    fn same_as_rebuild(db: &Db, c: &CommunityId, t: i64) {
        db.refresh_standing(c, t).unwrap();
        let rows = db.standing_rows(c).unwrap();
        db.rebuild_standing(c, t).unwrap();
        assert_eq!(
            db.standing_rows(c).unwrap(),
            rows,
            "at day {}",
            (t - T0) / DAY_MS
        );
    }

    /// ADR 0048 §5.4. Alice, a founder, recognizes Kim, a Reader: an offer
    /// until Kim accepts, and the acceptance recomputes Kim alone. Kim's
    /// vouchers run out and she can't act as a Writer; once Jimmy and Lee
    /// vouch for her she's a Writer again, with no new recognition. She
    /// resigns, and is a Reader.
    #[test]
    fn a_recognition_accepted_makes_a_writer_who_lapses_returns_and_resigns() {
        let (_dir, db) = open();
        let (alice, bob, kim, jimmy, lee, rita) = (key(1), key(2), key(3), key(4), key(5), key(6));
        let (found, c) = gardeners(&alice, &bob, &rita);
        subscribed(&db, &found, &c);
        let (ka, kb) = (
            voucher(&alice, c, &kim, &[], 3),
            voucher(&bob, c, &kim, &[], 4),
        );
        let (ja, jb) = (
            voucher(&alice, c, &jimmy, &[], 20),
            voucher(&bob, c, &jimmy, &[], 21),
        );
        let (la, lb) = (
            voucher(&alice, c, &lee, &[], 20),
            voucher(&bob, c, &lee, &[], 21),
        );
        for v in [&ka, &kb, &ja, &jb, &la, &lb] {
            receive(&db, v).unwrap();
        }
        walk_all(&db, &c);
        db.refresh_standing(&c, day(5)).unwrap();

        let rec = recognize(&alice, c, &kim, day(5));
        receive(&db, &rec).unwrap();
        assert_eq!(at(&db, &c, &kim, day(6)).level, Level::Reader, "an offer");
        receive(&db, &accept(&kim, c, &rec, day(7))).unwrap();
        assert_eq!(work(&db, &c, day(7)), (1, 1), "Kim alone");
        assert_eq!(at(&db, &c, &kim, day(7)).level, Level::Writer);
        assert_eq!(work(&db, &c, day(8)), (0, 0));
        same_as_rebuild(&db, &c, day(8));

        // Day 33: lapsed, and no Writer.
        let s = at(&db, &c, &kim, day(34));
        assert_eq!(
            (s.level, s.status),
            (Level::Visitor, Status::Lapsed { at: day(33) })
        );
        // Day 35: Jimmy and Lee, Readers, vouch for her: Writer again.
        for v in [
            voucher(&jimmy, c, &kim, &[&ja, &jb], 35),
            voucher(&lee, c, &kim, &[&la, &lb], 35),
        ] {
            receive(&db, &v).unwrap();
        }
        walk_all(&db, &c);
        assert_eq!(at(&db, &c, &kim, day(36)).level, Level::Writer);
        same_as_rebuild(&db, &c, day(36));

        receive(&db, &resign(&kim, c, &rec, day(37))).unwrap();
        assert_eq!(at(&db, &c, &kim, day(37) - 1).level, Level::Writer);
        assert_eq!(at(&db, &c, &kim, day(38)).level, Level::Reader);
        same_as_rebuild(&db, &c, day(38));
    }

    /// Nominations grant nothing (ADR 0048 §5.6, part 10). Lee, a Reader,
    /// is nominated by five members and is listed for Alice, the moderator,
    /// with all five; he's a Reader. Nor is he a Writer by accepting a
    /// nomination as if it were an offer, or by accepting a recognition
    /// that Kim, a Reader and no moderator, signs. Once Alice recognizes
    /// him and he accepts, he is one.
    #[test]
    fn nominations_and_a_readers_recognition_make_no_writer() {
        use osp_proto::writer::Nomination;
        let (_dir, db) = open();
        let [alice, bob, kim, jimmy, pat, sam, lee, rita] = [1, 2, 3, 4, 5, 6, 7, 8].map(key);
        let (found, c) = gardeners(&alice, &bob, &rita);
        subscribed(&db, &found, &c);
        for who in [&kim, &jimmy, &pat, &sam, &lee] {
            for (by, from) in [(&alice, 3), (&bob, 4)] {
                receive(&db, &voucher(by, c, who, &[], from)).unwrap();
            }
        }
        walk_all(&db, &c);
        let take = |obj: &SignedObject, d: i64| {
            // Whether it's kept or refused, it's what it does to Lee's
            // standing that's read.
            let _ = db.receive_community(obj, None, day(d), |o| o.verify());
        };
        let writers = |d: i64| {
            db.refresh_standing(&c, day(d)).unwrap();
            [&alice, &bob, &kim, &jimmy, &pat, &sam, &lee]
                .into_iter()
                .filter(|k| db.community_standing(&c, &k.public()).unwrap().level == Level::Writer)
                .map(|k| k.public())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            writers(5),
            [bob.public()],
            "Bob, a Writer from the founding"
        );

        let mut nominations = Vec::new();
        for (by, d) in [(&bob, 6), (&kim, 6), (&jimmy, 7), (&pat, 7), (&sam, 8)] {
            let body = CommunityBody::Nomination(Nomination {
                subject: lee.public(),
            });
            let obj = sign_at(by, Some(c), body, day(d));
            take(&obj, d);
            nominations.push(obj);
        }
        let listed = db.writer_suggestions(&c, &alice.public(), day(9)).unwrap();
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!((listed[0].subject, listed[0].nominators), (lee.public(), 5));
        assert_eq!(writers(9), [bob.public()], "five nominations");

        take(&accept(&lee, c, &nominations[0], day(10)), 10);
        assert_eq!(writers(10), [bob.public()], "a nomination accepted");

        let kims = recognize(&kim, c, &lee, day(11));
        take(&kims, 11);
        take(&accept(&lee, c, &kims, day(12)), 12);
        assert_eq!(writers(12), [bob.public()], "a Reader's recognition");
        same_as_rebuild(&db, &c, day(12));
        assert_eq!(writers(20), [bob.public()], "and none later");

        let alices = recognize(&alice, c, &lee, day(21));
        take(&alices, 21);
        take(&accept(&lee, c, &alices, day(22)), 22);
        assert_eq!(writers(22), [bob.public(), lee.public()]);
        same_as_rebuild(&db, &c, day(22));
    }

    /// A membership withdrawal ends Kim's recognition for good: back with
    /// valid vouchers she's a Reader, not a Writer. A resignation naming
    /// that older recognition does nothing to a new one she accepts.
    #[test]
    fn a_withdrawal_ends_a_recognition_and_an_old_resignation_ends_nothing_new() {
        let (_dir, db) = open();
        let (alice, bob, kim, rita) = (key(1), key(2), key(3), key(6));
        let (found, c) = gardeners(&alice, &bob, &rita);
        subscribed(&db, &found, &c);
        for v in [
            voucher(&alice, c, &kim, &[], 3),
            voucher(&bob, c, &kim, &[], 4),
        ] {
            receive(&db, &v).unwrap();
        }
        walk_all(&db, &c);
        let rec = recognize(&alice, c, &kim, day(5));
        for r in [&rec, &accept(&kim, c, &rec, day(6))] {
            receive(&db, r).unwrap();
        }
        assert_eq!(at(&db, &c, &kim, day(7)).level, Level::Writer);
        let w = leave(&kim, c, None, day(10));
        receive(&db, &w).unwrap();
        receive(&db, &rejoin(&kim, c, &w, day(12))).unwrap();
        assert_eq!(at(&db, &c, &kim, day(13)).level, Level::Reader);

        let again = recognize(&alice, c, &kim, day(14));
        for r in [
            &again,
            &accept(&kim, c, &again, day(15)),
            &resign(&kim, c, &rec, day(16)),
        ] {
            receive(&db, r).unwrap();
        }
        assert_eq!(at(&db, &c, &kim, day(17)).level, Level::Writer);
        same_as_rebuild(&db, &c, day(17));
    }

    /// A recognition names the vouchers that made its moderator a member
    /// when they signed, and counts by those alone. Alice's founding
    /// standing has ended when she recognizes Kim. Named on founding
    /// standing, it's refused: that evidence had run out. Named on Bob's and
    /// Kim's vouchers for her, it waits for them (late-arriving evidence is
    /// pending, never refused), is kept once they're here, grants nothing
    /// while they're walked, and then makes Kim a Writer from her
    /// acceptance, as a rebuild says.
    #[test]
    fn a_recognition_counts_once_the_basis_it_names_is_here_and_walked() {
        let (_dir, db) = open();
        let (alice, bob, kim, rita) = (key(1), key(2), key(3), key(6));
        let (found, c) = gardeners(&alice, &bob, &rita);
        subscribed(&db, &found, &c);
        let ends = standing::founding_until(&c, &alice.public(), T0);
        let later = ends + 4 * DAY_MS;
        let take = |obj: &SignedObject| db.receive_community(obj, None, later, |o| o.verify());
        let (ka, kb) = (
            voucher(&alice, c, &kim, &[], 20),
            voucher(&bob, c, &kim, &[], 21),
        );
        for v in [&ka, &kb] {
            take(v).unwrap();
        }
        walk_all(&db, &c);

        let stale = recognize(&alice, c, &kim, ends + 2 * DAY_MS);
        let err = take(&stale).unwrap_err();
        assert!(err.to_string().contains("no founding standing"), "{err:#}");

        let (va, vb) = (
            voucher(&bob, c, &alice, &[], 22),
            voucher(&kim, c, &alice, &[&ka, &kb], 25),
        );
        let basis = IssuerBasis::Vouchers {
            vouchers: vec![va.id(), vb.id()],
        };
        let rec = recognize_on(&alice, c, &kim, ends + 2 * DAY_MS, basis);
        let yes = accept(&kim, c, &rec, ends + 3 * DAY_MS);
        for r in [&rec, &yes] {
            assert!(
                matches!(take(r).unwrap(), Received::Waiting { .. }),
                "waits for what it names"
            );
        }
        take(&va).unwrap();
        assert_eq!(take(&vb).unwrap(), Received::Stored { woke: 2 });
        assert_eq!(at(&db, &c, &kim, later).level, Level::Reader);
        walk_all(&db, &c);
        assert_eq!(at(&db, &c, &kim, later).level, Level::Writer);
        same_as_rebuild(&db, &c, later);
    }

    /// Nothing a moderator signs later takes back a Writer they made. Alice,
    /// a founder, recognizes Kim on day 5, and Kim accepts. Alice then
    /// signs a membership withdrawal dated day 4, before the recognition:
    /// her own standing ends from then, and her node can't recognize anyone
    /// now, but Kim stays a Writer, on every node and after a rebuild.
    #[test]
    fn a_backdated_moderator_withdrawal_leaves_her_recognitions_standing() {
        let (_dir, db) = open();
        let (alice, bob, kim, rita, jimmy) = (key(1), key(2), key(3), key(6), key(4));
        let (found, c) = gardeners(&alice, &bob, &rita);
        subscribed(&db, &found, &c);
        for (who, from) in [(&kim, 2), (&jimmy, 2)] {
            receive(&db, &voucher(&alice, c, who, &[], from)).unwrap();
            receive(&db, &voucher(&bob, c, who, &[], from + 1)).unwrap();
        }
        walk_all(&db, &c);
        let rec = recognize(&alice, c, &kim, day(5));
        for r in [&rec, &accept(&kim, c, &rec, day(6))] {
            receive(&db, r).unwrap();
        }
        assert_eq!(at(&db, &c, &kim, day(8)).level, Level::Writer);

        receive(&db, &leave(&alice, c, None, day(4))).unwrap();
        let s = at(&db, &c, &alice, day(8));
        assert_eq!(s.status, Status::Withdrawn { since: day(4) });
        assert_eq!(at(&db, &c, &kim, day(8)).level, Level::Writer);
        same_as_rebuild(&db, &c, day(8));
        // Current authority is another matter: she can't recognize now.
        let err = db
            .check_recognize(&c, &alice.public(), &jimmy.public(), day(8))
            .unwrap_err();
        assert!(err.to_string().contains("lapsed"), "{err:#}");
    }

    /// Evidence that ran out before the recognition doesn't count, and
    /// evidence that runs out after it doesn't take it back. Alice's
    /// vouchers from days 0 and 1 make her a member until day 30. A
    /// recognition on day 31 naming them is refused; one on day 20 naming
    /// them still makes Kim a Writer on day 50, once Kim's own vouchers
    /// are renewed.
    #[test]
    fn expired_evidence_counts_for_nothing_and_later_expiry_takes_nothing_back() {
        let (_dir, db) = open();
        let (alice, bob, kim, rita, sam) = (key(1), key(2), key(3), key(6), key(7));
        // A recognition is judged by the basis it names: here Sam's and
        // Bob's vouchers for Alice, not her founding standing.
        let body = CommunityBody::FixtureFounding(FixtureFounding {
            name: "Orchard".into(),
            members: vec![sam.public(), bob.public(), alice.public()],
            founders: vec![alice.public()],
            writers: Vec::new(),
            restricted: vec![rita.public()],
            rules: String::new(),
        });
        let found = sign_at(&sam, None, body, T0);
        let c = CommunityId::of_founding(found.id());
        subscribed(&db, &found, &c);
        let now = day(50);
        let take = |obj: &SignedObject| db.receive_community(obj, None, now, |o| o.verify());
        let (va, vb) = (
            voucher(&sam, c, &alice, &[], 0),
            voucher(&bob, c, &alice, &[], 1),
        );
        let kims = [
            voucher(&sam, c, &kim, &[], 2),
            voucher(&bob, c, &kim, &[], 3),
            voucher(&sam, c, &kim, &[], 29),
            voucher(&bob, c, &kim, &[], 29),
        ];
        for v in [&va, &vb].into_iter().chain(&kims) {
            take(v).unwrap();
        }
        walk_all(&db, &c);
        let basis = || IssuerBasis::Vouchers {
            vouchers: vec![va.id(), vb.id()],
        };
        let err = take(&recognize_on(&alice, c, &kim, day(31), basis())).unwrap_err();
        assert!(err.to_string().contains("don't show a member"), "{err:#}");

        let rec = recognize_on(&alice, c, &kim, day(20), basis());
        for r in [&rec, &accept(&kim, c, &rec, day(21))] {
            take(r).unwrap();
        }
        assert_eq!(at(&db, &c, &kim, day(22)).level, Level::Writer);
        assert_eq!(at(&db, &c, &kim, day(50)).level, Level::Writer);
        same_as_rebuild(&db, &c, day(50));
    }

    /// The migration's backfill finds recognitions held before the table
    /// came, and the subject they make a Writer.
    #[test]
    fn recognitions_held_before_the_table_are_found() {
        let (_dir, db) = open();
        let (alice, bob, kim, rita) = (key(1), key(2), key(3), key(6));
        let (found, c) = gardeners(&alice, &bob, &rita);
        subscribed(&db, &found, &c);
        for v in [
            voucher(&alice, c, &kim, &[], 3),
            voucher(&bob, c, &kim, &[], 4),
        ] {
            receive(&db, &v).unwrap();
        }
        walk_all(&db, &c);
        let rec = recognize(&alice, c, &kim, day(5));
        for r in [&rec, &accept(&kim, c, &rec, day(6))] {
            receive(&db, r).unwrap();
        }
        assert_eq!(at(&db, &c, &kim, day(7)).level, Level::Writer);
        {
            let conn = db.conn();
            let tx = conn.unchecked_transaction().unwrap();
            tx.execute("DELETE FROM community_recognitions", [])
                .unwrap();
            refresh(&tx, &c, day(7)).unwrap();
            assert_eq!(read(&tx, &c, &kim.public()).unwrap().level, Level::Reader);
            backfill_recognitions(&tx).unwrap();
            tx.commit().unwrap();
        }
        assert_eq!(at(&db, &c, &kim, day(7)).level, Level::Writer);
    }
}
