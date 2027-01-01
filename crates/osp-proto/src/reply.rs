//! Replies in a community's threads (ADR 0049, 6.2): the record, its
//! text, and the rules every node reads them by.
//!
//! Kim answers Alice's post in Gardeners, or answers Jo's answer to it.
//! Her node signs a **reply**: a small record that names the thread, the
//! reply it's under if any, her declaration of taking part, and what
//! shows she may write text. The text isn't in it. The record commits to
//! it with `BLAKE3(salt ‖ text)`, and the text and its salt travel
//! beside it (6.0b), so her delete takes the text and the salt from
//! every node and leaves the record, a placeholder under which the
//! thread keeps its shape.
//!
//! **Who may reply** is anyone who subscribed: the reply names its
//! author's declaration, by the same identity in the same community,
//! dated at or before it.
//!
//! **What it may carry** is read from the reply itself, at its own signed
//! date ([`Standing`]):
//!
//! | Its basis shows | It may carry | A day's limit |
//! | --- | --- | --- |
//! | Nothing: it names no basis | Emoji ([`crate::emoji`]) | 10 |
//! | One valid voucher for its author | Text | 10 |
//! | A recognized member | Text | 100 |
//!
//! That isn't a standing: nothing is derived or kept about Kim, and it
//! gives her no right but this one. The basis is checked as a voucher's
//! issuer basis is ([`standing::basis_shows`]), and stays checked: a
//! voucher that expires later, or its author leaving, changes nothing for
//! a reply signed while the voucher was valid.
//!
//! A reaction is an emoji reply, drawn on what it answers. There is no
//! other record for one.

use anyhow::{Result, ensure};
use iroh_base::PublicKey;
use serde::{Deserialize, Serialize};

use crate::community::{CommunityBody, CommunityId, CommunityRecord, ThreadId};
use crate::emoji::{MAX_EMOJI_BYTES, emoji_only};
use crate::object::ObjectId;
use crate::standing::{self, BasisShows, DAY_MS, Evidence, IssuerBasis};
use crate::types::MAX_REPLY_BYTES;

/// Largest text of a reply whose basis opens text, in bytes: an ordinary
/// reply's (ADR 0028).
pub const MAX_TEXT_BYTES: usize = MAX_REPLY_BYTES;
/// The salt hashed with a reply's text, in bytes.
pub const SALT_BYTES: usize = 16;
/// Replies a node holds from one author in one community for one UTC day
/// of their signed dates, whatever they stand on (provisional).
pub const REPLIES_A_DAY: usize = 100;
/// Of those, the most that stand on less than a recognized member's
/// basis, emoji and text together (provisional).
pub const NEWCOMER_REPLIES_A_DAY: usize = 10;
/// A node doesn't take a reply dated further ahead of its clock than
/// this, so nobody spends tomorrow's allowance today.
pub const AHEAD_MS: i64 = 10 * 60 * 1000;
/// How far back a node lists a community's discussion from when it
/// subscribes: its horizon (6.0c; provisional).
pub const HORIZON_MS: i64 = 30 * DAY_MS;
/// Largest reply record, in bytes. One that names eight vouchers is about
/// 1,100.
pub const MAX_REPLY_RECORD_BYTES: usize = 2 * 1024;

crate::types::hex_id! {
    /// What a reply commits to its text with: `BLAKE3(salt ‖ text)`.
    TextHash
}

/// Its author answers in `thread`: the post itself, or the reply `parent`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    pub thread: ThreadId,
    /// The reply it answers. Absent when it answers the post.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ObjectId>,
    /// Its author's participation declaration in this community.
    pub declaration: ObjectId,
    /// What lets it carry text: founding standing, or vouchers for its
    /// author, as a voucher names its issuer's. Absent on an emoji reply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<IssuerBasis>,
    pub text: TextHash,
    /// Its author agreed, for this community and after being told what a
    /// profile holds, that nodes here pass their profile on among
    /// themselves (ADR 0047, amended 2027-01-01). Absent means no: a node
    /// never fills it in by itself. Nothing else about a reply is read
    /// from it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub profile: bool,
}

