//! Whose standing is behind a record, and so whether carrying it is work
//! (ADR 0048, 5.1b; ADR 0049, 6.0i).
//!
//! **The rule.** Carrying a record of a community to a node that lacked it
//! is work there once that node has established that a recognized member's
//! standing is behind it: that whoever signed it was one at its date. Keys
//! are free. If a record that only free keys are behind were work, anyone
//! could make work out of nothing. That it answers a member's record, or
//! takes it back, doesn't put that member behind it. A placement is the one
//! kind that others answer for, its sponsor and its witnesses.
//!
//! [`rule`] says for each kind what this node reads that from: the checks it
//! makes of the record anyway, and what it holds. It's the only place that
//! says so, and a new kind of record doesn't compile until it has its line
//! there. Three things can come of it:
//!
//! - **It's established as the record is stored.** That's so for most: a
//!   member's reply, say, or a placement taken on its author's authority.
//! - **It's established later.** A voucher is stored first and walked in a
//!   round (`community_walk`). A receipt, a sponsorship and a Writer
//!   recognition name vouchers for their signer, and those may not be walked
//!   yet. Each is work once that shows a member.
//! - **It's never work.** No member's standing is behind it, or nothing here
//!   shows one as it's stored. Nothing looks at that again, so it can miss a
//!   day's work and never credits one wrongly.
//!
//! **What fails later.** A node passes a voucher or a receipt on once it has
//! found it valid, and not before (`SERVABLE`). So one that fails here is
//! held against the peer that sent it, and nothing that came with it counts.
//! (Two nodes can differ over one honestly: where a member signed two
//! vouchers for somebody in one period, each keeps the lower ID it has seen.)
//! A sponsorship or a recognition is passed on whatever is known of it, and
//! says nothing against anybody.
//!
//! What's work only later is followed by the answer it came in
//! (`community_answers`).

use std::borrow::Cow;

use anyhow::{Context, Result, bail};
use osp_proto::{
    ObjectId, Payload, SignedObject,
    community::{CommunityBody, CommunityId, CommunityRecord},
    placement::ReceiptFacts,
    sponsorship::SponsorshipFacts,
    standing::BasisCheck,
    writer::RecognitionFacts,
};
use rusqlite::{OptionalExtension, Transaction, params};

use super::{
    Db, community_placements, community_sponsorship, community_vouching, community_writer::parsed,
};
use crate::standing_events::StandingEvent;

/// What this node knows of whose standing is behind a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Behind {
    /// A recognized member's: carrying it is work.
    Member,
    /// That isn't known yet: it's a voucher that isn't walked, or it names
    /// some. With what isn't decided of those it names: one of them has to
    /// be before this is.
    Unknown(Vec<ObjectId>),
    /// Nobody's, as far as this node can tell: carrying it is never work.
    Nobody,
    /// The record fails the check that was still to come.
    Refused(String),
}

/// When this node knows it of a record of some kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Known {
    /// Before it's stored: by its kind, or it was judged to be let in.
    Already,
    /// As it's stored, by what's here then.
    AsStored,
    /// Once a round has walked it: a voucher.
    OnceWalked,
    /// Once the vouchers it names are walked, and its peer had to know it: a
    /// receipt.
    OnceThoseAreWalked,
    /// The same, and its peer needn't have: a sponsorship, a recognition.
    /// What came with it doesn't depend on it.
    Apart,
}

/// What shows whose standing is behind a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// That it's here: it's the community itself. Only the tests' kinds, until
    /// a community has a founding record of its own (stage 7).
    #[cfg_attr(not(feature = "community-fixtures"), allow(dead_code))]
    Here,
    /// The standing it was judged to stand on before it was stored.
    Judged,
    /// Its walk.
    Walk,
    /// The basis it names for its signer. `checked`: a node passes it on
    /// only once that holds (`SERVABLE`).
    Basis { checked: bool },
    /// Its signer's own standing at its date: founding standing, or the
    /// valid vouchers for them that are here.
    Signer,
    /// The same, for the delete of this one, which has to be work itself.
    Deletes(ObjectId),
    /// This node's own check of a placement: it shows it on its author's or
    /// its sponsor's authority, or two receipts confirmed it.
    Placed,
    /// Nothing. It's never work.
    Nothing,
}

/// What shows whose standing is behind `record`, by its kind. A line for
/// each, and no other way out: who adds a kind decides here.
fn rule(record: &CommunityRecord) -> Rule {
    match &record.body {
        CommunityBody::MembershipVoucher(_) => Rule::Walk,
        CommunityBody::Receipt(_) => Rule::Basis { checked: true },
        CommunityBody::Sponsorship(_) | CommunityBody::WriterRecognition(_) => {
            Rule::Basis { checked: false }
        }
        CommunityBody::Reply(_) => Rule::Judged,
        CommunityBody::Placement(_) => Rule::Placed,
        // None of these names what shows its signer a member. Anyone may sign
        // that they leave, or take back what a sponsor let them place.
        // Someone whose vouchers aren't walked yet may nominate, and a
        // founder keeps the office when their standing ends.
        CommunityBody::Nomination(_)
        | CommunityBody::MembershipWithdrawal(_)
        | CommunityBody::MembershipReactivation(_)
        | CommunityBody::PlacementWithdrawal(_)
        | CommunityBody::SponsorshipWithdrawal(_)
        | CommunityBody::WriterAcceptance(_)
        | CommunityBody::WriterResignation(_)
        | CommunityBody::ThreadClosure(_)
        | CommunityBody::ThreadReopening(_) => Rule::Signer,
        CommunityBody::Delete(d) => Rule::Deletes(d.object),
        // Anyone may declare, and nobody serves the end of a subscription.
        CommunityBody::Participation(_) | CommunityBody::Withdrawal(_) => Rule::Nothing,
        // No node takes these yet (ADR 0050, part 7.1b). What they rest on
        // is for that part to say.
        CommunityBody::Proposal(_)
        | CommunityBody::Approval(_)
        | CommunityBody::Acceptance(_)
        | CommunityBody::WithdrawalOfConsent(_)
        | CommunityBody::Resignation(_)
        | CommunityBody::Revision(_) => Rule::Nothing,
        // In tests alone. A remark stands in for a member's reply.
        #[cfg(feature = "community-fixtures")]
        CommunityBody::FixtureFounding(_)
        | CommunityBody::FixtureNote(_)
        | CommunityBody::FixtureRemark(_) => Rule::Here,
    }
}

/// When this node knows whose standing is behind `obj`.
pub(crate) fn known(obj: &SignedObject) -> Known {
    let Ok(Payload::Community(record)) = obj.stored_payload() else {
        return Known::Already;
    };
    match rule(&record) {
        Rule::Here | Rule::Judged | Rule::Nothing => Known::Already,
        Rule::Signer | Rule::Deletes(_) | Rule::Placed => Known::AsStored,
        Rule::Walk => Known::OnceWalked,
        Rule::Basis { checked: true } => Known::OnceThoseAreWalked,
        Rule::Basis { checked: false } => Known::Apart,
    }
}

fn member_if(shown: bool) -> Behind {
    if shown {
        Behind::Member
    } else {
        Behind::Nobody
    }
}

