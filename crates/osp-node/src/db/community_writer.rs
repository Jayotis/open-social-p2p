//! Writer, for the owner (ADR 0048 §5.4, part 5.4b): the suggestions list a
//! moderator's node keeps for its owner, the offers made to the owner, and
//! what the owner's own nominations, recognitions and answers need first.
//!
//! The records themselves are checked on intake like anyone's
//! (`db::community`); these read the same rules ahead, so the owner hears
//! why in plain words, and the node signs nothing that would be refused.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use anyhow::{Context, Result, bail, ensure};
use iroh::PublicKey;
use osp_proto::{
    Payload, SignedObject,
    community::{CommunityId, CommunityRecord},
    object::ObjectId,
    rpc::{WriterOffer, WriterSuggestion},
    standing::{DAY_MS, IssuerBasis, Level, Status},
    writer::{self, AnswerFacts, AnswerKind, NominationFacts, RecognitionFacts},
};
use rusqlite::{Transaction, params};

use super::{Db, community::nominations_by, community_standing, community_vouching};

pub(super) fn parsed(signed: &str) -> Result<CommunityRecord> {
    let obj: SignedObject = serde_json::from_str(signed).context("corrupt community record")?;
    let Payload::Community(record) = obj.stored_payload()? else {
        bail!("a stored community record isn't one");
    };
    Ok(record)
}