/// A reply's text, as it travels beside the record and is kept with it
/// until its author takes it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyText {
    /// [`SALT_BYTES`] random bytes, in hexadecimal. It goes with the text,
    /// so the hash left in a deleted reply's record can't confirm a
    /// guess.
    pub salt: String,
    pub text: String,
}

impl ReplyText {
    /// `text` under a salt of `salt`'s bytes.
    pub fn new(salt: [u8; SALT_BYTES], text: impl Into<String>) -> Self {
        ReplyText {
            salt: data_encoding::HEXLOWER.encode(&salt),
            text: text.into(),
        }
    }

    /// What a reply that carries this text commits to.
    pub fn hash(&self) -> Result<TextHash> {
        let salt = data_encoding::HEXLOWER_PERMISSIVE
            .decode(self.salt.as_bytes())
            .ok()
            .filter(|s| s.len() == SALT_BYTES);
        let Some(salt) = salt else {
            anyhow::bail!("a reply's salt is {SALT_BYTES} bytes in hexadecimal");
        };
        let mut h = blake3::Hasher::new();
        h.update(&salt);
        h.update(self.text.as_bytes());
        Ok(TextHash::from_bytes(*h.finalize().as_bytes()))
    }

    /// The bytes it takes of a node's room.
    pub fn bytes(&self) -> usize {
        self.salt.len() + self.text.len()
    }
}

/// Field checks that need only the record itself.
pub(crate) fn check_record(record: &CommunityRecord) -> Result<()> {
    if let CommunityBody::Reply(r) = &record.body {
        crate::governance::parse_time(&record.published, "`published`")?;
        if let Some(basis) = &r.basis {
            standing::check_basis_naming(basis, 1)?;
        }
        ensure!(
            r.parent != Some(r.declaration),
            "a reply answers a reply, not a declaration"
        );
    }
    Ok(())
}

/// What the rules read of a reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyFacts {
    pub id: ObjectId,
    pub community: CommunityId,
    pub author: PublicKey,
    /// From the signed record, never clamped to when a node got it.
    pub published_ms: i64,
    pub thread: ThreadId,
    pub parent: Option<ObjectId>,
    pub declaration: ObjectId,
    pub basis: Option<IssuerBasis>,
    pub text: TextHash,
    pub profile: bool,
}

impl ReplyFacts {
    pub fn of(id: ObjectId, record: &CommunityRecord) -> Option<Self> {
        let CommunityBody::Reply(r) = &record.body else {
            return None;
        };
        Some(Self {
            id,
            community: record.community?,
            author: record.actor,
            published_ms: crate::parse_rfc3339_ms(&record.published)?,
            thread: r.thread,
            parent: r.parent,
            declaration: r.declaration,
            basis: r.basis.clone(),
            text: r.text,
            profile: r.profile,
        })
    }

    /// The UTC day of its signed date, which its author's limit is
    /// counted in.
    pub fn day(&self) -> i64 {
        self.published_ms.div_euclid(DAY_MS)
    }

    /// What it must be shown to stand on, read from its own basis at its
    /// own date.
    pub fn standing(&self, evidence: &impl Evidence) -> Shown {
        let Some(basis) = &self.basis else {
            return Shown::As(Standing::Newcomer);
        };
        match standing::basis_shows(&self.author, self.published_ms, basis, evidence) {
            BasisShows::Member => Shown::As(Standing::Member),
            BasisShows::Vouched => Shown::As(Standing::Vouched),
            BasisShows::Nothing(why) => Shown::Fails(why),
            BasisShows::Unknown { undecided } => Shown::Unknown { undecided },
        }
    }

    /// Whether `declaration` is the one it names and lets its author
    /// reply: a participation declaration by the same identity in the
    /// same community, dated at or before it.
    pub fn declared_by(&self, declaration: &CommunityRecord, declaration_id: ObjectId) -> bool {
        declaration_id == self.declaration
            && matches!(declaration.body, CommunityBody::Participation(_))
            && declaration.actor == self.author
            && declaration.community == Some(self.community)
            && crate::parse_rfc3339_ms(&declaration.published)
                .is_some_and(|d| d <= self.published_ms)
    }