/// The stored record `id` and its community, if it's here.
fn held(tx: &Transaction, id: &ObjectId) -> Result<Option<(CommunityId, CommunityRecord)>> {
    let row: Option<(String, String)> = tx
        .prepare_cached("SELECT community, signed FROM community_records WHERE id = ?1")?
        .query_row(params![id.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    row.map(|(community, signed)| Ok((community.parse()?, parsed(&signed)?)))
        .transpose()
}

/// What `sql` says of the record `id`, or no.
fn says(tx: &Transaction, id: &ObjectId, sql: &str) -> Result<bool> {
    let says = tx
        .prepare_cached(sql)?
        .query_row(params![id.to_string()], |r| r.get(0))
        .optional()?;
    Ok(says.unwrap_or(false))
}

/// Whether the basis that `record` names shows its signer a member, by the
/// check its kind is let in by.
fn basis(
    tx: &Transaction,
    community: &CommunityId,
    id: &ObjectId,
    record: &CommunityRecord,
) -> Result<BasisCheck> {
    if let Some(receipt) = ReceiptFacts::of(*id, record) {
        community_placements::receipt_basis(tx, community, &receipt)
    } else if let Some(sponsorship) = SponsorshipFacts::of(*id, record) {
        community_sponsorship::check(tx, community, &sponsorship)
    } else if let Some(recognition) = RecognitionFacts::of(*id, record) {
        community_sponsorship::recognition_counts(tx, community, &recognition)
    } else {
        bail!("nothing here checks the basis of a {}", record.body.kind())
    }
}

/// Whose standing is behind `record`, stored in `community` as `id`.
fn behind(
    tx: &Transaction,
    community: &CommunityId,
    id: &ObjectId,
    record: &CommunityRecord,
) -> Result<Behind> {
    Ok(match rule(record) {
        Rule::Here => Behind::Member,
        Rule::Nothing => Behind::Nobody,
        Rule::Judged => {
            let member = "SELECT standing = 'member' FROM community_replies WHERE id = ?1";
            member_if(says(tx, id, member)?)
        }
        Rule::Placed => {
            let placed = "SELECT shown OR confirmed FROM community_placements WHERE id = ?1";
            // Its sponsor answers for the post, and not for how often its
            // author places it.
            member_if(
                says(tx, id, placed)?
                    && (signed_by_member(tx, community, record)? || !says(tx, id, PLACED_BESIDE)?),
            )
        }
        Rule::Walk => walked(tx, id)?.unwrap_or(Behind::Unknown(Vec::new())),
        // It stays that, though a voucher it names gives way since. It's
        // passed on as such.
        Rule::Basis { checked: true } if says(tx, id, COUNTED)? => Behind::Member,
        Rule::Basis { .. } => match basis(tx, community, id, record)? {
            BasisCheck::Holds => Behind::Member,
            BasisCheck::Unknown { undecided } => Behind::Unknown(undecided),
            BasisCheck::Fails(why) => Behind::Refused(why),
        },
        Rule::Signer => member_if(signed_by_member(tx, community, record)?),
        Rule::Deletes(of) => {
            // One of a newcomer's reply is no work whoever they are now, and
            // nor is one that somebody else carried to a post's placement,
            // with a key they made for that (ADR 0049, 6.0g and 6.0i). One
            // that comes before its record says nothing of that.
            let of_work = match held(tx, &of)? {
                Some((_, its)) if its.actor != record.actor => false,
                Some((_, its)) => behind(tx, community, &of, &its)? == Behind::Member,
                None => true,
            };
            member_if(of_work && signed_by_member(tx, community, record)?)
        }
    })
}

/// Whether this node has found the receipt to count.
const COUNTED: &str = "SELECT counts FROM community_receipts WHERE id = ?1";

/// Whether another placement of the same post is here, shown or not.
const PLACED_BESIDE: &str = "SELECT EXISTS (
    SELECT 1 FROM community_placements o
    WHERE o.community = p.community AND o.thread = p.thread AND o.id <> p.id)
    FROM community_placements p WHERE p.id = ?1";

/// Whether the signer of `record` was a recognized member at its date,
/// whatever they signed about leaving: that ends what they hold, not what
/// they were.
fn signed_by_member(
    tx: &Transaction,
    community: &CommunityId,
    record: &CommunityRecord,
) -> Result<bool> {
    let at = osp_proto::parse_rfc3339_ms(&record.published)
        .context("a stored record's date can't be read")?;
    let then = community_vouching::owner_basis(tx, community, &record.actor, at)?;
    Ok(then.is_some())
}

/// What a round's walk made of `id`, if it's a voucher that's known here.
/// One that gave its period to a lower ID isn't decided, and never will be.
fn walked(tx: &Transaction, id: &ObjectId) -> Result<Option<Behind>> {
    let row: Option<(String, Option<String>)> = tx
        .prepare_cached("SELECT verdict, reason FROM community_walk WHERE id = ?1")?
        .query_row(params![id.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    Ok(row.map(|(verdict, reason)| match verdict.as_str() {
        "valid" => Behind::Member,
        "refused" => Behind::Refused(reason.unwrap_or_default()),
        _ => Behind::Unknown(Vec::new()),
    }))
}

impl Db {
    /// Whose standing is behind `obj`, which was just stored, as far as
    /// `community` goes: one of another community is no work in this one,
    /// whoever signed it.
    pub(crate) fn behind_stored(
        &self,
        community: &CommunityId,
        obj: &SignedObject,
    ) -> Result<Behind> {
        let id = obj.id();
        match obj.stored_payload()? {
            Payload::Community(record) if record.community_of(id) == *community => {
                let conn = self.conn();
                behind(&conn.unchecked_transaction()?, community, &id, &record)
            }
            _ => Ok(Behind::Nobody),
        }
    }

    /// Whose standing is behind the record `id`, by what this node holds
    /// now. None if it isn't here. A voucher's walk is known also once the
    /// voucher has gone.
    pub(crate) fn standing_behind(&self, id: &ObjectId) -> Result<Option<Behind>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        if let Some(walked) = walked(&tx, id)? {
            return Ok(Some(walked));
        }
        let held = held(&tx, id)?;
        held.map(|(community, record)| behind(&tx, &community, id, &record))
            .transpose()
    }

    /// Whether carrying the stored record `id` is work.
    #[cfg(test)]
    pub(crate) fn community_work_to_carry(&self, id: &ObjectId) -> Result<bool> {
        Ok(self.standing_behind(id)? == Some(Behind::Member))
    }

    /// Logs what was found of the record `id` in `community` at `now`, once
    /// it's decided. None if the record went before it was.
    pub(crate) fn log_behind(
        &self,
        community: &CommunityId,
        id: &ObjectId,
        found: Option<&Behind>,
        now: i64,
    ) {
        let (found, why) = match found {
            Some(Behind::Unknown(_)) => return,
            Some(Behind::Member) => ("valid", None),
            Some(Behind::Nobody) => ("nobody", None),
            Some(Behind::Refused(why)) => ("refused", Some(why.clone())),
            None => ("gone", None),
        };
        self.standing_log().push(|| StandingEvent::Behind {
            community: *community,
            id: *id,
            found: Cow::Borrowed(found),
            why,
            at_ms: now,
        });
    }
}

#[cfg(all(test, feature = "community-fixtures"))]
mod tests {
    use iroh::SecretKey;
    use osp_proto::{
        closing::{ThreadClosure, ThreadReopening},
        community::{
            CommunityDelete, FixtureFounding, FixtureNote, FixtureRemark, Participation, ThreadId,
            thread_id,
        },
        placement::{Authority, PlacementWithdrawal},
        reply::{Reply, ReplyText, SALT_BYTES},
        sponsorship::{Sponsorship, SponsorshipWithdrawal, WriterBasis},
        standing::{DAY_MS, IssuerBasis, MembershipReactivation, MembershipWithdrawal, WALK_BATCH},
        types::Delete,
        writer::{
            ModeratorBasis, Nomination, WriterAcceptance, WriterRecognition, WriterResignation,
        },
    };

    use super::*;
    use crate::{
        community::Received,
        community_answers::GetAnswer,
        db::{
            community::Came,
            community_placements::tests::{
                HOUR, World, at, held, node, place, post, receipt_on, world, writer,
            },
            community_walk::tests::{key, none, on, open, sign_at, subscribed, voucher, work_of},
        },
    };

    const MINUTE: i64 = 60 * 1000;
    const VERIFY: fn(&SignedObject) -> Result<Payload> = SignedObject::verify;

    /// A record, with the post or the text that comes beside it.
    #[derive(Clone)]
    struct Sent(SignedObject, Option<Came>);

    impl From<SignedObject> for Sent {
        fn from(obj: SignedObject) -> Self {
            Sent(obj, None)
        }
    }

    fn take(db: &Db, sent: &Sent, from: Option<iroh::EndpointId>, now: i64) -> Result<Received> {
        let Sent(obj, beside) = sent;
        let taken = db.receive_admitted_with(obj, beside.as_ref(), from, now, VERIFY, None);
        taken.map(|admitted| admitted.received)
    }

    /// `sent` comes to `db` in one answer of `peer`'s at `now`, as a pull
    /// takes it in: whether each was stored.
    fn serves(db: &Db, c: &CommunityId, peer: &SecretKey, sent: &[&Sent], now: i64) -> Vec<bool> {
        serves_while(db, c, peer, sent, now, || {})
    }

    /// The same, with `meanwhile` as the store is about to look at each.
    fn serves_while(
        db: &Db,
        c: &CommunityId,
        peer: &SecretKey,
        sent: &[&Sent],
        now: i64,
        meanwhile: impl Fn(),
    ) -> Vec<bool> {
        let peer = peer.public();
        let answer = GetAnswer::new(*c, peer, now);
        let mut stored = Vec::new();
        for sent in sent {
            let obj = &sent.0;
            let look = || {
                meanwhile();
                take(db, sent, Some(peer), now)
            };
            let came = db.look_for(&answer, obj.id(), known(obj), look);
            stored.push(matches!(came, Ok(Received::Stored { .. })));
            if stored[stored.len() - 1] {
                db.carried(&answer, obj, now, || Ok(100)).unwrap();
            }
        }
        drop(answer);
        db.credit_what_was_decided(now).unwrap();
        stored
    }

    /// A round at `now`, once its pulls are over.
    fn round(db: &Db, c: &CommunityId, now: i64) {
        db.walk_vouchers(c, WALK_BATCH, now).unwrap();
        db.retry_unproved(c, now, VERIFY).unwrap();
        db.placements_round(c, now).unwrap();
        db.credit_what_was_decided(now).unwrap();
    }

    fn day_of(at: i64) -> i64 {
        at.div_euclid(DAY_MS)
    }

    fn note(by: &SecretKey, c: CommunityId, text: &str) -> Sent {
        let body = CommunityBody::FixtureNote(FixtureNote {
            content: text.into(),
            media: Vec::new(),
        });
        sign_at(by, Some(c), body, at(2)).into()
    }

    /// The kinds that name vouchers for their signer.
    #[derive(Debug, Clone, Copy)]
    enum Naming {
        Receipt,
        Sponsorship,
        Recognition,
    }

    const NAMING: [Naming; 3] = [Naming::Receipt, Naming::Sponsorship, Naming::Recognition];

    impl Naming {
        /// Who may sign one: anyone a receipt, Bob, a Writer, a sponsorship,
        /// and Alice, a founder, a recognition.
        fn signer<'w>(self, w: &'w World, anyone: &'w SecretKey) -> &'w SecretKey {
            match self {
                Naming::Receipt => anyone,
                Naming::Sponsorship => &w.bob,
                Naming::Recognition => &w.alice,
            }
        }

        /// One by its signer that names `vouchers`: a receipt for `placed`,
        /// or something for or of Jimmy.
        fn by(
            self,
            w: &World,
            anyone: &SecretKey,
            placed: &Sent,
            vouchers: &[&SignedObject],
            at: i64,
        ) -> Sent {
            let basis = IssuerBasis::Vouchers {
                vouchers: vouchers.iter().map(|v| v.id()).collect(),
            };
            let signer = self.signer(w, anyone);
            match self {
                Naming::Receipt => receipt_on(signer, w.c, &placed.0, basis, at),
                Naming::Sponsorship => sponsors(signer, w, &w.jimmy, basis, at),
                Naming::Recognition => recognizes(signer, w, &w.jimmy, basis, at),
            }
            .into()
        }
    }

    fn sponsors(
        by: &SecretKey,
        w: &World,
        author: &SecretKey,
        member_basis: IssuerBasis,
        t: i64,
    ) -> SignedObject {
        let body = CommunityBody::Sponsorship(Sponsorship {
            post: post(author, "Mine", at(3)).id(),
            author: author.public(),
            writer_basis: WriterBasis::Founding,
            member_basis,
        });
        sign_at(by, Some(w.c), body, t)
    }

    fn recognizes(
        by: &SecretKey,
        w: &World,
        subject: &SecretKey,
        member_basis: IssuerBasis,
        t: i64,
    ) -> SignedObject {
        let body = CommunityBody::WriterRecognition(WriterRecognition {
            subject: subject.public(),
            moderator_basis: ModeratorBasis::Founding,
            member_basis,
        });
        sign_at(by, Some(w.c), body, t)
    }

    /// Bob's placement of his post at `t`, with the post.
    fn placed(w: &World, t: i64) -> Sent {
        let tomatoes = post(&w.bob, "Tomatoes", t);
        let obj = place(&w.bob, w.c, &tomatoes, writer(), None, t);
        Sent(obj, Some(Came::Post(tomatoes)))
    }

    /// What `by` declares, and says under the post of `placed` at `t`,
    /// standing on `basis`.
    fn says(
        w: &World,
        by: &SecretKey,
        placed: &Sent,
        basis: Option<IssuerBasis>,
        t: i64,
    ) -> [Sent; 2] {
        let Some(Came::Post(post)) = &placed.1 else {
            unreachable!()
        };
        let declared = CommunityBody::Participation(Participation {});
        let declared = sign_at(by, Some(w.c), declared, at(1));
        let text = ReplyText::new([7; SALT_BYTES], "🌱");
        let body = CommunityBody::Reply(Reply {
            thread: thread_id(&w.c, &post.id()),
            parent: None,
            declaration: declared.id(),
            basis,
            text: text.hash().unwrap(),
            profile: false,
        });
        let said = sign_at(by, Some(w.c), body, t);
        [declared.into(), Sent(said, Some(Came::Text(text)))]
    }

    /// A receipt, a sponsorship and a recognition are each work once the
    /// vouchers they name show their signer a member (5.1b): of the peer that
    /// served it and the day it came on, whoever brings what the walk lacked,
    /// and once.
    ///
    /// One of the two that Faye's node's names is Lee's, whose own two aren't
    /// here. They come from Ivy's node after midnight. Hal's node sends the
    /// record as well, before it's decided, and it's no work of that node's.
    /// What came with a receipt waits as long as that does. Nothing waits for
    /// the others.
    #[test]
    fn what_names_vouchers_is_work_of_the_peer_and_the_day_it_came_from_and_on() {
        for what in NAMING {
            let w = world();
            let [zoe, lee] = [50, 51].map(key);
            let [faye, gail, hal, ivy] = [61, 62, 63, 64].map(key);
            let (_dir, db) = node(&w);
            let midnight = (day_of(at(9)) + 1) * DAY_MS;
            let (before, after) = (midnight - 10 * MINUTE, midnight + 10 * MINUTE);
            let day = day_of(before);
            let placed = placed(&w, before - HOUR);
            take(&db, &placed, None, before).unwrap();

            let signer = what.signer(&w, &zoe);
            let lees = [&w.alice, &w.bob].map(|by| voucher(by, w.c, &lee, &[], 2));
            let kims = voucher(&w.kim, w.c, signer, &[], 3);
            let second = voucher(&lee, w.c, signer, &[&lees[0], &lees[1]], 4);
            let record = what.by(&w, &zoe, &placed, &[&kims, &second], before);
            let [beans, peas] = ["Beans", "Peas"].map(|text| note(&w.jo, w.c, text));
            let [kims, second] = [kims, second].map(Sent::from);
            assert_eq!(
                serves(&db, &w.c, &gail, &[&kims, &second], before),
                [true; 2]
            );
            let fayes = serves(&db, &w.c, &faye, &[&beans, &record], before);
            assert_eq!(fayes, [true; 2], "{what:?}");
            let hals = serves(&db, &w.c, &hal, &[&peas, &record], before);
            assert_eq!(hals, [true, false], "{what:?} is here");
            round(&db, &w.c, before);
            let waits = matches!(what, Naming::Receipt);
            let beside = || if waits { none() } else { on(day, &[&w.jo]) };
            for (peer, due) in [(&faye, beside()), (&hal, beside()), (&gail, none())] {
                assert_eq!(work_of(&db, peer), due, "{what:?}: not known yet");
            }

            let lees = lees.map(Sent::from);
            serves(&db, &w.c, &ivy, &[&lees[0], &lees[1]], after);
            for later in [after, after + 3 * MINUTE] {
                round(&db, &w.c, later);
                let works = [&faye, &hal, &gail, &ivy].map(|peer| work_of(&db, peer));
                let due = [
                    on(day, &[&w.jo, signer]),
                    on(day, &[&w.jo]),
                    on(day, &[&w.kim, &lee]),
                    on(day + 1, &[&w.alice, &w.bob]),
                ];
                assert_eq!(works, due, "{what:?}");
            }
        }
    }

    /// The vouchers of Kim, a member, and `second`, of day `days`, for who
    /// signs a record of `what`'s kind, `anyone` a receipt. And that record.
    fn naming_two(
        what: Naming,
        w: &World,
        (anyone, second): (&SecretKey, &SecretKey),
        placed: &Sent,
        (days, now): (i64, i64),
    ) -> ([Sent; 2], Sent) {
        let signer = what.signer(w, anyone);
        let named = [&w.kim, second].map(|by| voucher(by, w.c, signer, &[], days));
        let record = what.by(w, anyone, placed, &[&named[0], &named[1]], now);
        (named.map(Sent::from), record)
    }

    /// An answer with a receipt whose vouchers show no member is nobody's
    /// work, whatever else it brought, a good one too (5.1b). So is one that
    /// brings it again. Another answer of the same peer's counts.
    #[test]
    fn an_answer_with_a_bad_receipt_is_no_work_and_another_is() {
        let what = Naming::Receipt;
        let w = world();
        let [zoe, yann, nora] = [50, 51, 52].map(key);
        let [faye, gail, mallory] = [61, 62, 63].map(key);
        let (_dir, db) = node(&w);
        let now = at(9);
        let placed = placed(&w, now - HOUR);
        take(&db, &placed, None, now).unwrap();
        // Kim is a member, and Jo. Nora is nobody.
        let (named, good) = naming_two(what, &w, (&zoe, &w.jo), &placed, (1, now));
        let (others, bad) = naming_two(what, &w, (&yann, &nora), &placed, (8, now));
        let vouchers: Vec<&Sent> = named.iter().chain(&others).collect();
        serves(&db, &w.c, &gail, &vouchers, now);
        let notes = ["Beans", "Peas", "Leeks", "Kale"].map(|text| note(&w.jo, w.c, text));

        let came = serves(&db, &w.c, &mallory, &[&notes[0], &good, &bad], now);
        assert_eq!(came, [true; 3]);
        serves(&db, &w.c, &faye, &[&notes[1], &bad], now);
        round(&db, &w.c, now);
        let behind = db.standing_behind(&good.0.id()).unwrap();
        assert_eq!(behind, Some(Behind::Member));
        // It's gone, and it's refused by what's known now.
        assert!(!held(&db, &bad.0));
        serves(&db, &w.c, &faye, &[&notes[2], &bad], now);
        // Then or later: it isn't waited for.
        for later in [now, now + osp_proto::work::CHECK_WAIT_MS] {
            round(&db, &w.c, later);
            for peer in [&faye, &gail, &mallory] {
                assert_eq!(work_of(&db, peer), none());
            }
        }
        serves(&db, &w.c, &mallory, &[&notes[3]], now);
        assert_eq!(work_of(&db, &mallory), on(day_of(now), &[&w.jo]));
    }

    /// Nodes pass a sponsorship or a recognition on whatever they know of it.
    /// So one that shows no member in the end says nothing against the peer
    /// that sent it (5.1b): it's no work itself, then or later, and the rest
    /// of its answer is, a good one of its kind too. A receipt that isn't
    /// decided is passed on to nobody.
    #[test]
    fn a_sponsorship_that_fails_is_no_work_and_takes_nothing_from_its_answer() {
        for what in [Naming::Sponsorship, Naming::Recognition] {
            let w = world();
            let [zoe, nora] = [50, 52].map(key);
            let [faye, gail, hal] = [61, 62, 63].map(key);
            let (_dir, db) = node(&w);
            let now = at(9);
            let day = day_of(now);
            let placed = placed(&w, now - HOUR);
            take(&db, &placed, None, now).unwrap();
            // In two periods, so that Kim's two for one signer both count.
            let (named, good) = naming_two(what, &w, (&zoe, &w.jo), &placed, (1, now));
            let (others, bad) = naming_two(what, &w, (&zoe, &nora), &placed, (8, now));
            let zoes = Naming::Receipt;
            let (hers, receipt) = naming_two(zoes, &w, (&zoe, &nora), &placed, (8, now));
            let vouchers: Vec<&Sent> = named.iter().chain(&others).chain(&hers).collect();
            serves(&db, &w.c, &gail, &vouchers, now);
            take(&db, &receipt, None, now).unwrap();
            let [beans, peas] = ["Beans", "Peas"].map(|text| note(&w.jo, w.c, text));

            let came = serves(&db, &w.c, &faye, &[&beans, &good, &bad], now);
            assert_eq!(came, [true; 3], "{what:?}");
            let served = |sent: &Sent| {
                let on = db.community_servable(&w.c, &sent.0.id()).unwrap();
                on.is_some()
            };
            assert_eq!((served(&bad), served(&receipt)), (true, false), "{what:?}");
            assert_eq!(work_of(&db, &faye), on(day, &[&w.jo]), "{what:?}");
            round(&db, &w.c, now);
            let behind = db.standing_behind(&bad.0.id()).unwrap();
            assert!(matches!(behind, Some(Behind::Refused(_))), "{behind:?}");
            let due = on(day, &[&w.jo, what.signer(&w, &zoe)]);
            for later in [now, now + osp_proto::work::CHECK_WAIT_MS] {
                round(&db, &w.c, later);
                assert_eq!(work_of(&db, &faye), due, "{what:?}");
            }
            // It's here still, and known to be bad, when it's sent again.
            assert!(held(&db, &bad.0) && served(&bad));
            serves(&db, &w.c, &hal, &[&peas, &bad], now);
            assert_eq!(work_of(&db, &hal), on(day, &[&w.jo]), "{what:?}");
        }
    }

    /// Mallory's node has a stranger's sponsorship spread by an honest one,
    /// and shows Jo's node later that it's bad. The honest node loses nothing
    /// by it: then, or while nobody can tell.
    #[test]
    fn what_a_stranger_signed_costs_no_honest_peer_its_work() {
        let w = world();
        let [zoe, nora, olga] = [50, 51, 52].map(key);
        let [mallory, honest] = [63, 64].map(key);
        let now = at(9);
        let never = [&nora, &olga].map(|by| voucher(by, w.c, &w.jimmy, &[], 2));
        let zoes = [&w.jimmy, &nora].map(|by| voucher(by, w.c, &zoe, &[&never[0], &never[1]], 3));
        let body = CommunityBody::Sponsorship(Sponsorship {
            post: ObjectId::of(b"a post"),
            author: nora.public(),
            writer_basis: WriterBasis::Recognition {
                recognition: w.found.id(),
                acceptance: w.found.id(),
            },
            member_basis: IssuerBasis::Vouchers {
                vouchers: zoes.iter().map(|v| v.id()).collect(),
            },
        });
        let planted: Sent = sign_at(&zoe, Some(w.c), body, now).into();
        let [zoes, never] = [zoes, never].map(|two| two.map(Sent::from));
        let (_theirs, honests) = node(&w);
        let (_jos, jos) = node(&w);
        for db in [&honests, &jos] {
            serves(db, &w.c, &mallory, &[&zoes[0], &zoes[1]], now);
            round(db, &w.c, now);
        }
        serves(&honests, &w.c, &mallory, &[&planted], now);
        let passed_on = honests.community_servable(&w.c, &planted.0.id());
        assert!(passed_on.unwrap().is_some());
        let beans = note(&w.kim, w.c, "Beans");
        let came = serves(&jos, &w.c, &honest, &[&beans, &planted], now);
        assert_eq!(came, [true; 2]);
        let due = on(day_of(now), &[&w.kim]);
        assert_eq!(work_of(&jos, &honest), due);
        serves(&jos, &w.c, &mallory, &[&never[0], &never[1]], now + HOUR);
        for later in [now + HOUR, now + osp_proto::work::CHECK_WAIT_MS] {
            round(&jos, &w.c, later);
            assert_eq!(work_of(&jos, &honest), due);
        }
    }

    /// Anyone can answer a member's record, or take their own part in it
    /// back, as often as they like. That's no work, however good the record
    /// is (5.1b): Zoe's withdrawals of her placement, which Bob sponsored and
    /// two members witnessed, Jimmy's answers to his recognition by Alice.
    /// Nor is it once somebody's standing has ended: Kim's deletes of what she
    /// wrote as a member, or of nothing, and Bob's withdrawals of what he
    /// sponsored as one. While they're members, each is work.
    #[test]
    fn answering_a_members_record_is_work_only_for_a_member() {
        let w = world();
        let [zoe, server] = [50, 63].map(key);
        let now = at(9);
        let founding = || IssuerBasis::Founding;
        let zoes = post(&zoe, "Mine", at(3));
        let sponsored: Sent = sponsors(&w.bob, &w, &zoe, founding(), at(8)).into();
        let authority = Authority::Sponsorship {
            sponsorship: sponsored.0.id(),
            sponsor: w.bob.public(),
        };
        let placed = Sent(
            place(&zoe, w.c, &zoes, authority, None, now - HOUR),
            Some(Came::Post(zoes.clone())),
        );
        let seen = [&w.kim, &w.jo].map(|by| receipt_on(by, w.c, &placed.0, founding(), now).into());
        let kims = note(&w.kim, w.c, "Beans");
        let taken: Sent = recognizes(&w.alice, &w, &w.jimmy, founding(), at(8)).into();
        let member: Sent = recognizes(&w.alice, &w, &w.jo, founding(), at(8)).into();
        let withdraws = CommunityBody::PlacementWithdrawal(PlacementWithdrawal {
            placement: placed.0.id(),
        });
        let takes_back = CommunityBody::SponsorshipWithdrawal(SponsorshipWithdrawal {
            sponsorship: sponsored.0.id(),
        });
        let accepts = |of: &Sent| {
            CommunityBody::WriterAcceptance(WriterAcceptance {
                recognition: of.0.id(),
            })
        };
        let resigns = |of: &Sent| {
            CommunityBody::WriterResignation(WriterResignation {
                recognition: of.0.id(),
            })
        };
        let deletes = |of: ObjectId| CommunityBody::Delete(CommunityDelete::own(of));
        let nothing = ObjectId::of(b"nothing");
        let before = [
            &sponsored, &placed, &seen[0], &seen[1], &kims, &taken, &member,
        ];
        let late = at(80);
        for (by, body, from, is_work) in [
            (&zoe, withdraws, now, false),
            (&w.jimmy, accepts(&taken), now, false),
            (&w.jimmy, resigns(&taken), now, false),
            (&w.jo, accepts(&member), now, true),
            (&w.jo, resigns(&member), now, true),
            (&w.bob, takes_back.clone(), now, true),
            (&w.bob, takes_back, late, false),
            (&w.kim, deletes(kims.0.id()), late, false),
            (&w.kim, deletes(nothing), late, false),
            (&w.kim, deletes(kims.0.id()), now, true),
            (&w.kim, deletes(nothing), now, true),
        ] {
            let kind = body.kind();
            let (_dir, db) = node(&w);
            for sent in before {
                take(&db, sent, None, now).unwrap();
            }
            for t in [from, from + MINUTE] {
                let signed: Sent = sign_at(by, Some(w.c), body.clone(), t).into();
                serves(&db, &w.c, &server, &[&signed], t);
                round(&db, &w.c, t);
            }
            let days = work_of(&db, &server).1;
            let due = Vec::from_iter(is_work.then(|| day_of(from)));
            assert_eq!(days, due, "{kind} at {from}");
        }
    }

    /// What a newcomer said isn't work, and taking it back isn't either,
    /// whoever they are by then (ADR 0049, 6.0i). Zoe is a member by her
    /// vouchers. One of her replies names them, and one names nothing.
    #[test]
    fn the_delete_of_a_newcomers_reply_is_no_work_from_a_member_either() {
        let w = world();
        let [zoe, server] = [50, 63].map(key);
        let now = at(9);
        let placed = placed(&w, now - HOUR);
        let vouchers = [&w.kim, &w.jo].map(|by| voucher(by, w.c, &zoe, &[], 3));
        let hers = IssuerBasis::Vouchers {
            vouchers: vouchers.iter().map(|v| v.id()).collect(),
        };
        for (basis, is_work) in [(Some(hers), true), (None, false)] {
            let (_dir, db) = node(&w);
            for voucher in &vouchers {
                take(&db, &voucher.clone().into(), None, now).unwrap();
            }
            round(&db, &w.c, now);
            let [declared, said] = says(&w, &zoe, &placed, basis, now);
            for sent in [&placed, &declared, &said] {
                take(&db, sent, None, now).unwrap();
            }
            let gone = CommunityBody::Delete(CommunityDelete::own(said.0.id()));
            let gone: Sent = sign_at(&zoe, Some(w.c), gone, now + MINUTE).into();
            assert_eq!(serves(&db, &w.c, &server, &[&gone], now + MINUTE), [true]);
            let due = if is_work {
                on(day_of(now), &[&zoe])
            } else {
                none()
            };
            assert_eq!(work_of(&db, &server), due, "a member's: {is_work}");
        }
    }

    /// A sponsor answers for a post, and not for how often its author places
    /// it. Zoe is nobody in Gardeners: her next placement of the one post is
    /// no work, also once the first is shown no more, since she took it back and
    /// nobody had witnessed it. What a Writer places is each time.
    #[test]
    fn a_strangers_placement_is_work_once_a_post() {
        let w = world();
        let zoe = key(50);
        let now = at(9);
        let zoes = post(&zoe, "Mine", at(3));
        let sponsored: Sent = sponsors(&w.bob, &w, &zoe, IssuerBasis::Founding, at(8)).into();
        let bobs = post(&w.bob, "Tomatoes", at(3));
        let theirs = Authority::Sponsorship {
            sponsorship: sponsored.0.id(),
            sponsor: w.bob.public(),
        };
        for (by, post, authority, each) in [
            (&zoe, &zoes, theirs, [true, false, false]),
            (&w.bob, &bobs, writer(), [true; 3]),
        ] {
            let (_dir, db) = node(&w);
            take(&db, &sponsored, None, now).unwrap();
            let times = [now, now + 2 * MINUTE, now + 4 * DAY_MS];
            for (n, (t, is_work)) in times.into_iter().zip(each).enumerate() {
                let server = key(61 + n as u8);
                round(&db, &w.c, t);
                let obj = place(by, w.c, post, authority.clone(), None, t);
                let placed = Sent(obj, Some(Came::Post(post.clone())));
                assert_eq!(serves(&db, &w.c, &server, &[&placed], t), [true]);
                let due = if is_work {
                    on(day_of(t), &[by])
                } else {
                    none()
                };
                assert_eq!(work_of(&db, &server), due, "placement {n}");
                let back = CommunityBody::PlacementWithdrawal(PlacementWithdrawal {
                    placement: placed.0.id(),
                });
                let back = sign_at(by, Some(w.c), back, t + MINUTE);
                take(&db, &back.into(), None, t + MINUTE).unwrap();
            }
            round(&db, &w.c, now + 4 * DAY_MS);
        }
    }

    /// What can't be shown is held against nobody. While it's here, what came
    /// with it waits half a day, and counts without it from then, whatever is
    /// found of it as that ends. What has left the store isn't waited for: a
    /// receipt that gave its place to one that counts, and one whose placement
    /// never came. One whose placement does come is waited for.
    #[test]
    fn an_answer_counts_without_what_was_never_decided_or_has_gone() {
        let w = world();
        let [zoe, nora, olga] = [50, 52, 53].map(key);
        let faye = key(61);
        let now = at(9);
        let day = day_of(now);
        let placed = placed(&w, now - HOUR);
        let [beans, peas] = ["Beans", "Peas"].map(|text| note(&w.jo, w.c, text));
        // Zoe's two rest on two that never come.
        let never = [&nora, &olga].map(|by| voucher(by, w.c, &w.jimmy, &[], 2));
        let named = [&w.jimmy, &nora].map(|by| voucher(by, w.c, &zoe, &[&never[0], &never[1]], 3));
        let zoes = Naming::Receipt.by(&w, &zoe, &placed, &[&named[0], &named[1]], now);
        let listening = |with: &[&Sent]| {
            let (dir, db) = node(&w);
            for sent in with {
                take(&db, sent, None, now).unwrap();
            }
            (dir, db)
        };
        let vouchers = named.clone().map(Sent::from);
        let all = [&placed, &vouchers[0], &vouchers[1]];

        // It stays, and nothing decides it.
        let (_dir, db) = listening(&all);
        serves(&db, &w.c, &faye, &[&beans, &zoes], now);
        let waits = osp_proto::work::CHECK_WAIT_MS;
        round(&db, &w.c, now + waits - 1);
        assert_eq!(work_of(&db, &faye), none());
        let never = never.map(Sent::from);
        for voucher in &never {
            take(&db, voucher, None, now + waits).unwrap();
        }
        round(&db, &w.c, now + waits);
        assert!(!held(&db, &zoes.0), "refused");
        assert_eq!(work_of(&db, &faye), on(day, &[&w.jo]));

        // Four that count take the places.
        let (_dir, db) = listening(&all);
        serves(&db, &w.c, &faye, &[&beans, &zoes], now);
        round(&db, &w.c, now);
        assert_eq!(work_of(&db, &faye), none());
        let lees = [&w.alice, &w.kim].map(|by| voucher(by, w.c, &w.jimmy, &[], 5));
        for voucher in &lees {
            take(&db, &voucher.clone().into(), None, now).unwrap();
        }
        round(&db, &w.c, now);
        let jimmys = Naming::Receipt.by(&w, &w.jimmy, &placed, &[&lees[0], &lees[1]], now);
        take(&db, &jimmys, None, now).unwrap();
        for by in [&w.alice, &w.kim, &w.jo] {
            let theirs = receipt_on(by, w.c, &placed.0, IssuerBasis::Founding, now);
            take(&db, &theirs.into(), None, now).unwrap();
        }
        assert!(!held(&db, &zoes.0));
        assert_eq!(work_of(&db, &faye), none());
        // Not while the store looks at a record: what isn't here may be on its
        // way then.
        let looking = db.answers().looking();
        round(&db, &w.c, now + 5 * MINUTE);
        assert_eq!(work_of(&db, &faye), none());
        drop(looking);
        round(&db, &w.c, now + 10 * MINUTE);
        assert_eq!(work_of(&db, &faye), on(day, &[&w.jo]));

        // It waits for its placement for 20 minutes.
        let (_dir, db) = listening(&all[1..]);
        serves(&db, &w.c, &faye, &[&beans, &zoes], now);
        assert!(db.community_pending(&zoes.0.id()).unwrap());
        round(&db, &w.c, now + 10 * MINUTE);
        assert_eq!(work_of(&db, &faye), none());
        let later = now + 21 * MINUTE;
        serves(&db, &w.c, &key(62), &[&peas], later);
        assert!(!db.community_pending(&zoes.0.id()).unwrap());
        round(&db, &w.c, later);
        assert_eq!(work_of(&db, &faye), on(day, &[&w.jo]));

        // Within those its placement comes, and then what shows it bad. The
        // same where a round walks vouchers just as the store looks at it: it
        // hasn't gone, though it's in neither of the store's tables.
        for in_the_table in [true, false] {
            let with = if in_the_table { &all[1..] } else { &all[..] };
            let (_dir, db) = listening(with);
            let walks = || {
                if !in_the_table {
                    db.walk_vouchers(&w.c, WALK_BATCH, now).unwrap();
                }
            };
            serves_while(&db, &w.c, &faye, &[&beans, &zoes], now, walks);
            round(&db, &w.c, now + MINUTE);
            if in_the_table {
                take(&db, &placed, None, now + MINUTE).unwrap();
            }
            assert!(held(&db, &zoes.0));
            for voucher in &never {
                take(&db, voucher, None, now + MINUTE).unwrap();
            }
            for later in [now + 2 * MINUTE, now + waits] {
                round(&db, &w.c, later);
                assert_eq!(work_of(&db, &faye), none(), "in the table: {in_the_table}");
            }
        }
    }

    /// What nobody can decide costs a round nothing more, though it's followed
    /// for half a day. It looks again at a sponsorship only once it has decided
    /// a voucher that it names: a stranger signs 40 here, on two that rest on
    /// what never comes. And it looks at each receipt that isn't decided in any
    /// case, and at none that waits for its placement.
    #[test]
    fn what_nobody_can_decide_costs_a_round_nothing_more() {
        let w = world();
        let (_dir, db) = node(&w);
        let [zoe, nora, olga] = [50, 52, 53].map(key);
        let now = at(9);
        let [placed, other] = [HOUR, 2 * HOUR].map(|ago| placed(&w, now - ago));
        take(&db, &placed, None, now).unwrap();
        let never = [&nora, &olga].map(|by| voucher(by, w.c, &w.jimmy, &[], 2));
        let named = [&w.jimmy, &nora].map(|by| voucher(by, w.c, &zoe, &[&never[0], &never[1]], 3));
        let sponsors = |n: u8| -> Sent {
            let body = CommunityBody::Sponsorship(Sponsorship {
                post: ObjectId::of(&[n]),
                author: nora.public(),
                writer_basis: WriterBasis::Recognition {
                    recognition: w.found.id(),
                    acceptance: w.found.id(),
                },
                member_basis: IssuerBasis::Vouchers {
                    vouchers: named.iter().map(|v| v.id()).collect(),
                },
            });
            sign_at(&zoe, Some(w.c), body, now).into()
        };
        let many: Vec<Sent> = (0..40).map(sponsors).collect();
        for voucher in &named {
            take(&db, &voucher.clone().into(), None, now).unwrap();
        }
        round(&db, &w.c, now);
        // What a round costs the store that walks nothing, or a voucher that
        // none of these names.
        let runs = |of: &dyn Fn()| -> u64 {
            db.count_statements(true).unwrap();
            of();
            let all = db.take_statements();
            db.count_statements(false).unwrap();
            all.values().map(|cost| cost.runs).sum()
        };
        let whole = || {
            db.walk_vouchers(&w.c, WALK_BATCH, now).unwrap();
            db.placements_round(&w.c, now).unwrap();
        };
        let kims_for = |n: u8| {
            let theirs = voucher(&w.kim, w.c, &key(n), &[], 3);
            take(&db, &theirs.into(), None, now).unwrap();
        };
        let nothing = runs(&whole);
        kims_for(70);
        let another = runs(&whole);
        for some in many.chunks(10) {
            serves(&db, &w.c, &key(62), &some.iter().collect::<Vec<_>>(), now);
        }
        assert_eq!(runs(&whole), nothing, "40 that nobody can decide");
        kims_for(71);
        assert_eq!(runs(&whole), another);
        // Two receipts wait for placements that never come.
        for (n, text) in [(61, "Beans"), (62, "Peas")] {
            let its = post(&w.bob, text, now - HOUR);
            let its = place(&w.bob, w.c, &its, writer(), None, now - HOUR);
            let seen = receipt_on(&w.jo, w.c, &its, IssuerBasis::Founding, now);
            serves(
                &db,
                &w.c,
                &key(n),
                &[&note(&w.jo, w.c, text), &seen.into()],
                now,
            );
        }
        assert_eq!(runs(&whole), nothing, "two receipts that wait");
        // One that isn't decided costs what it did, whether or not an answer
        // waits for it.
        let zoes = |of| Naming::Receipt.by(&w, &zoe, of, &[&named[0], &named[1]], now);
        take(&db, &zoes(&placed), None, now).unwrap();
        let one = runs(&whole) - nothing;
        take(&db, &other, None, now).unwrap();
        assert_eq!(serves(&db, &w.c, &key(63), &[&zoes(&other)], now), [true]);
        assert_eq!(runs(&whole), nothing + 2 * one);
        // And once what they name is decided, it looks at each.
        for voucher in &never {
            take(&db, &voucher.clone().into(), None, now).unwrap();
        }
        assert!(runs(&whole) > another + 40);
        for signed in &many {
            let behind = db.standing_behind(&signed.0.id()).unwrap();
            assert!(matches!(behind, Some(Behind::Refused(_))), "{behind:?}");
        }
    }

    /// A receipt waits here for its placement, and Hal's node sends it as well.
    /// It's looked at again for both of their answers: once the placement has
    /// come, and once the vouchers it names are walked.
    #[test]
    fn a_receipt_that_waits_is_followed_for_each_that_sent_it() {
        let w = world();
        let (_dir, db) = node(&w);
        let [zoe, lee] = [50, 51].map(key);
        let [faye, hal] = [61, 62].map(key);
        let now = at(9);
        let placed = placed(&w, now - HOUR);
        let lees = [&w.alice, &w.bob].map(|by| voucher(by, w.c, &lee, &[], 2));
        let named = [
            voucher(&w.kim, w.c, &zoe, &[], 3),
            voucher(&lee, w.c, &zoe, &[&lees[0], &lees[1]], 4),
        ];
        let receipt = Naming::Receipt.by(&w, &zoe, &placed, &[&named[0], &named[1]], now);
        for voucher in named {
            take(&db, &voucher.into(), None, now).unwrap();
        }
        for (peer, text) in [(&faye, "Beans"), (&hal, "Peas")] {
            serves(&db, &w.c, peer, &[&note(&w.jo, w.c, text), &receipt], now);
        }
        assert!(db.community_pending(&receipt.0.id()).unwrap());
        take(&db, &placed, None, now + MINUTE).unwrap();
        round(&db, &w.c, now + MINUTE);
        for peer in [&faye, &hal] {
            assert_eq!(work_of(&db, peer), none());
        }
        for voucher in lees {
            take(&db, &voucher.into(), None, now + 2 * MINUTE).unwrap();
        }
        round(&db, &w.c, now + 2 * MINUTE);
        // It had waited, so it's no work itself.
        for peer in [&faye, &hal] {
            assert_eq!(work_of(&db, peer), on(day_of(now), &[&w.jo]));
        }
    }

    /// A receipt that was found valid stays that, though a voucher it names
    /// gives way before its answer is credited: nodes pass it on as such. Kim
    /// signed two vouchers for Zoe in one period, and the one with the lower ID
    /// comes later. Faye's node sent the receipt with a voucher that isn't
    /// decided yet. Hal's sends it again.
    #[test]
    fn a_receipt_found_valid_stays_that() {
        let w = world();
        let (_dir, db) = node(&w);
        let [zoe, yann] = [50, 51].map(key);
        let [faye, hal] = [61, 62].map(key);
        let now = at(9);
        let day = day_of(now);
        let placed = placed(&w, now - HOUR);
        let mut kims = [3, 4].map(|day| voucher(&w.kim, w.c, &zoe, &[], day));
        kims.sort_by_key(|v| v.id());
        let [lower, higher] = kims;
        let jos = voucher(&w.jo, w.c, &zoe, &[], 3);
        let receipt = Naming::Receipt.by(&w, &zoe, &placed, &[&higher, &jos], now);
        let last = [&w.alice, &w.bob].map(|by| voucher(by, w.c, &yann, &[], 2));
        let late: Sent = voucher(&yann, w.c, &w.jimmy, &[&last[0], &last[1]], 4).into();
        for sent in [placed, higher.into(), jos.into()] {
            take(&db, &sent, None, now).unwrap();
        }
        serves(&db, &w.c, &faye, &[&receipt, &late], now);
        round(&db, &w.c, now);
        assert_eq!(work_of(&db, &faye), none(), "it waits for the other");
        take(&db, &lower.into(), None, now).unwrap();
        round(&db, &w.c, now);
        let id = receipt.0.id();
        assert_eq!(db.standing_behind(&id).unwrap(), Some(Behind::Member));
        assert!(db.community_servable(&w.c, &id).unwrap().is_some());
        let beans = note(&w.jo, w.c, "Beans");
        serves(&db, &w.c, &hal, &[&beans, &receipt], now);
        assert_eq!(work_of(&db, &hal), on(day, &[&w.jo]));
        for voucher in last {
            take(&db, &voucher.into(), None, now).unwrap();
        }
        round(&db, &w.c, now);
        assert_eq!(work_of(&db, &faye), on(day, &[&zoe, &yann]));
    }

    /// Kim signed two vouchers for Zoe in one period. The one with the lower ID
    /// takes the place of the one that Zoe's receipt names, before a round has
    /// walked that. So no walk decides the receipt, and it's refused all the
    /// same: nothing that came with it is work.
    #[test]
    fn a_receipt_whose_voucher_gives_way_unwalked_is_refused_as_well() {
        let w = world();
        let (_dir, db) = node(&w);
        let [zoe, faye] = [50, 61].map(key);
        let now = at(9);
        let placed = placed(&w, now - HOUR);
        let mut kims = [3, 4].map(|day| voucher(&w.kim, w.c, &zoe, &[], day));
        kims.sort_by_key(|v| v.id());
        let [lower, higher] = kims;
        let jos = voucher(&w.jo, w.c, &zoe, &[], 3);
        let receipt = Naming::Receipt.by(&w, &zoe, &placed, &[&higher, &jos], now);
        for sent in [placed, jos.into()] {
            take(&db, &sent, None, now).unwrap();
        }
        round(&db, &w.c, now);
        take(&db, &higher.into(), None, now).unwrap();
        serves(
            &db,
            &w.c,
            &faye,
            &[&note(&w.jo, w.c, "Beans"), &receipt],
            now,
        );
        take(&db, &lower.into(), None, now).unwrap();
        for later in [now, now + MINUTE, now + osp_proto::work::CHECK_WAIT_MS] {
            round(&db, &w.c, later);
            assert!(!held(&db, &receipt.0));
            assert_eq!(work_of(&db, &faye), none());
        }
    }

    /// A copy of a voucher that's here and valid leaves nothing to be found.
    /// Hal's node sends Lee's for Zoe with one that isn't decided. Then Alice's
    /// for Lee gives its period to another of hers, and Lee's is refused by
    /// the next walk. That's held against whoever brought it, and not against
    /// what came with the copy.
    #[test]
    fn a_copy_of_a_valid_voucher_is_followed_no_further() {
        let w = world();
        let [zoe, lee] = [50, 51].map(key);
        let hal = key(63);
        let (_dir, db) = node(&w);
        let now = at(9);
        let lees = [&w.alice, &w.bob].map(|by| voucher(by, w.c, &lee, &[], 2));
        let valid = voucher(&lee, w.c, &zoe, &[&lees[0], &lees[1]], 4);
        for voucher in lees.iter().chain([&valid]) {
            take(&db, &voucher.clone().into(), None, now).unwrap();
        }
        round(&db, &w.c, now);
        // Kim's rests on two that come later.
        let kims = [&w.alice, &w.bob].map(|by| voucher(by, w.c, &w.kim, &[], 2));
        let undecided = voucher(&w.kim, w.c, &zoe, &[&kims[0], &kims[1]], 4);
        let beans = note(&w.jo, w.c, "Beans");
        let sent = [beans, valid.clone().into(), undecided.into()];
        let came = serves(&db, &w.c, &hal, &sent.each_ref(), now);
        assert_eq!(came, [true, false, true]);

        let Payload::Community(record) = lees[0].stored_payload().unwrap() else {
            unreachable!()
        };
        let lower = (1..1000)
            .map(|ms| sign_at(&w.alice, Some(w.c), record.body.clone(), at(2) + ms))
            .find(|v| v.id() < lees[0].id());
        take(&db, &lower.unwrap().into(), None, now).unwrap();
        // It isn't on Lee's basis, so one member stands behind that alone.
        round(&db, &w.c, now);
        let behind = db.standing_behind(&valid.id()).unwrap();
        assert!(matches!(behind, Some(Behind::Refused(_))), "{behind:?}");
        assert_eq!(work_of(&db, &hal), none());
        for voucher in kims {
            take(&db, &voucher.into(), None, now).unwrap();
        }
        round(&db, &w.c, now);
        assert_eq!(work_of(&db, &hal), on(day_of(now), &[&w.jo, &w.kim]));
    }

    /// Work in a community is of its own records. This node carries Birds as
    /// well. What's served of that among Gardeners' is stored there, and is no
    /// work here, and nothing waits for a walk of it.
    #[test]
    fn a_record_of_another_community_is_no_work_and_holds_nothing_up() {
        let w = world();
        let (_dir, db) = node(&w);
        let now = at(9);
        let body = CommunityBody::FixtureFounding(FixtureFounding {
            name: "Birds".into(),
            members: vec![w.kim.public(), w.jo.public()],
            founders: Vec::new(),
            writers: Vec::new(),
            restricted: Vec::new(),
            rules: String::new(),
        });
        let found = sign_at(&w.kim, None, body, at(1));
        let birds = CommunityId::of_founding(found.id());
        subscribed(&db, &found, &birds);
        let mallory = key(63);
        let theirs = Sent::from(voucher(&w.kim, birds, &w.jimmy, &[], 3));
        let (robin, beans) = (note(&w.jo, birds, "A robin"), note(&w.jo, w.c, "Beans"));
        let sent = [&theirs, &robin, &beans];
        assert_eq!(serves(&db, &w.c, &mallory, &sent, now), [true; 3]);
        let due = on(day_of(now), &[&w.jo]);
        assert_eq!(work_of(&db, &mallory), due);
        round(&db, &birds, now);
        round(&db, &w.c, now);
        assert_eq!(work_of(&db, &mallory), due);
    }

    /// What's found is in the log before the credit that rests on it, for the
    /// judge of a simulated run: as the record is stored, or by the next
    /// round. While nothing is known there's no line.
    #[test]
    fn what_is_found_is_logged_before_the_credit_that_rests_on_it() {
        let w = world();
        let zoe = key(50);
        let now = at(9);
        let placed = placed(&w, now - HOUR);
        let kims = receipt_on(&w.kim, w.c, &placed.0, IssuerBasis::Founding, now);
        let left = CommunityBody::MembershipWithdrawal(MembershipWithdrawal { after: None });
        let left = sign_at(&zoe, Some(w.c), left, now);
        let zoes = |second: &SecretKey| {
            let named = [&w.kim, second].map(|by| voucher(by, w.c, &zoe, &[], 3));
            let receipt = Naming::Receipt.by(&w, &zoe, &placed, &[&named[0], &named[1]], now);
            (named.map(Sent::from).to_vec(), receipt)
        };
        let cases = [
            ((vec![], kims.into()), vec!["valid", "work"], vec![]),
            ((vec![], left.into()), vec!["nobody"], vec![]),
            (zoes(&w.jo), vec![], vec!["valid", "work"]),
            (zoes(&key(52)), vec![], vec!["refused"]),
            (zoes(&key(53)), vec![], vec!["gone"]),
        ];
        for ((vouchers, sent), at_once, by_a_round) in cases {
            let (_dir, db) = node(&w);
            take(&db, &placed, None, now).unwrap();
            for voucher in &vouchers {
                take(&db, voucher, None, now).unwrap();
            }
            db.standing_log().set(true);
            let lines = || -> Vec<String> {
                let lines = db.standing_log().take().into_iter();
                let told = lines.filter_map(|line| match line.event {
                    StandingEvent::Behind { id, found, .. } => {
                        assert_eq!(id, sent.0.id());
                        Some(found.into_owned())
                    }
                    StandingEvent::WorkNoted { .. } => Some("work".into()),
                    _ => None,
                });
                told.collect()
            };
            serves(&db, &w.c, &key(61), &[&sent], now);
            assert_eq!(lines(), at_once);
            if by_a_round == ["gone"] {
                let conn = db.conn();
                let tx = conn.unchecked_transaction().unwrap();
                let (c, id) = (w.c.to_string(), sent.0.id().to_string());
                crate::db::community_budget::remove_record(&tx, &c, &id).unwrap();
                tx.commit().unwrap();
            }
            round(&db, &w.c, now);
            assert_eq!(lines(), by_a_round);
        }
    }

    /// What a record earns the node that serves it.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Earns {
        /// Work, as soon as it's stored.
        AtOnce,
        /// Work, once a round has walked the vouchers here.
        Later,
        /// Nothing, then or later.
        Never,
    }

    /// Every kind of record a node takes from its peers, each sent alone,
    /// with what's here before it: what it earns, in the partner record and
    /// for the day. Zoe is nobody in Gardeners. Nora, who is nobody either,
    /// has signed a voucher for her, and for Alice and Bob.
    #[test]
    fn what_each_kind_of_record_earns() {
        use Earns::*;
        let w = world();
        let (c, now) = (w.c, at(9));
        let [zoe, nora, olga] = [50, 51, 52].map(key);
        let founding = || IssuerBasis::Founding;
        let sign = |by: &SecretKey, body: CommunityBody, t: i64| -> Sent {
            sign_at(by, Some(c), body, t).into()
        };
        let vouched =
            |by: [&SecretKey; 2], who: &SecretKey| by.map(|by| voucher(by, c, who, &[], 3));
        let nobodys = |who: &SecretKey| vouched([&nora, &olga], who);
        let members = |who: &SecretKey| vouched([&w.kim, &w.jo], who);
        let with = |v: &[SignedObject; 2]| v.clone().map(Sent::from).to_vec();
        let and = |mut before: Vec<Sent>, more: &[&Sent]| {
            before.extend(more.iter().map(|sent| (*sent).clone()));
            before
        };
        let deletes = |by: &SecretKey, of: &Sent| {
            sign(
                by,
                CommunityBody::Delete(CommunityDelete::own(of.0.id())),
                now,
            )
        };
        let mut cases: Vec<(&str, Vec<Sent>, Sent, Earns)> = Vec::new();

        // Let in for what the founding record says of their signers.
        let kims = note(&w.kim, c, "Beans");
        cases.push(("a member's note", vec![], kims.clone(), AtOnce));
        let bobs = placed(&w, now - HOUR);
        let thread: ThreadId = match &bobs.1 {
            Some(Came::Post(post)) => thread_id(&c, &post.id()),
            _ => unreachable!(),
        };
        let shown = || vec![bobs.clone()];
        let closed = ThreadClosure {
            thread,
            after: None,
        };
        let closed = sign(&w.alice, CommunityBody::ThreadClosure(closed), now);
        cases.push(("a founder's closure", shown(), closed.clone(), AtOnce));
        let reopened = CommunityBody::ThreadReopening(ThreadReopening {
            closure: closed.0.id(),
        });
        let reopened = sign(&w.alice, reopened, now + 1);
        let before = and(shown(), &[&closed]);
        cases.push(("a founder's reopening", before, reopened, AtOnce));

        // Judged before they're stored.
        for (whose, by, basis, earns) in [
            ("a member's reply", &w.kim, Some(founding()), AtOnce),
            ("a newcomer's reply", &zoe, None, Never),
        ] {
            let [declared, said] = says(&w, by, &bobs, basis, now);
            let before = and(shown(), &[&declared]);
            cases.push((whose, before.clone(), said.clone(), earns));
            let gone = deletes(by, &said);
            let whose = if earns == Never {
                "the delete of a newcomer's reply"
            } else {
                "the delete of a member's reply"
            };
            cases.push((whose, and(before, &[&said]), gone, earns));
        }

        // Placements, and what takes them back.
        cases.push(("a Writer's placement", vec![], bobs.clone(), AtOnce));
        let withdraws = |by: &SecretKey, of: &Sent| {
            let body = CommunityBody::PlacementWithdrawal(PlacementWithdrawal {
                placement: of.0.id(),
            });
            sign(by, body, now)
        };
        let gone = withdraws(&w.bob, &bobs);
        cases.push(("its withdrawal", shown(), gone, AtOnce));
        cases.push((
            "its author's delete",
            shown(),
            deletes(&w.bob, &bobs),
            AtOnce,
        ));
        let Some(Came::Post(tomatoes)) = &bobs.1 else {
            unreachable!()
        };
        let proof = SignedObject::sign(
            &w.bob,
            &Payload::Delete(Delete {
                actor: w.bob.public(),
                object: tomatoes.id(),
                published: osp_proto::rfc3339_from_ms(now as u64),
            }),
        );
        let carried = CommunityBody::Delete(CommunityDelete {
            object: bobs.0.id(),
            proof: Some(Box::new(proof.unwrap())),
        });
        // With a key made for it, or a member's own.
        for by in [&nora, &w.kim] {
            let carried = sign(by, carried.clone(), now);
            cases.push(("its post's delete, carried", shown(), carried, Never));
        }
        // Zoe's post, sponsored by Bob. She places it on a sponsorship that
        // isn't there, and again, naming the first.
        let zoes = post(&zoe, "Mine", at(3));
        let sponsored: Sent = sponsors(&w.bob, &w, &zoe, founding(), at(8)).into();
        let places = |sponsorship: ObjectId, after: Option<&Sent>, t: i64| {
            let authority = Authority::Sponsorship {
                sponsorship,
                sponsor: w.bob.public(),
            };
            let obj = place(&zoe, c, &zoes, authority, after.map(|sent| &sent.0), t);
            Sent(obj, Some(Came::Post(zoes.clone())))
        };
        let first = places(ObjectId::of(b"none"), None, now - 3 * HOUR);
        let again = places(sponsored.0.id(), Some(&first), now - HOUR);
        let before = vec![sponsored.clone(), again.clone()];
        let alone = places(sponsored.0.id(), None, now - HOUR);
        let only = vec![sponsored.clone()];
        cases.push(("a sponsored placement", only, alone, AtOnce));
        let both = vec![sponsored.clone(), first.clone()];
        cases.push(("one of a post that's placed already", both, again, Never));
        cases.push((
            "one that only a later one names",
            before.clone(),
            first.clone(),
            Never,
        ));
        let gone = withdraws(&zoe, &first);
        cases.push(("its withdrawal", and(before, &[&first]), gone, Never));
        // Too old for Bob's authority. The receipts wait here for it.
        let then = now - 3 * DAY_MS;
        let late = placed(&w, then);
        let seen = [&w.kim, &w.jo].map(|by| receipt_on(by, c, &late.0, founding(), then).into());
        cases.push(("one that two receipts prove", seen.to_vec(), late, AtOnce));

        // What names a basis, and what answers it.
        cases.push((
            "a member's voucher",
            vec![],
            members(&zoe)[0].clone().into(),
            Later,
        ));
        cases.push((
            "a voucher by nobody",
            vec![],
            nobodys(&zoe)[0].clone().into(),
            Never,
        ));
        for what in NAMING {
            let signer = what.signer(&w, &zoe);
            let kind = match what {
                Naming::Receipt => "a receipt",
                Naming::Sponsorship => "a sponsorship",
                Naming::Recognition => "a recognition",
            };
            let on_founding: Sent = match what {
                Naming::Receipt => receipt_on(&w.kim, c, &bobs.0, founding(), now),
                Naming::Sponsorship => sponsors(signer, &w, &w.jimmy, founding(), at(8)),
                Naming::Recognition => recognizes(signer, &w, &w.jimmy, founding(), at(8)),
            }
            .into();
            cases.push((kind, shown(), on_founding.clone(), AtOnce));
            let (good, bad) = (members(signer), nobodys(signer));
            let valid = what.by(&w, &zoe, &bobs, &good.each_ref(), at(8) + 23 * HOUR);
            let not = what.by(&w, &zoe, &bobs, &bad.each_ref(), at(8) + 23 * HOUR);
            cases.push((kind, and(with(&good), &[&bobs]), valid, Later));
            let before = and(with(&bad), &[&bobs]);
            cases.push((kind, before.clone(), not.clone(), Never));
            // Bob's own, whatever becomes of what he takes back.
            if let Naming::Sponsorship = what {
                for (before, of) in [(vec![], &on_founding), (before.clone(), &not)] {
                    let body = SponsorshipWithdrawal {
                        sponsorship: of.0.id(),
                    };
                    let gone = sign(signer, CommunityBody::SponsorshipWithdrawal(body), now);
                    cases.push(("its withdrawal", and(before, &[of]), gone, AtOnce));
                }
            }
        }
        // Jo is a member, and Jimmy isn't.
        for (by, earns) in [(&w.jo, AtOnce), (&w.jimmy, Never)] {
            let taken: Sent = recognizes(&w.alice, &w, by, founding(), at(8)).into();
            let recognition = taken.0.id();
            let accepts = CommunityBody::WriterAcceptance(WriterAcceptance { recognition });
            let resigns = CommunityBody::WriterResignation(WriterResignation { recognition });
            for (what, body) in [("accepting", accepts), ("resigning", resigns)] {
                cases.push((what, vec![taken.clone()], sign(by, body, now), earns));
            }
        }

        // What says nothing of its signer.
        let nominates = |by: &SecretKey| {
            let subject = w.jimmy.public();
            sign(by, CommunityBody::Nomination(Nomination { subject }), at(8))
        };
        let (kims_choice, zoes_choice) = (nominates(&w.kim), nominates(&zoe));
        cases.push(("a member's nomination", vec![], kims_choice.clone(), AtOnce));
        let gone = deletes(&w.kim, &kims_choice);
        cases.push(("its delete", vec![kims_choice], gone, AtOnce));
        let hers = vec![Sent::from(nobodys(&zoe)[0].clone())];
        cases.push((
            "one by someone not known yet",
            hers.clone(),
            zoes_choice.clone(),
            Never,
        ));
        let gone = deletes(&zoe, &zoes_choice);
        cases.push(("its delete", and(hers, &[&zoes_choice]), gone, Never));
        for (by, earns) in [(&w.kim, AtOnce), (&zoe, Never)] {
            let left = MembershipWithdrawal { after: None };
            let left = sign(by, CommunityBody::MembershipWithdrawal(left), at(7));
            let back = MembershipReactivation {
                withdrawal: left.0.id(),
            };
            let back = sign(
                by,
                CommunityBody::MembershipReactivation(back),
                at(8) + HOUR,
            );
            cases.push(("leaving", vec![], left.clone(), earns));
            cases.push(("coming back", vec![left], back, earns));
        }

        // Deletes of notes, one before its note is here.
        cases.push((
            "the delete of a note",
            vec![kims.clone()],
            deletes(&w.kim, &kims),
            AtOnce,
        ));
        cases.push((
            "one that comes first",
            vec![],
            deletes(&w.kim, &kims),
            AtOnce,
        ));
        let remark = CommunityBody::FixtureRemark(FixtureRemark {
            thread: kims.0.id(),
            parent: kims.0.id(),
            evidence: Vec::new(),
            label: String::new(),
        });
        let remark = sign(&zoe, remark, now);
        cases.push(("a remark", vec![kims.clone()], remark, AtOnce));
        let founded = Sent::from(w.found.clone());
        cases.push(("the founding record", vec![], founded.clone(), AtOnce));

        let mallory = key(63);
        // Each has a store of its own: a copy, which is made much quicker.
        let made = [node(&w), open()].map(|(dir, _)| dir);
        for (name, before, sent, earns) in &cases {
            let made = &made[usize::from(sent.0.id() == founded.0.id())];
            let dir = tempfile::tempdir().unwrap();
            let store = dir.path().join("t.db");
            std::fs::copy(made.path().join("t.db"), &store).unwrap();
            let db = Db::open(&store).unwrap();
            for sent in before {
                take(&db, sent, None, now).unwrap();
            }
            let stored = serves(&db, &c, &mallory, &[sent], now);
            assert_eq!(stored, [true], "{name}");
            let whole = on(day_of(now), &[&key_of(&w, &[&zoe, &nora], sent)]);
            let due = |is_work: bool| if is_work { whole.clone() } else { none() };
            assert_eq!(work_of(&db, &mallory), due(*earns == AtOnce), "{name}");
            for later in [now + 1, now + osp_proto::work::CHECK_WAIT_MS] {
                round(&db, &c, later);
                assert_eq!(
                    work_of(&db, &mallory),
                    due(*earns != Never),
                    "{name}, later"
                );
            }
        }
    }

    /// A founder keeps the office when their standing ends, and what they sign
    /// is taken all the same: a closure, a reopening, and the delete of a
    /// record that isn't here. It's work if they were a member at its date.
    /// Alice's founding standing is over by day 46. Kim's and Jo's vouchers of
    /// day 20 count for her until day 50.
    #[test]
    fn what_a_founder_signs_is_work_while_they_have_standing() {
        let w = world();
        let now = at(46);
        let signs = |body, at| Sent::from(sign_at(&w.alice, Some(w.c), body, at));
        let thread = thread_id(&w.c, &ObjectId::of(b"a post"));
        let closed = ThreadClosure {
            thread,
            after: None,
        };
        let closed = signs(CommunityBody::ThreadClosure(closed), now);
        let reopened = ThreadReopening {
            closure: closed.0.id(),
        };
        let reopened = signs(CommunityBody::ThreadReopening(reopened), now + 1);
        let gone = CommunityDelete::own(ObjectId::of(b"a note"));
        let gone = signs(CommunityBody::Delete(gone), now);
        for (before, signed) in [
            (vec![], &closed),
            (vec![&closed], &reopened),
            (vec![], &gone),
        ] {
            for vouched in [false, true] {
                let (_dir, db) = node(&w);
                let vouchers = [&w.kim, &w.jo].map(|by| voucher(by, w.c, &w.alice, &[], 20));
                for voucher in vouchers.into_iter().filter(|_| vouched) {
                    take(&db, &voucher.into(), None, now).unwrap();
                }
                for sent in &before {
                    take(&db, sent, None, now).unwrap();
                }
                round(&db, &w.c, now);
                assert_eq!(serves(&db, &w.c, &key(63), &[signed], now), [true]);
                let due = if vouched {
                    on(day_of(now), &[&w.alice])
                } else {
                    none()
                };
                assert_eq!(work_of(&db, &key(63)), due, "vouched for: {vouched}");
            }
        }
    }

    /// It's the signer's standing at the record's date that counts, to the
    /// moment it ends. Kim is a founding member, and nobody vouches for her.
    #[test]
    fn a_signers_standing_counts_until_it_ends() {
        let w = world();
        let until = osp_proto::standing::founding_until(&w.c, &w.kim.public(), at(0));
        for (at, is_work) in [(until - 1, true), (until, false)] {
            let (_dir, db) = node(&w);
            let left = CommunityBody::MembershipWithdrawal(MembershipWithdrawal { after: None });
            let left: Sent = sign_at(&w.kim, Some(w.c), left, at).into();
            // It comes a day later.
            let now = at + DAY_MS;
            assert_eq!(serves(&db, &w.c, &key(63), &[&left], now), [true]);
            let due = if is_work {
                on(day_of(now), &[&w.kim])
            } else {
                none()
            };
            assert_eq!(work_of(&db, &key(63)), due, "at {at}, until {until}");
        }
    }

    /// The key that signed `sent`.
    fn key_of(w: &World, others: &[&SecretKey], sent: &Sent) -> SecretKey {
        let all = [&w.alice, &w.bob, &w.kim, &w.jo, &w.jimmy, &w.mallory];
        let mut all = all.into_iter().chain(others.iter().copied());
        let signed = |k: &&SecretKey| k.public() == sent.0.signer();
        all.find(signed).unwrap().clone()
    }
}