/// The rows of `sql`, each an ID and a signed record, read with `facts`.
fn read_facts<T>(
    tx: &Transaction,
    sql: &str,
    args: impl rusqlite::Params,
    facts: impl Fn(ObjectId, &CommunityRecord) -> Option<T>,
) -> Result<Vec<T>> {
    let rows: Vec<(String, String)> = tx
        .prepare(sql)?
        .query_map(args, |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (id, signed) in rows {
        if let Some(f) = facts(id.parse()?, &parsed(&signed)?) {
            out.push(f);
        }
    }
    Ok(out)
}

/// The recognitions held naming `subject`.
pub(super) fn recognitions_of(
    tx: &Transaction,
    community: &CommunityId,
    subject: &PublicKey,
) -> Result<Vec<RecognitionFacts>> {
    read_facts(
        tx,
        "SELECT r.id, r.signed FROM community_recognitions g
         JOIN community_records r ON r.id = g.id
         WHERE g.community = ?1 AND g.subject = ?2",
        params![community.to_string(), subject.to_string()],
        RecognitionFacts::of,
    )
}

/// `author`'s acceptances and resignations held.
pub(super) fn answers_by(
    tx: &Transaction,
    community: &CommunityId,
    author: &PublicKey,
) -> Result<Vec<AnswerFacts>> {
    read_facts(
        tx,
        "SELECT id, signed FROM community_records
         WHERE community = ?1 AND actor = ?2
           AND kind IN ('writer_acceptance', 'writer_resignation')",
        params![community.to_string(), author.to_string()],
        AnswerFacts::of,
    )
}

/// The recognitions of `subject` they haven't answered and can still accept
/// at `now`: open offers. Not one from before they last left: leaving ended
/// it, so accepting it would make them nothing.
fn open_offers(
    tx: &Transaction,
    community: &CommunityId,
    subject: &PublicKey,
    now: i64,
) -> Result<Vec<RecognitionFacts>> {
    let mut made = recognitions_of(tx, community, subject)?;
    made.retain(|r| r.published_ms <= now && now <= open_until(r));
    if made.is_empty() {
        return Ok(made);
    }
    let answered: BTreeSet<ObjectId> = answers_by(tx, community, subject)?
        .into_iter()
        .map(|a| a.recognition)
        .collect();
    let left = community_standing::last_left(tx, community, subject, now)?;
    made.retain(|r| !answered.contains(&r.id) && left.is_none_or(|left| r.published_ms > left));
    Ok(made)
}

/// The last moment `r` can be accepted.
fn open_until(r: &RecognitionFacts) -> i64 {
    r.published_ms + writer::ACCEPT_WITHIN_MS
}

/// `r` as its subject is shown it. Their node adds the moderator's name.
fn offer(r: &RecognitionFacts) -> WriterOffer {
    WriterOffer {
        recognition: r.id,
        moderator: r.moderator,
        moderator_name: None,
        published_ms: r.published_ms,
        open_until_ms: open_until(r),
    }
}

/// Whether `s` lets its holder act as a member: a member now, whatever
/// level.
fn is_member(s: &osp_proto::standing::Standing) -> bool {
    matches!(s.status, Status::Member { .. })
}

/// The owner's standing in `community` at `now`, the table brought up to
/// then first.
pub(super) fn owner_standing(
    tx: &Transaction,
    community: &CommunityId,
    owner: &PublicKey,
    now: i64,
) -> Result<osp_proto::standing::Standing> {
    community_standing::refresh(tx, community, now)?;
    community_standing::read(tx, community, owner)
}

impl Db {
    /// Where `owner` stands in `community` at `now`.
    pub(crate) fn owner_standing_now(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        now: i64,
    ) -> Result<osp_proto::standing::Standing> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let standing = owner_standing(&tx, community, owner, now)?;
        tx.commit()?;
        Ok(standing)
    }

    /// Before the owner nominates `subject`: a member now.
    pub(crate) fn check_nominate(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        subject: &PublicKey,
        now: i64,
    ) -> Result<()> {
        ensure!(subject != owner, "you can't nominate yourself");
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let me = owner_standing(&tx, community, owner, now)?;
        let live: Vec<PublicKey> = nominations_by(&tx, community, owner)?
            .iter()
            .filter(|n| n.live_at(now))
            .map(|n| n.subject)
            .collect();
        tx.commit()?;
        ensure!(
            is_member(&me),
            "only a member can nominate someone, and you aren't one there now"
        );
        // As whoever takes it would refuse it, and in the owner's terms.
        ensure!(
            !live.contains(subject),
            "you've suggested them there already: that counts for 30 days"
        );
        ensure!(
            live.len() < writer::MAX_LIVE_NOMINATIONS,
            "you have {} suggestions there already, as many as count at once. Each counts for 30 \
             days",
            live.len()
        );
        Ok(())
    }

    /// Whom `owner` has suggested as a Writer in `community` and may not
    /// again yet. None if they can't suggest anybody: they aren't a member
    /// there now.
    pub(crate) fn suggested_by(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        now: i64,
    ) -> Result<Option<BTreeSet<PublicKey>>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let me = owner_standing(&tx, community, owner, now)?;
        let theirs = nominations_by(&tx, community, owner)?;
        tx.commit()?;
        Ok(is_member(&me).then(|| {
            theirs
                .iter()
                .filter(|n| n.live_at(now))
                .map(|n| n.subject)
                .collect()
        }))
    }

    /// Whether `who` is a Reader of `community`, and no more, by the records
    /// here: somebody who can be made a Writer.
    pub(crate) fn is_reader(&self, community: &CommunityId, who: &PublicKey) -> Result<bool> {
        Ok(community_standing::read(&self.conn(), community, who)?.level == Level::Reader)
    }

    /// Before the owner recognizes `subject` as a Writer: a founder with
    /// standing now (moderators by revision come with 7.4), and `subject`
    /// a Reader who isn't a Writer already, with no offer of the owner's
    /// still open. Returns the member basis the recognition names: the
    /// owner's standing now, as their vouchers would name it.
    pub(crate) fn check_recognize(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        subject: &PublicKey,
        now: i64,
    ) -> Result<IssuerBasis> {
        ensure!(subject != owner, "you can't recognize yourself");
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let me = owner_standing(&tx, community, owner, now)?;
        ensure!(
            community_standing::is_founder_by_record(&tx, community, owner)?,
            "only a founder can recognize a Writer there for now"
        );
        ensure!(
            writer::moderator_counts(&me),
            "your membership there has lapsed: you can recognize a Writer again once it's back"
        );
        let them = community_standing::read(&tx, community, subject)?;
        ensure!(
            them.level != Level::Visitor,
            "{} isn't a Reader there",
            subject.fmt_short()
        );
        ensure!(
            them.level == Level::Reader,
            "{} is already a Writer there",
            subject.fmt_short()
        );
        ensure!(
            open_offers(&tx, community, subject, now)?
                .iter()
                .all(|r| r.moderator != *owner),
            "you've already offered {} Writer there: they have 14 days to accept",
            subject.fmt_short()
        );
        let basis = community_vouching::owner_basis(&tx, community, owner, now)?.context(
            "the vouchers that make you a member there aren't all checked on this node yet",
        )?;
        tx.commit()?;
        Ok(basis)
    }

    /// Writer offers to `owner` in `community` they haven't answered and
    /// can still accept, the newest first.
    pub(crate) fn writer_offers(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        now: i64,
    ) -> Result<Vec<WriterOffer>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let mut offers: Vec<WriterOffer> = open_offers(&tx, community, owner, now)?
            .iter()
            .map(offer)
            .collect();
        offers.sort_by_key(|o| (std::cmp::Reverse(o.published_ms), o.recognition));
        Ok(offers)
    }

    /// The offer `recognition` made `owner` in `community`, for their
    /// Activity, and whether they accepted it (ADR 0048 §5.7). None once it
    /// ran out, if there's nothing in it for them (they're a Writer by
    /// another), or if it isn't held here any more.
    pub(crate) fn writer_offer_told(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        recognition: &ObjectId,
        now: i64,
    ) -> Result<Option<(WriterOffer, bool)>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let made = recognitions_of(&tx, community, owner)?;
        let Some(made) = made.iter().find(|r| r.id == *recognition) else {
            return Ok(None);
        };
        let accepted = answers_by(&tx, community, owner)?
            .iter()
            .any(|a| a.recognition == made.id && a.kind == AnswerKind::Acceptance);
        let open = accepted
            || (community_standing::read(&tx, community, owner)?.level <= Level::Reader
                && open_offers(&tx, community, owner, now)?
                    .iter()
                    .any(|r| r.id == made.id));
        Ok(open.then(|| (offer(made), accepted)))
    }

    /// What a moderator's Activity says of `subject`, suggested as a Writer
    /// in `community`: whether a moderator has recognized them, so nothing's
    /// left to do (ADR 0048 §5.7). None if `owner` holds no office there, or
    /// they aren't a member any more. It reads their standing as last
    /// brought up to date, and not every nomination.
    pub(crate) fn writer_suggested_told(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        subject: &PublicKey,
        now: i64,
    ) -> Result<Option<bool>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        if community_standing::read(&tx, community, owner)?
            .office
            .is_none()
        {
            return Ok(None);
        }
        let them = community_standing::read(&tx, community, subject)?;
        Ok(match them.status {
            Status::Member { .. } => Some(
                them.level != Level::Reader
                    || !open_offers(&tx, community, subject, now)?.is_empty(),
            ),
            // Their own records are still being checked here.
            Status::Pending => Some(false),
            Status::Lapsed { .. }
            | Status::Withdrawn { .. }
            | Status::Restricted
            | Status::Never => None,
        })
    }

    /// Before the owner accepts `recognition`: an offer to them, held here,
    /// unanswered and still open at `now`.
    pub(crate) fn check_accept(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        recognition: &ObjectId,
        now: i64,
    ) -> Result<()> {
        let offers = self.writer_offers(community, owner, now)?;
        ensure!(
            offers.iter().any(|o| o.recognition == *recognition),
            "there's no open Writer offer to you with that ID: it may have been answered, \
             run out after 14 days, ended when you left, or not reached this node"
        );
        Ok(())
    }

    /// The recognitions the owner accepted and hasn't resigned, to resign.
    pub(crate) fn writer_to_resign(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
    ) -> Result<Vec<ObjectId>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let answers = answers_by(&tx, community, owner)?;
        let with = |kind: AnswerKind| -> BTreeSet<ObjectId> {
            answers
                .iter()
                .filter(|a| a.kind == kind)
                .map(|a| a.recognition)
                .collect()
        };
        let resigned = with(AnswerKind::Resignation);
        Ok(with(AnswerKind::Acceptance)
            .into_iter()
            .filter(|r| !resigned.contains(r))
            .collect())
    }

    /// The suggestions list for a moderator's node (ADR 0048 §5.4): Readers
    /// with live nominations, each nominator a member when they nominated,
    /// ordered by how many distinct ones; then Readers whose nodes have
    /// served this one in the last 30 days. Only Readers who aren't Writers
    /// already, and never the owner. One a moderator has made an offer they
    /// can still accept says until when. For the owner to look at, on this
    /// node: nothing here is sent.
    pub(crate) fn writer_suggestions(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        now: i64,
    ) -> Result<Vec<WriterSuggestion>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let me = owner_standing(&tx, community, owner, now)?;
        ensure!(
            me.office.is_some(),
            "only a moderator sees who might be recognized as a Writer"
        );
        let nominations = read_facts(
            &tx,
            "SELECT id, signed FROM community_records
             WHERE community = ?1 AND kind = 'nomination'",
            params![community.to_string()],
            NominationFacts::of,
        )?;
        let at = community_standing::StandingAt::load(&tx, community)?;
        let mut nominators: BTreeMap<PublicKey, BTreeSet<PublicKey>> = BTreeMap::new();
        let mut member_then: HashMap<(PublicKey, i64), bool> = HashMap::new();
        for n in nominations.iter().filter(|n| n.live_at(now)) {
            let counted = match member_then.get(&(n.nominator, n.published_ms)) {
                Some(c) => *c,
                None => {
                    let c = is_member(&at.of(&tx, &n.nominator, n.published_ms)?);
                    member_then.insert((n.nominator, n.published_ms), c);
                    c
                }
            };
            if counted {
                nominators.entry(n.subject).or_default().insert(n.nominator);
            }
        }
        let served: BTreeSet<PublicKey> = tx
            .prepare(
                "SELECT DISTINCT subject FROM community_work_days
                 WHERE community = ?1 AND day > ?2",
            )?
            .query_map(
                params![community.to_string(), now.div_euclid(DAY_MS) - 30],
                |r| r.get::<_, String>(0),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .map(|s| s.parse())
            .collect::<Result<_, _>>()?;
        let mut out = Vec::new();
        for subject in nominators
            .keys()
            .chain(served.iter())
            .collect::<BTreeSet<_>>()
        {
            if subject == owner {
                continue;
            }
            let s = community_standing::read(&tx, community, subject)?;
            if s.level != Level::Reader {
                continue;
            }
            out.push(WriterSuggestion {
                subject: *subject,
                nominators: nominators.get(subject).map_or(0, |n| n.len() as u32),
                served_here: served.contains(subject),
                name: None,
                offered_until_ms: open_offers(&tx, community, subject, now)?
                    .iter()
                    .map(open_until)
                    .max(),
            });
        }
        tx.commit()?;
        out.sort_by(|a, b| {
            b.nominators
                .cmp(&a.nominators)
                .then(b.served_here.cmp(&a.served_here))
                .then(a.subject.cmp(&b.subject))
        });
        Ok(out)
    }
}