    /// Whether `parent` is a reply it may sit under: the one it names, in
    /// the same thread and community, and not dated after it.
    pub fn sits_under(&self, parent: &ReplyFacts) -> bool {
        self.parent == Some(parent.id)
            && parent.thread == self.thread
            && parent.community == self.community
            && parent.published_ms <= self.published_ms
    }

    /// Whether `beside` is its text and fits what it stands on: the hash
    /// it commits to, then emoji within [`MAX_EMOJI_BYTES`] for a reply
    /// with no basis, and text within [`MAX_TEXT_BYTES`] for any other.
    pub fn carries(&self, beside: &ReplyText, standing: Standing) -> Result<()> {
        ensure!(
            beside.hash()? == self.text,
            "the text beside a reply isn't the text it commits to"
        );
        match standing {
            Standing::Newcomer => {
                ensure!(
                    beside.text.len() <= MAX_EMOJI_BYTES,
                    "an emoji reply is longer than {MAX_EMOJI_BYTES} bytes"
                );
                ensure!(
                    emoji_only(&beside.text),
                    "a reply that names no basis carries emoji and nothing else"
                );
            }
            Standing::Vouched | Standing::Member => {
                ensure!(
                    beside.text.len() <= MAX_TEXT_BYTES,
                    "a reply is longer than {MAX_TEXT_BYTES} bytes"
                );
                ensure!(!beside.text.trim().is_empty(), "a reply says something");
            }
        }
        Ok(())
    }
}

/// What a reply stands on: read from the reply, the same on every node,
/// and fixed for as long as the reply is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// It names no basis: emoji only.
    Newcomer,
    /// One member's node vouched for its author's: text.
    Vouched,
    /// A recognized member at its date.
    Member,
}

impl Standing {
    /// Whether the reply is a member's: counted in the members' part of
    /// discussion's room, and work to carry (6.0d, 6.0i).
    pub fn member(self) -> bool {
        self == Standing::Member
    }

    /// As stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Standing::Newcomer => "newcomer",
            Standing::Vouched => "vouched",
            Standing::Member => "member",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "newcomer" => Some(Standing::Newcomer),
            "vouched" => Some(Standing::Vouched),
            "member" => Some(Standing::Member),
            _ => None,
        }
    }
}

/// What a node holds of one author's replies in one community for one UTC
/// day of their signed dates, deleted ones among them (6.0e, as decided
/// on 2026-12-29). Two counters, and neither starts over when the author
/// becomes a recognized member during the day: each reply is counted by
/// what it stands on itself, its own basis at its own signed date.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DayHeld {
    /// All of them.
    pub all: usize,
    /// Those that don't stand on a recognized member's basis.
    pub newcomers: usize,
}

impl DayHeld {
    /// Whether the day has a place for one more reply standing on
    /// `standing`: [`REPLIES_A_DAY`] in all, and of them
    /// [`NEWCOMER_REPLIES_A_DAY`] that aren't a member's. It doesn't
    /// depend on the order the held replies came in, so an author who
    /// signs within both has every reply taken by every node.
    pub fn has_place(self, standing: Standing) -> bool {
        self.all < REPLIES_A_DAY && (standing.member() || self.newcomers < NEWCOMER_REPLIES_A_DAY)
    }

    /// Whether the day has no place left for a reply, whatever it stands
    /// on.
    pub fn full(self) -> bool {
        self.all >= REPLIES_A_DAY
    }

    /// Whether the day has a place left for a member's reply and for no
    /// other.
    pub fn members_only(self) -> bool {
        !self.full() && self.newcomers >= NEWCOMER_REPLIES_A_DAY
    }
}

/// What a reply's basis showed ([`ReplyFacts::standing`]). The third is
/// not the second: missing proof is unknown, not invalid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    As(Standing),
    /// It fails with everything it names known: the reply is refused.
    Fails(String),
    /// Proof is missing: the reply is unknown here until it comes.
    Unknown {
        undecided: Vec<ObjectId>,
    },
}

#[cfg(all(test, feature = "community-fixtures"))]
mod tests {
    use std::collections::HashMap;

    use iroh_base::SecretKey;

    use super::*;
    use crate::standing::{Verdict, VoucherFacts};

    const T0: i64 = 1_796_083_200_000;

    fn key(n: u8) -> SecretKey {
        SecretKey::from_bytes(&[n; 32])
    }

    fn id(n: u8) -> ObjectId {
        ObjectId::from_bytes([n; 32])
    }

    fn at(ms: i64) -> String {
        crate::rfc3339_from_ms(ms as u64)
    }

    fn community() -> CommunityId {
        CommunityId::of_founding(id(200))
    }

    fn reply(by: &SecretKey, basis: Option<IssuerBasis>, text: &ReplyText, ms: i64) -> ReplyFacts {
        let record = CommunityRecord {
            actor: by.public(),
            published: at(ms),
            community: Some(community()),
            body: CommunityBody::Reply(Reply {
                thread: ThreadId::from_bytes([7; 32]),
                parent: None,
                declaration: id(100),
                basis,
                text: text.hash().unwrap(),
                profile: false,
            }),
        };
        record.check_limits().unwrap();
        ReplyFacts::of(id(1), &record).unwrap()
    }

    fn says(text: &str) -> ReplyText {
        ReplyText::new([9; SALT_BYTES], text)
    }

    #[derive(Default)]
    struct Held {
        vouchers: HashMap<ObjectId, (VoucherFacts, Option<Verdict>)>,
        founding: HashMap<PublicKey, (i64, i64)>,
    }

    impl Held {
        fn valid(&mut self, n: u8, issuer: &SecretKey, subject: &SecretKey, ms: i64) -> ObjectId {
            self.verdict(n, issuer, subject, ms, Some(Verdict::Valid))
        }

        fn verdict(
            &mut self,
            n: u8,
            issuer: &SecretKey,
            subject: &SecretKey,
            ms: i64,
            verdict: Option<Verdict>,
        ) -> ObjectId {
            let facts = VoucherFacts {
                id: id(n),
                issuer: issuer.public(),
                subject: subject.public(),
                published_ms: ms,
                basis: IssuerBasis::Founding,
            };
            self.vouchers.insert(id(n), (facts, verdict));
            id(n)
        }
    }

    impl Evidence for Held {
        fn voucher(&self, id: &ObjectId) -> Option<VoucherFacts> {
            self.vouchers.get(id).map(|(v, _)| v.clone())
        }
        fn admitted(&self, _: &VoucherFacts) -> bool {
            true
        }
        fn founding(&self, identity: &PublicKey) -> Option<(i64, i64)> {
            self.founding.get(identity).copied()
        }
        fn kept(&self, id: &ObjectId) -> Option<Verdict> {
            self.vouchers.get(id).and_then(|(_, v)| v.clone())
        }
    }

    fn vouchers(ids: &[ObjectId]) -> Option<IssuerBasis> {
        Some(IssuerBasis::Vouchers {
            vouchers: ids.to_vec(),
        })
    }

    /// ADR 0049, 6.2: what a reply stands on is read from its own basis.
    /// Kim names nothing and is a newcomer. With one valid voucher from
    /// Alice's node she's vouched for, and with Bob's as well a member.
    /// Two vouchers from Alice alone are one issuer.
    #[test]
    fn a_reply_stands_on_what_its_basis_names() {
        let (alice, bob, kim) = (key(1), key(2), key(3));
        let mut held = Held::default();
        let a = held.valid(11, &alice, &kim, T0);
        let b = held.valid(12, &bob, &kim, T0 + 1);
        let a2 = held.valid(13, &alice, &kim, T0 + 2);
        let t = T0 + DAY_MS;
        let text = says("Hello");
        let shown = |basis| reply(&kim, basis, &text, t).standing(&held);
        assert_eq!(shown(None), Shown::As(Standing::Newcomer));
        assert_eq!(shown(vouchers(&[a])), Shown::As(Standing::Vouched));
        assert_eq!(shown(vouchers(&[a, b])), Shown::As(Standing::Member));
        assert_eq!(shown(vouchers(&[a, a2])), Shown::As(Standing::Vouched));
        // A founder's, while her founding standing lasts.
        held.founding.insert(alice.public(), (T0, T0 + 30 * DAY_MS));
        let founder = |ms| reply(&alice, Some(IssuerBasis::Founding), &text, ms).standing(&held);
        assert_eq!(founder(t), Shown::As(Standing::Member));
        assert!(matches!(founder(T0 + 31 * DAY_MS), Shown::Fails(_)));
        assert!(matches!(
            reply(&kim, Some(IssuerBasis::Founding), &text, t).standing(&held),
            Shown::Fails(_)
        ));
    }