#[cfg(all(test, feature = "community-fixtures"))]
mod tests {
    use iroh::SecretKey;
    use osp_proto::{
        community::{CommunityBody, FixtureFounding},
        writer::Nomination,
    };

    use super::*;
    use crate::db::community_walk::tests::{T0, key, open, sign_at, subscribed, voucher, walk_all};

    fn day(d: i64) -> i64 {
        T0 + d * DAY_MS
    }

    /// Alice, a founder, reads her suggestions on day 26. Lee is nominated
    /// by Bob and Kim, Sam by Jimmy; Pat, a member only from day 21,
    /// nominated Rob on day 10, which doesn't count, but Rob's node served
    /// Alice's. Kim, a founding member nobody nominated, isn't listed, nor
    /// is Alice. Kim, no moderator, gets no list.
    #[test]
    fn suggestions_are_readers_by_distinct_nominators_then_those_who_served() {
        let (_dir, db) = open();
        let [alice, bob, kim, jimmy, lee, sam, pat, rob] = [1, 2, 3, 4, 5, 6, 7, 8].map(key);
        let found = sign_at(
            &alice,
            None,
            CommunityBody::FixtureFounding(FixtureFounding {
                name: "Gardeners".into(),
                members: [&alice, &bob, &kim, &jimmy].map(|k| k.public()).to_vec(),
                rules: String::new(),
                founders: vec![alice.public()],
                writers: Vec::new(),
                restricted: Vec::new(),
            }),
            T0,
        );
        let c = CommunityId::of_founding(found.id());
        subscribed(&db, &found, &c);
        let now = day(26);
        let take = |obj: &SignedObject| {
            db.receive_community(obj, None, now, |o| o.verify())
                .unwrap()
        };
        for (who, from) in [(&lee, 3), (&sam, 3), (&rob, 3), (&pat, 20)] {
            take(&voucher(&alice, c, who, &[], from));
            take(&voucher(&bob, c, who, &[], from + 1));
        }
        walk_all(&db, &c);
        let nominate = |by: &SecretKey, who: &SecretKey, d| {
            let body = CommunityBody::Nomination(Nomination {
                subject: who.public(),
            });
            take(&sign_at(by, Some(c), body, day(d)));
        };
        nominate(&bob, &lee, 5);
        nominate(&kim, &lee, 6);
        nominate(&jimmy, &sam, 5);
        nominate(&jimmy, &alice, 5);
        nominate(&pat, &rob, 10);
        db.note_work_day(&c, &rob.public(), day(25)).unwrap();

        let list = db.writer_suggestions(&c, &alice.public(), now).unwrap();
        let want = [(&lee, 2, false), (&sam, 1, false), (&rob, 0, true)].map(
            |(k, nominators, served_here)| WriterSuggestion {
                subject: k.public(),
                nominators,
                served_here,
                name: None,
                offered_until_ms: None,
            },
        );
        assert_eq!(list, want);

        let err = db.writer_suggestions(&c, &kim.public(), now).unwrap_err();
        assert!(err.to_string().contains("only a moderator"), "{err:#}");
    }
}