    /// A reply is judged at its own signed date: a voucher that has
    /// expired since still shows what it showed, one that expired before
    /// the reply's date shows nothing, and so does one dated at or after
    /// it, or for someone else.
    #[test]
    fn a_reply_is_judged_at_its_own_date() {
        let (alice, kim, jo) = (key(1), key(3), key(7));
        let mut held = Held::default();
        let a = held.valid(11, &alice, &kim, T0);
        let text = says("Hello");
        let shown = |by: &SecretKey, ms| reply(by, vouchers(&[a]), &text, ms).standing(&held);
        // Day 29, read whenever: the voucher was valid then.
        assert_eq!(shown(&kim, T0 + 29 * DAY_MS), Shown::As(Standing::Vouched));
        // Day 30: it had expired.
        assert!(matches!(shown(&kim, T0 + 30 * DAY_MS), Shown::Fails(_)));
        // Dated at the voucher's own date, or before it.
        assert!(matches!(shown(&kim, T0), Shown::Fails(_)));
        assert!(matches!(shown(&kim, T0 - 1), Shown::Fails(_)));
        // Jo names Kim's voucher.
        assert!(matches!(shown(&jo, T0 + DAY_MS), Shown::Fails(_)));
    }

    /// Missing proof is unknown, not invalid, and the answer waits for
    /// all of it: with one voucher valid and the other not yet walked the
    /// reply isn't a vouched one meanwhile, since it would be a member's
    /// on a node that knows both. With two issuers valid, a third named
    /// voucher that isn't here changes nothing.
    #[test]
    fn missing_proof_is_unknown_and_never_the_lesser_answer() {
        let (alice, bob, carol, kim) = (key(1), key(2), key(4), key(3));
        let mut held = Held::default();
        let a = held.valid(11, &alice, &kim, T0);
        let b = held.verdict(12, &bob, &kim, T0, None);
        let c = held.valid(14, &carol, &kim, T0);
        let refused = held.verdict(
            15,
            &bob,
            &kim,
            T0,
            Some(Verdict::Refused("its issuer wasn't a member".into())),
        );
        let absent = id(99);
        let t = T0 + DAY_MS;
        let text = says("Hello");
        let shown = |ids: &[ObjectId]| reply(&kim, vouchers(ids), &text, t).standing(&held);
        assert_eq!(shown(&[a, b]), Shown::Unknown { undecided: vec![b] });
        assert_eq!(
            shown(&[a, absent]),
            Shown::Unknown {
                undecided: vec![absent]
            }
        );
        assert_eq!(shown(&[a, c, absent]), Shown::As(Standing::Member));
        // A refused voucher is known: it counts for nothing.
        assert_eq!(shown(&[a, refused]), Shown::As(Standing::Vouched));
        assert!(matches!(shown(&[refused]), Shown::Fails(_)));
    }

    /// What a reply may carry: its own text and no other; emoji within
    /// 128 bytes with no basis; text within 4,000 bytes with one.
    #[test]
    fn a_reply_carries_what_it_stands_on_allows() {
        let kim = key(3);
        let thumbs = says("👍");
        let r = reply(&kim, None, &thumbs, T0);
        r.carries(&thumbs, Standing::Newcomer).unwrap();
        // Another text, or the same text under another salt.
        assert!(r.carries(&says("👎"), Standing::Newcomer).is_err());
        let salted = ReplyText::new([8; SALT_BYTES], "👍");
        assert!(r.carries(&salted, Standing::Newcomer).is_err());
        let bad_salt = ReplyText {
            salt: "09".into(),
            text: "👍".into(),
        };
        assert!(bad_salt.hash().is_err());

        // Words need a basis, and so does an emoji reply past 128 bytes.
        let words = says("Looks like blight");
        let r = reply(&kim, None, &words, T0);
        assert!(r.carries(&words, Standing::Newcomer).is_err());
        r.carries(&words, Standing::Vouched).unwrap();
        r.carries(&words, Standing::Member).unwrap();
        let many = says(&"👍".repeat(33));
        assert_eq!(many.text.len(), 132);
        let r = reply(&kim, None, &many, T0);
        assert!(r.carries(&many, Standing::Newcomer).is_err());
        r.carries(&many, Standing::Vouched).unwrap();
        let most = says(&"👍".repeat(32));
        reply(&kim, None, &most, T0)
            .carries(&most, Standing::Newcomer)
            .unwrap();

        // 4,000 bytes and no more, and something said.
        let long = says(&"a".repeat(MAX_TEXT_BYTES));
        reply(&kim, None, &long, T0)
            .carries(&long, Standing::Member)
            .unwrap();
        let longer = says(&"a".repeat(MAX_TEXT_BYTES + 1));
        assert!(
            reply(&kim, None, &longer, T0)
                .carries(&longer, Standing::Member)
                .is_err()
        );
        let blank = says(" \n ");
        assert!(
            reply(&kim, None, &blank, T0)
                .carries(&blank, Standing::Member)
                .is_err()
        );
    }

    /// A basis may name one voucher and at most eight, none twice.
    #[test]
    fn a_replys_basis_names_one_to_eight_vouchers() {
        let kim = key(3);
        let text = says("Hello");
        let record = |ids: Vec<ObjectId>| CommunityRecord {
            actor: kim.public(),
            published: at(T0),
            community: Some(community()),
            body: CommunityBody::Reply(Reply {
                thread: ThreadId::from_bytes([7; 32]),
                parent: None,
                declaration: id(100),
                basis: Some(IssuerBasis::Vouchers { vouchers: ids }),
                text: text.hash().unwrap(),
                profile: false,
            }),
        };
        assert!(record(vec![]).check_limits().is_err());
        record(vec![id(1)]).check_limits().unwrap();
        record((1..=8).map(id).collect()).check_limits().unwrap();
        assert!(record((1..=9).map(id).collect()).check_limits().is_err());
        assert!(record(vec![id(1), id(1)]).check_limits().is_err());
    }

    /// Who may reply, and under what: the declaration is its author's, in
    /// its community, dated at or before it; the parent is in its thread
    /// and community and not dated after it.
    #[test]
    fn a_reply_names_its_authors_declaration_and_a_parent_in_its_thread() {
        let (kim, jo) = (key(3), key(7));
        let text = says("👍");
        let r = reply(&kim, None, &text, T0 + 10);
        let declared = |by: &SecretKey, community, ms| CommunityRecord {
            actor: by.public(),
            published: at(ms),
            community: Some(community),
            body: CommunityBody::Participation(Default::default()),
        };
        let here = community();
        let other = CommunityId::of_founding(id(201));
        assert!(r.declared_by(&declared(&kim, here, T0 + 10), id(100)));
        assert!(!r.declared_by(&declared(&kim, here, T0 + 11), id(100)));
        assert!(!r.declared_by(&declared(&jo, here, T0), id(100)));
        assert!(!r.declared_by(&declared(&kim, other, T0), id(100)));
        assert!(!r.declared_by(&declared(&kim, here, T0), id(101)));

        let mut under = r.clone();
        under.id = id(2);
        under.parent = Some(r.id);
        assert!(under.sits_under(&r));
        let mut later = r.clone();
        later.published_ms += 1;
        assert!(!under.sits_under(&later));
        let mut elsewhere = r.clone();
        elsewhere.thread = ThreadId::from_bytes([8; 32]);
        assert!(!under.sits_under(&elsewhere));
        let mut another = r.clone();
        another.id = id(3);
        assert!(!under.sits_under(&another));
    }

    /// 6.0e as decided on 2026-12-29: a hundred replies a day in all, at
    /// most ten of them not a member's, each counted by what it stands on
    /// itself. A day signed within both is taken whole in every order,
    /// becoming a member starts neither count over, and a day signed past
    /// either is never held past it.
    #[test]
    fn a_days_two_counts_dont_depend_on_the_order_of_arrival() {
        use Standing::{Member, Newcomer, Vouched};

        /// What a node holds of `replies` offered in that order.
        fn taken(replies: &[Standing]) -> (DayHeld, usize) {
            let (mut held, mut not_held) = (DayHeld::default(), 0);
            for standing in replies {
                if held.has_place(*standing) {
                    held.all += 1;
                    held.newcomers += usize::from(!standing.member());
                } else {
                    not_held += 1;
                }
            }
            (held, not_held)
        }
        /// The same replies in a few other orders: reversed, members
        /// first, members last, and dealt alternately from both ends.
        fn orders(day: &[Standing]) -> Vec<Vec<Standing>> {
            let reversed: Vec<Standing> = day.iter().rev().copied().collect();
            let mut members_first = day.to_vec();
            members_first.sort_by_key(|s| !s.member());
            let mut members_last = day.to_vec();
            members_last.sort_by_key(|s| s.member());
            let mut dealt = Vec::new();
            let (mut front, mut back) = (0, day.len());
            while front < back {
                dealt.push(day[front]);
                front += 1;
                if front < back {
                    back -= 1;
                    dealt.push(day[back]);
                }
            }
            vec![day.to_vec(), reversed, members_first, members_last, dealt]
        }
        let day = |parts: &[(Standing, usize)]| -> Vec<Standing> {
            parts
                .iter()
                .flat_map(|(standing, n)| std::iter::repeat_n(*standing, *n))
                .collect()
        };

        // Pam's day 3 of the exploratory round: five as a vouched
        // newcomer, then a member, and nine more.
        // Vouched in the morning, a member from noon: ten and ninety.
        // A member who lapses during the day: ninety-five, then five.
        // Emoji, then a voucher, then two: three, seven, ninety.
        let within = [
            day(&[(Vouched, 5), (Member, 9)]),
            day(&[(Vouched, 10), (Member, 90)]),
            day(&[(Member, 95), (Vouched, 5)]),
            day(&[(Newcomer, 3), (Vouched, 7), (Member, 90)]),
            day(&[(Member, 100)]),
            day(&[(Newcomer, 10)]),
        ];
        for signed in &within {
            for order in orders(signed) {
                let (held, not_held) = taken(&order);
                assert_eq!((held.all, not_held), (signed.len(), 0), "{order:?}");
            }
        }

        // Becoming a member starts neither count over: the eleventh that
        // isn't a member's has no place whenever it comes, and neither
        // has the hundred-and-first of any kind.
        let ten = DayHeld {
            all: 10,
            newcomers: 10,
        };
        assert!(!ten.has_place(Vouched) && !ten.has_place(Newcomer));
        assert!(ten.has_place(Member) && ten.members_only() && !ten.full());
        let with_members = DayHeld {
            all: 60,
            newcomers: 10,
        };
        assert!(!with_members.has_place(Vouched) && with_members.has_place(Member));
        let hundred = DayHeld {
            all: 100,
            newcomers: 4,
        };
        assert!(!hundred.has_place(Member) && !hundred.has_place(Newcomer));
        assert!(hundred.full() && !hundred.members_only());
        let members = DayHeld {
            all: 99,
            newcomers: 0,
        };
        assert!(members.has_place(Vouched) && members.has_place(Member));
        assert!(!members.members_only());

        // A day signed past the limits is never held past them, in any
        // order: Mallory's thousand, and a member's surplus of both kinds.
        let past = [
            day(&[(Newcomer, 1000)]),
            day(&[(Vouched, 12), (Member, 95)]),
            day(&[(Member, 150), (Newcomer, 30)]),
        ];
        for signed in &past {
            for order in orders(signed) {
                let (held, _) = taken(&order);
                assert!(held.all <= REPLIES_A_DAY, "{held:?}");
                assert!(held.newcomers <= NEWCOMER_REPLIES_A_DAY, "{held:?}");
            }
        }
    }
}
