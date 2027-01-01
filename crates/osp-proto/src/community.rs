//! Community records (ADR 0045 §2.2).
//!
//! Every record that belongs to a community travels as one payload type,
//! [`Payload::Community`](crate::Payload::Community), with an inner `kind`.
//! The rest of OSP passes these by; only community code reads them.
//!
//! Each kind fixes in code, never in the record, its scope, what it depends
//! on and its size limit, so a record can't claim the wrong scope or leave a
//! dependency out. A kind this build doesn't know is refused when the record
//! is parsed: a node can't check what it doesn't understand, so it doesn't
//! store or pass it on. The `fixture_*` kinds exist only with the
//! `community-fixtures` feature, so a release build refuses them the same way.

use anyhow::{Result, ensure};
use iroh_base::PublicKey;
use serde::{Deserialize, Serialize};

use crate::closing::{self, ThreadClosure, ThreadReopening};
use crate::governance::{
    self, Acceptance, Approval, MAX_REVISION_BYTES, Proposal, Resignation, Revision,
    WithdrawalOfConsent,
};
use crate::object::ObjectId;
use crate::placement::{self, Placement, PlacementWithdrawal, Receipt};
use crate::reply::{self, Reply};
use crate::sponsorship::{self, Sponsorship, SponsorshipWithdrawal};
use crate::standing::{self, MembershipReactivation, MembershipVoucher, MembershipWithdrawal};
use crate::writer::{self, Nomination, WriterAcceptance, WriterRecognition, WriterResignation};

crate::types::hex_id! {
    /// A community's ID: the object ID of its founding record.
    CommunityId
}

crate::types::hex_id! {
    /// A thread's ID: `BLAKE3("osp-thread-v0" ‖ community ID ‖ post ID)`.
    ThreadId
}

impl CommunityId {
    /// The community a founding record founds.
    pub fn of_founding(founding: ObjectId) -> Self {
        Self(*founding.as_bytes())
    }

    /// The founding record's object ID.
    pub fn founding(&self) -> ObjectId {
        ObjectId::from_bytes(self.0)
    }
}

/// The thread a post starts in a community.
pub fn thread_id(community: &CommunityId, post: &ObjectId) -> ThreadId {
    let mut h = blake3::Hasher::new();
    h.update(b"osp-thread-v0");
    h.update(community.as_bytes());
    h.update(post.as_bytes());
    ThreadId(*h.finalize().as_bytes())
}

/// Most members a set commitment can hold. Keeping the count under 2²⁴
/// means its first byte is always zero, which no domain name can contain,
/// so where a domain ends is never in doubt.
pub const MAX_SET_LEN: usize = (1 << 24) - 1;

/// The commitment to a set of 32-byte IDs (identities or object IDs):
/// `BLAKE3("osp-set-v0:" ‖ name ‖ count as 4 bytes big-endian ‖ IDs sorted)`.
///
/// `name` says what the set is (`electorate`, `roster`), so one set's hash
/// can never pass for another's. It is lowercase letters and underscores
/// only. A set with the same ID twice is an error, not quietly deduplicated:
/// a duplicate means the code building it is wrong.
pub fn set_commitment(name: &str, ids: impl IntoIterator<Item = [u8; 32]>) -> Result<[u8; 32]> {
    ensure!(
        !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
        "a set's name is lowercase letters and underscores, not {name:?}"
    );
    let mut ids: Vec<[u8; 32]> = ids.into_iter().collect();
    ensure!(
        ids.len() <= MAX_SET_LEN,
        "a set holds at most {MAX_SET_LEN} IDs"
    );
    ids.sort_unstable();
    ensure!(
        ids.windows(2).all(|w| w[0] != w[1]),
        "the {name} set holds the same ID twice"
    );
    let mut h = blake3::Hasher::new();
    h.update(b"osp-set-v0:");
    h.update(name.as_bytes());
    h.update(&(ids.len() as u32).to_be_bytes());
    for id in &ids {
        h.update(id);
    }
    Ok(*h.finalize().as_bytes())
}

/// Which part of a community a record belongs to. Rights and sync order go
/// by scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Discovery,
    Content,
    /// Replies and their deletes (ADR 0049, 6.0f). No kind is in it before
    /// stage 6.2 but the tests' `fixture_remark`.
    Discussion,
    Membership,
    Moderation,
    Administration,
}

impl Scope {
    /// Its name, as stored and sent.
    pub fn as_str(&self) -> &'static str {
        match self {
            Scope::Discovery => "discovery",
            Scope::Content => "content",
            Scope::Discussion => "discussion",
            Scope::Membership => "membership",
            Scope::Moderation => "moderation",
            Scope::Administration => "administration",
        }
    }

    /// The scope with this name, if there is one.
    pub fn from_name(name: &str) -> Option<Scope> {
        Self::SYNC_ORDER.into_iter().find(|s| s.as_str() == name)
    }

    /// The order a node pulls a community in (ADR 0045 §2.4): governance
    /// first, because everything else is checked against it, and moderation
    /// before content, so a removal lands before what it removes is shown.
    /// Discussion comes after content, which holds what it's said under
    /// (ADR 0049, 6.0f).
    pub const SYNC_ORDER: [Scope; 6] = [
        Scope::Administration,
        Scope::Moderation,
        Scope::Membership,
        Scope::Content,
        Scope::Discussion,
        Scope::Discovery,
    ];
}

/// A kind's scope: fixed, or for a delete, its target's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KindScope {
    Is(Scope),
    /// The scope of the record with this ID.
    SameAs(ObjectId),
}

/// Size limit of a community record unless its kind says otherwise.
pub const MAX_RECORD_BYTES: usize = 16 * 1024;
/// Size limit of a founding record, which holds the community's rules.
pub const MAX_FOUNDING_BYTES: usize = 64 * 1024;

/// A record in a community.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommunityRecord {
    pub actor: PublicKey,
    pub published: String,
    /// Absent only on a founding record, which keeps its own ID out of its
    /// bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub community: Option<CommunityId>,
    pub body: CommunityBody,
}

/// What a community record says, tagged by `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommunityBody {
    Delete(CommunityDelete),
    Participation(Participation),
    Withdrawal(Withdrawal),
    // Governance (ADR 0050 §7.1).
    Proposal(Proposal),
    Approval(Approval),
    Acceptance(Acceptance),
    WithdrawalOfConsent(WithdrawalOfConsent),
    Resignation(Resignation),
    Revision(Revision),
    // Standing (ADR 0048 §5.2).
    MembershipVoucher(MembershipVoucher),
    // Leaving and rejoining recognized membership (ADR 0048 §5.3).
    MembershipWithdrawal(MembershipWithdrawal),
    MembershipReactivation(MembershipReactivation),
    // Writer (ADR 0048 §5.4).
    Nomination(Nomination),
    WriterRecognition(WriterRecognition),
    WriterAcceptance(WriterAcceptance),
    WriterResignation(WriterResignation),
    // Sponsorship (ADR 0048 §5.5).
    Sponsorship(Sponsorship),
    SponsorshipWithdrawal(SponsorshipWithdrawal),
    // Placements and their receipts (ADR 0049, 6.1).
    Placement(Placement),
    Receipt(Receipt),
    // Replies in a thread (ADR 0049, 6.2).
    Reply(Reply),
    // Taking a post out of a community, and closing a thread (ADR 0049,
    // 6.3).
    PlacementWithdrawal(PlacementWithdrawal),
    ThreadClosure(ThreadClosure),
    ThreadReopening(ThreadReopening),
    #[cfg(feature = "community-fixtures")]
    FixtureFounding(FixtureFounding),
    #[cfg(feature = "community-fixtures")]
    FixtureNote(FixtureNote),
    #[cfg(feature = "community-fixtures")]
    FixtureRemark(FixtureRemark),
}

/// Its author takes back a record of theirs in the community. Only the
/// target's author may (checked against the target, ADR 0045 §2.3).
///
/// One exception (ADR 0049, 6.0g): a delete of a placement may be signed
/// by anyone, if it carries the post's own signed delete as its `proof`.
/// Alice deletes a post with the ordinary delete (ADR 0019), which goes
/// to her followers; any node in the community that holds it carries it
/// here. The proof decides, and nothing about the carrier is read
/// ([`crate::placement::deletes_placement`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommunityDelete {
    pub object: ObjectId,
    /// Absent when the signer wrote the record taken back. Otherwise the
    /// post's own signed delete, for a placement of that post.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<Box<crate::SignedObject>>,
}

impl CommunityDelete {
    /// A record's own author takes it back.
    pub fn own(object: ObjectId) -> Self {
        Self {
            object,
            proof: None,
        }
    }
}

/// Its author subscribes to the community (ADR 0047 §4.1, Doc 36 decision
/// 35): signed by the subscriber's node when they subscribe. A low-cost
/// statement, not Sybil resistance, and it grants nothing. In the membership
/// scope, which is closed: kept on the subscriber's node and served to
/// nobody until stage 6 decides who sees it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Participation {}

/// Its author unsubscribes, naming the participation record they signed on
/// subscribing. Closed as that is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Withdrawal {
    pub declaration: ObjectId,
}

/// A test-only community's founding record. Anyone may write one in a build
/// with `community-fixtures`; no release build can read it.
#[cfg(feature = "community-fixtures")]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FixtureFounding {
    pub name: String,
    /// Who may write `fixture_note`s, and the roster governance revisions
    /// start from (ADR 0050 §7.3).
    pub members: Vec<PublicKey>,
    /// The founders, among the members, standing in for stage 9's founding
    /// election.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub founders: Vec<PublicKey>,
    /// The Writers, among the members, standing in for stage 5's
    /// recognitions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub writers: Vec<PublicKey>,
    /// Identities under discipline, standing in for stage 10's records
    /// (ADR 0048 §5.3): restricted for the community's life. Any identity,
    /// not only members: one can be a member by vouchers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restricted: Vec<PublicKey>,
    /// Free text standing in for a real founding record's rules.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rules: String,
}

/// A post in a test-only community, by one of the members it lists, with
/// files of its own for stage 4's holds (ADR 0047 §4.3).
#[cfg(feature = "community-fixtures")]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FixtureNote {
    pub content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<CommunityMedia>,
}

/// A structure record in a test-only community, standing in for stage
/// 6.2's reply so that sync for discussion (ADR 0049, 6.0f and 6.0g) is
/// tested before replies exist: it sits under `parent` in `thread`, and
/// carries no text, as a reply's text travels beside it (6.0b). Anyone
/// may write one, as anyone with a declaration may reply. Its parent is
/// the thread's top, any record of the community, or a remark in the same
/// thread. `evidence` stands in for the vouchers a reply's basis names:
/// records that must be here before it's taken. What it names is kept
/// with it, and none of it is essential for that (6.0a).
#[cfg(feature = "community-fixtures")]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FixtureRemark {
    pub thread: ObjectId,
    pub parent: ObjectId,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<ObjectId>,
    /// Tells apart two remarks one author signs under one parent with one
    /// date.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

/// Most records a `fixture_remark` names as evidence: as many vouchers as
/// a basis names (ADR 0048).
#[cfg(feature = "community-fixtures")]
pub const MAX_REMARK_EVIDENCE: usize = 8;

/// Where a structure record sits (ADR 0049, 6.0c): its thread, and the
/// record it's under there, which for a record at the top of the
/// discussion is the thread's own top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub thread: ObjectId,
    pub parent: ObjectId,
}

/// A file a community record uses: its hash and size. A node fetches it by
/// hash and checks it against it, so a wrong size only fails the fetch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityMedia {
    pub blob: crate::BlobHash,
    pub size: u64,
}

impl CommunityBody {
    /// The kind's name, as written in `kind`.
    pub fn kind(&self) -> &'static str {
        match self {
            CommunityBody::Delete(_) => "delete",
            CommunityBody::Participation(_) => "participation",
            CommunityBody::Withdrawal(_) => "withdrawal",
            CommunityBody::Proposal(_) => "proposal",
            CommunityBody::Approval(_) => "approval",
            CommunityBody::Acceptance(_) => "acceptance",
            CommunityBody::WithdrawalOfConsent(_) => "withdrawal_of_consent",
            CommunityBody::Resignation(_) => "resignation",
            CommunityBody::Revision(_) => "revision",
            CommunityBody::MembershipVoucher(_) => "membership_voucher",
            CommunityBody::MembershipWithdrawal(_) => "membership_withdrawal",
            CommunityBody::MembershipReactivation(_) => "membership_reactivation",
            CommunityBody::Nomination(_) => "nomination",
            CommunityBody::WriterRecognition(_) => "writer_recognition",
            CommunityBody::WriterAcceptance(_) => "writer_acceptance",
            CommunityBody::WriterResignation(_) => "writer_resignation",
            CommunityBody::Sponsorship(_) => "sponsorship",
            CommunityBody::SponsorshipWithdrawal(_) => "sponsorship_withdrawal",
            CommunityBody::Placement(_) => "placement",
            CommunityBody::Receipt(_) => "receipt",
            CommunityBody::Reply(_) => "reply",
            CommunityBody::PlacementWithdrawal(_) => "placement_withdrawal",
            CommunityBody::ThreadClosure(_) => "thread_closure",
            CommunityBody::ThreadReopening(_) => "thread_reopening",
            #[cfg(feature = "community-fixtures")]
            CommunityBody::FixtureFounding(_) => "fixture_founding",
            #[cfg(feature = "community-fixtures")]
            CommunityBody::FixtureNote(_) => "fixture_note",
            #[cfg(feature = "community-fixtures")]
            CommunityBody::FixtureRemark(_) => "fixture_remark",
        }
    }

    /// Whether this kind founds a community, and so has no `community`.
    pub fn is_founding(&self) -> bool {
        match self {
            CommunityBody::Delete(_)
            | CommunityBody::Participation(_)
            | CommunityBody::Withdrawal(_)
            | CommunityBody::Proposal(_)
            | CommunityBody::Approval(_)
            | CommunityBody::Acceptance(_)
            | CommunityBody::WithdrawalOfConsent(_)
            | CommunityBody::Resignation(_)
            | CommunityBody::Revision(_)
            | CommunityBody::MembershipVoucher(_)
            | CommunityBody::MembershipWithdrawal(_)
            | CommunityBody::MembershipReactivation(_)
            | CommunityBody::Nomination(_)
            | CommunityBody::WriterRecognition(_)
            | CommunityBody::WriterAcceptance(_)
            | CommunityBody::WriterResignation(_)
            | CommunityBody::Sponsorship(_)
            | CommunityBody::SponsorshipWithdrawal(_)
            | CommunityBody::Placement(_)
            | CommunityBody::Receipt(_)
            | CommunityBody::Reply(_)
            | CommunityBody::PlacementWithdrawal(_)
            | CommunityBody::ThreadClosure(_)
            | CommunityBody::ThreadReopening(_) => false,
            #[cfg(feature = "community-fixtures")]
            CommunityBody::FixtureFounding(_) => true,
            #[cfg(feature = "community-fixtures")]
            CommunityBody::FixtureNote(_) => false,
            #[cfg(feature = "community-fixtures")]
            CommunityBody::FixtureRemark(_) => false,
        }
    }

    pub fn scope(&self) -> KindScope {
        match self {
            CommunityBody::Delete(d) => KindScope::SameAs(d.object),
            CommunityBody::Participation(_)
            | CommunityBody::Withdrawal(_)
            | CommunityBody::MembershipVoucher(_)
            | CommunityBody::MembershipWithdrawal(_)
            | CommunityBody::MembershipReactivation(_)
            | CommunityBody::Nomination(_)
            | CommunityBody::WriterRecognition(_)
            | CommunityBody::WriterAcceptance(_)
            | CommunityBody::WriterResignation(_) => KindScope::Is(Scope::Membership),
            CommunityBody::Proposal(_)
            | CommunityBody::Approval(_)
            | CommunityBody::Acceptance(_)
            | CommunityBody::WithdrawalOfConsent(_)
            | CommunityBody::Resignation(_)
            | CommunityBody::Revision(_) => KindScope::Is(Scope::Administration),
            #[cfg(feature = "community-fixtures")]
            CommunityBody::FixtureFounding(_) => KindScope::Is(Scope::Administration),
            CommunityBody::Sponsorship(_)
            | CommunityBody::SponsorshipWithdrawal(_)
            | CommunityBody::Placement(_)
            | CommunityBody::Receipt(_)
            | CommunityBody::PlacementWithdrawal(_) => KindScope::Is(Scope::Content),
            CommunityBody::ThreadClosure(_) | CommunityBody::ThreadReopening(_) => {
                KindScope::Is(Scope::Moderation)
            }
            #[cfg(feature = "community-fixtures")]
            CommunityBody::FixtureNote(_) => KindScope::Is(Scope::Content),
            CommunityBody::Reply(_) => KindScope::Is(Scope::Discussion),
            #[cfg(feature = "community-fixtures")]
            CommunityBody::FixtureRemark(_) => KindScope::Is(Scope::Discussion),
        }
    }

    /// Largest payload of this kind, in bytes.
    pub fn max_bytes(&self) -> usize {
        match self {
            CommunityBody::Delete(_)
            | CommunityBody::Participation(_)
            | CommunityBody::Withdrawal(_)
            | CommunityBody::Proposal(_)
            | CommunityBody::Approval(_)
            | CommunityBody::Acceptance(_)
            | CommunityBody::WithdrawalOfConsent(_)
            | CommunityBody::Resignation(_)
            | CommunityBody::MembershipVoucher(_)
            | CommunityBody::MembershipWithdrawal(_)
            | CommunityBody::MembershipReactivation(_)
            | CommunityBody::Nomination(_)
            | CommunityBody::WriterRecognition(_)
            | CommunityBody::WriterAcceptance(_)
            | CommunityBody::WriterResignation(_)
            | CommunityBody::Sponsorship(_)
            | CommunityBody::SponsorshipWithdrawal(_)
            | CommunityBody::Placement(_)
            | CommunityBody::Receipt(_)
            | CommunityBody::PlacementWithdrawal(_)
            | CommunityBody::ThreadClosure(_)
            | CommunityBody::ThreadReopening(_) => MAX_RECORD_BYTES,
            CommunityBody::Reply(_) => reply::MAX_REPLY_RECORD_BYTES,
            CommunityBody::Revision(_) => MAX_REVISION_BYTES,
            #[cfg(feature = "community-fixtures")]
            CommunityBody::FixtureFounding(_) => MAX_FOUNDING_BYTES,
            #[cfg(feature = "community-fixtures")]
            CommunityBody::FixtureNote(_) | CommunityBody::FixtureRemark(_) => MAX_RECORD_BYTES,
        }
    }

    fn check(&self) -> Result<()> {
        match self {
            // Governance kinds, vouchers, Writer kinds, sponsorships,
            // placements and receipts are checked with their author and
            // `published` date, in `CommunityRecord::check_limits`.
            CommunityBody::Delete(_)
            | CommunityBody::Participation(_)
            | CommunityBody::Withdrawal(_)
            | CommunityBody::Proposal(_)
            | CommunityBody::Approval(_)
            | CommunityBody::Acceptance(_)
            | CommunityBody::WithdrawalOfConsent(_)
            | CommunityBody::Resignation(_)
            | CommunityBody::Revision(_)
            | CommunityBody::MembershipVoucher(_)
            | CommunityBody::MembershipWithdrawal(_)
            | CommunityBody::MembershipReactivation(_)
            | CommunityBody::Nomination(_)
            | CommunityBody::WriterRecognition(_)
            | CommunityBody::WriterAcceptance(_)
            | CommunityBody::WriterResignation(_)
            | CommunityBody::Sponsorship(_)
            | CommunityBody::SponsorshipWithdrawal(_)
            | CommunityBody::Placement(_)
            | CommunityBody::Receipt(_)
            | CommunityBody::Reply(_)
            | CommunityBody::PlacementWithdrawal(_)
            | CommunityBody::ThreadClosure(_)
            | CommunityBody::ThreadReopening(_) => {}
            #[cfg(feature = "community-fixtures")]
            CommunityBody::FixtureFounding(f) => {
                ensure!(!f.name.trim().is_empty(), "a community needs a name");
                ensure!(
                    f.name.len() <= crate::types::MAX_NAME_BYTES,
                    "a community's name is longer than {} bytes",
                    crate::types::MAX_NAME_BYTES
                );
                ensure!(!f.members.is_empty(), "a fixture lists its members");
                let mut members = f.members.clone();
                members.sort_unstable();
                ensure!(
                    members.windows(2).all(|w| w[0] != w[1]),
                    "a fixture lists the same member twice"
                );
                for (what, list) in [("founder", &f.founders), ("writer", &f.writers)] {
                    let mut seen = std::collections::BTreeSet::new();
                    for who in list {
                        ensure!(seen.insert(who), "a fixture lists the same {what} twice");
                        ensure!(
                            members.binary_search(who).is_ok(),
                            "a fixture's {what} must be one of its members"
                        );
                    }
                }
                let mut seen = std::collections::BTreeSet::new();
                for who in &f.restricted {
                    ensure!(
                        seen.insert(who),
                        "a fixture lists the same restricted identity twice"
                    );
                }
            }
            #[cfg(feature = "community-fixtures")]
            CommunityBody::FixtureNote(n) => {
                ensure!(!n.content.trim().is_empty(), "the post is empty");
                ensure!(
                    n.media.len() <= crate::types::MAX_ATTACHMENTS,
                    "a post has at most {} files",
                    crate::types::MAX_ATTACHMENTS
                );
                for m in &n.media {
                    ensure!(
                        m.size > 0 && m.size <= crate::types::MAX_ATTACHMENT_BYTES,
                        "a file's size is out of bounds"
                    );
                }
            }
            #[cfg(feature = "community-fixtures")]
            CommunityBody::FixtureRemark(r) => {
                ensure!(
                    r.evidence.len() <= MAX_REMARK_EVIDENCE,
                    "a remark names at most {MAX_REMARK_EVIDENCE} records as evidence"
                );
                ensure!(
                    r.label.len() <= crate::types::MAX_NAME_BYTES,
                    "a remark's label is longer than {} bytes",
                    crate::types::MAX_NAME_BYTES
                );
            }
        }
        Ok(())
    }
}

impl CommunityRecord {
    /// The community this record belongs to: its own ID for a founding
    /// record, which only its signed bytes give.
    pub fn community_of(&self, own_id: ObjectId) -> CommunityId {
        self.community
            .unwrap_or_else(|| CommunityId::of_founding(own_id))
    }

    /// What must already be stored before this record can be checked: the
    /// community's founding record, for everything but a founding record,
    /// for a withdrawal, the participation record it names, and for a
    /// governance record, what it names: a proposal its base, consent its
    /// proposal, a resignation its appointment, a revision the one before
    /// and every record it binds; for a voucher, the vouchers its issuer
    /// basis names (ADR 0048 §5.2), which keeps them while it's kept. Not
    /// the one it renews, so a renewal never keeps all those before it. A
    /// membership withdrawal or reactivation, the link it names (§5.3). A
    /// Writer recognition, the revision that appointed its moderator, if
    /// that's its basis, and the vouchers its member basis names; an
    /// acceptance or resignation, its recognition (§5.4). A sponsorship,
    /// the vouchers its member basis names and the records its Writer basis
    /// names; its withdrawal, the sponsorship (§5.5).
    ///
    /// A delete also depends on its target ([`Self::deletes`]) but doesn't
    /// wait for it: it may arrive first, and is kept so the target is never
    /// shown when it comes (ADR 0045 §2.3, deletes win).
    pub fn dependencies(&self) -> Vec<ObjectId> {
        let mut deps: Vec<ObjectId> = self.community.iter().map(CommunityId::founding).collect();
        match &self.body {
            CommunityBody::Withdrawal(w) => deps.push(w.declaration),
            CommunityBody::Proposal(p) => deps.push(p.base.id),
            CommunityBody::Approval(a) => deps.push(a.proposal),
            CommunityBody::Acceptance(a) => deps.push(a.proposal),
            CommunityBody::WithdrawalOfConsent(w) => deps.push(w.consent),
            CommunityBody::Resignation(r) => deps.push(r.appointment),
            CommunityBody::Revision(r) => {
                deps.push(r.previous);
                deps.extend(r.bound());
            }
            CommunityBody::MembershipVoucher(v) => deps.extend(v.issuer_basis.vouchers()),
            CommunityBody::MembershipWithdrawal(w) => deps.extend(w.after),
            CommunityBody::MembershipReactivation(r) => deps.push(r.withdrawal),
            CommunityBody::WriterRecognition(r) => {
                if let writer::ModeratorBasis::Revision { revision } = r.moderator_basis {
                    deps.push(revision);
                }
                deps.extend(r.member_basis.vouchers());
            }
            CommunityBody::WriterAcceptance(a) => deps.push(a.recognition),
            CommunityBody::WriterResignation(r) => deps.push(r.recognition),
            CommunityBody::Sponsorship(sp) => {
                deps.extend(sp.member_basis.vouchers());
                deps.extend(sp.writer_basis.named());
            }
            CommunityBody::SponsorshipWithdrawal(w) => deps.push(w.sponsorship),
            _ => {}
        }
        let mut seen = std::collections::BTreeSet::new();
        deps.retain(|d| seen.insert(*d));
        deps
    }

    /// The records this one is kept with (ADR 0049, 6.0a): what it names
    /// that a node holds while it holds this one, without any of it being
    /// essential for that. A node lets such records go from the one
    /// nothing names. [`Self::dependencies`] are the links that do make
    /// what they name essential, and every kind before stage 6 has only
    /// those. Stage 6's kinds have only these: a reply its parent and the
    /// vouchers its basis names (6.2), a receipt its placement and the
    /// vouchers it names, and a placement the record it names in `after`
    /// (6.1). So a placement's receipts go before it does, and the tests'
    /// `fixture_remark` names its parent and its evidence.
    ///
    /// A placement's own authority isn't among them: it's read by the
    /// witnesses and by nodes that show the placement before it's
    /// confirmed, and after that the receipts are its proof (6.0a).
    ///
    /// A record waits for what it's kept with as it waits for what it
    /// depends on: a reply isn't held without its parent (6.0c), nor
    /// checked without its evidence.
    pub fn kept_with(&self) -> Vec<ObjectId> {
        match &self.body {
            CommunityBody::Placement(p) => return p.after.into_iter().collect(),
            // The links of 6.3 are kept with what they name, and make
            // none of it essential: a withdrawal its placement, a
            // closure the reopening it follows, a reopening its closure.
            CommunityBody::PlacementWithdrawal(w) => return vec![w.placement],
            CommunityBody::ThreadClosure(c) => return c.after.into_iter().collect(),
            CommunityBody::ThreadReopening(r) => return vec![r.closure],
            CommunityBody::Receipt(r) => {
                let mut with = vec![r.placement];
                for v in r.member_basis.vouchers() {
                    if !with.contains(v) {
                        with.push(*v);
                    }
                }
                return with;
            }
            // Its parent, its declaration and the vouchers it names
            // (6.0a). The thread's top is no record of its own: a reply
            // to the post names no parent.
            CommunityBody::Reply(r) => {
                let mut with: Vec<ObjectId> = r.parent.into_iter().collect();
                let named = r.basis.iter().flat_map(|b| b.vouchers());
                for w in std::iter::once(&r.declaration).chain(named) {
                    if !with.contains(w) {
                        with.push(*w);
                    }
                }
                return with;
            }
            _ => {}
        }
        #[cfg(feature = "community-fixtures")]
        if let CommunityBody::FixtureRemark(r) = &self.body {
            let mut with = vec![r.parent];
            for e in &r.evidence {
                if !with.contains(e) {
                    with.push(*e);
                }
            }
            return with;
        }
        Vec::new()
    }

    /// Where this record sits in a thread, if it's a structure record
    /// that sits under another (ADR 0049, 6.0c): `path` and `thread` are
    /// answered from it (6.0f). No kind has one before stage 6.2 but the
    /// tests' `fixture_remark`.
    pub fn place(&self) -> Option<Place> {
        if let CommunityBody::Reply(r) = &self.body {
            let thread = ObjectId::from_bytes(*r.thread.as_bytes());
            return Some(Place {
                thread,
                parent: r.parent.unwrap_or(thread),
            });
        }
        #[cfg(feature = "community-fixtures")]
        if let CommunityBody::FixtureRemark(r) = &self.body {
            return Some(Place {
                thread: r.thread,
                parent: r.parent,
            });
        }
        None
    }

    /// The files this record uses, each once (ADR 0047 §4.3): a
    /// placement's are its post's, as it lists them (ADR 0049, 6.1).
    pub fn media(&self) -> Vec<CommunityMedia> {
        match &self.body {
            CommunityBody::Placement(p) => p.media.clone(),
            #[cfg(feature = "community-fixtures")]
            CommunityBody::FixtureNote(n) => {
                let mut files: Vec<CommunityMedia> = Vec::new();
                for m in &n.media {
                    if !files.iter().any(|f| f.blob == m.blob) {
                        files.push(*m);
                    }
                }
                files
            }
            #[allow(unreachable_patterns)]
            _ => Vec::new(),
        }
    }

    /// The record this one deletes, if it's a delete.
    pub fn deletes(&self) -> Option<ObjectId> {
        match &self.body {
            CommunityBody::Delete(d) => Some(d.object),
            #[allow(unreachable_patterns)]
            _ => None,
        }
    }

    pub(crate) fn check_limits(&self) -> Result<()> {
        if self.body.is_founding() {
            ensure!(
                self.community.is_none(),
                "a founding record can't name a community"
            );
        } else {
            ensure!(
                self.community.is_some(),
                "a {} record must name its community",
                self.body.kind()
            );
        }
        self.body.check()?;
        standing::check_record(self)?;
        writer::check_record(self)?;
        sponsorship::check_record(self)?;
        placement::check_record(self)?;
        reply::check_record(self)?;
        closing::check_record(self)?;
        governance::check_body(&self.body, &self.published)
    }
}

/// ALPN on which a node's media endpoint serves the community records it
/// holds (ADR 0045 §2.4). Kim's node asks from a viewing endpoint, so Bob's
/// node never sees her address, and Bob's media endpoint is relay-only, so
/// she never sees his.
pub const COMMUNITY_ALPN: &[u8] = b"osp/community/0";

/// Most records listed in one `ids` page.
pub const MAX_IDS_PAGE: usize = 1_000;
/// Most records asked for in one `get`.
pub const MAX_GET_IDS: usize = 100;
/// Most bytes of records in one `get` page, once encoded: a thread page's
/// bound. A page holds at least one record, even one past it.
pub const MAX_GET_PAGE_BYTES: usize = 256 * 1024;
/// Most records listed in one `path` or `thread` page (ADR 0049, 6.0f).
pub const MAX_THREAD_PAGE: usize = 100;

/// One request on [`COMMUNITY_ALPN`], in its own stream.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "request", rename_all = "snake_case")]
pub enum CommunityRequest {
    /// The records held in `community` and `scope` after `seq` `after`. If
    /// `epoch` isn't the answering node's, it lists from the start.
    ///
    /// `since_ms` is read for the discussion scope alone (ADR 0049, 6.0f):
    /// the asking node's horizon. Only records dated after it are listed,
    /// and deletes of such records. Absent from a node that keeps the
    /// whole discussion, and from one built before stage 6.
    Ids {
        community: CommunityId,
        scope: Scope,
        after: u64,
        epoch: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since_ms: Option<i64>,
    },
    /// These records, as signed, at most [`MAX_GET_IDS`].
    Get {
        community: CommunityId,
        ids: Vec<ObjectId>,
    },
    /// The records above `record` in its thread (ADR 0049, 6.0f): from the
    /// one it's under up to the thread's top, nearest first, at most
    /// [`MAX_THREAD_PAGE`]. Answered as `ids` is, each entry with its
    /// author and date; `more` if the path goes on, and then the asking
    /// node asks again from the last record listed. A node that lacks a
    /// reply's parent reads on until a record it holds, then fetches the
    /// ones it lacks from that end down, so each is stored with its parent
    /// already there.
    Path {
        community: CommunityId,
        record: ObjectId,
    },
    /// One thread's records whatever their date, in the order the
    /// answering node stored them, after `seq` `after`, at most
    /// [`MAX_THREAD_PAGE`] (ADR 0049, 6.0f). Answered as `ids` is, each
    /// entry with its author and date. For an owner who opens a thread
    /// older than her node keeps (6.4).
    Thread {
        community: CommunityId,
        thread: ObjectId,
        after: u64,
    },
    /// Referrals (ADR 0047 §4.2): up to [`MAX_REFERRALS`] of the answering
    /// node's reachable peers in `community`, by media endpoint. Asked from
    /// the asking node's own media endpoint, as it answers only nodes that
    /// are reachable peers of its own; anyone else gets none.
    Peers { community: CommunityId },
    /// A subscriber introduces itself, from its media endpoint, so the
    /// answering node may try it as a potential peer (ADR 0047 §4.2, as
    /// built). It's only a lead: the answering node must reach it and get
    /// checked records from it before it's reachable, and the answer is
    /// the same whatever became of it.
    Introduce { community: CommunityId },
    /// Which of these files, at most [`MAX_HAVE_BLOBS`], the answering node
    /// holds for `community` (ADR 0047 §4.4). A claim, not a copy: the
    /// asking node counts a copy only once a piece of it checks out.
    Have {
        community: CommunityId,
        blobs: Vec<crate::BlobHash>,
    },
    /// A leaving member's node pushes its signed `membership_withdrawal`
    /// (ADR 0048, "Delivering the withdrawal"), from its media endpoint:
    /// unsubscribed, nobody would pull it from there. The answering node
    /// takes nothing else this way, through its ordinary checks, one at a
    /// time from one endpoint. It's never work.
    Deliver {
        community: CommunityId,
        record: crate::SignedObject,
    },
    /// Who the answering endpoint's work in `community` counts for on
    /// `day` (UTC, from the epoch), the day's worker (ADR 0048 §5.1). Asked
    /// by a node about to credit that work. Answered to anyone, for a
    /// community the answering node carries, for today or yesterday by its
    /// clock only: records are public, so no earlier request could show the
    /// asker carries the community. Asking is never work.
    Worker { community: CommunityId, day: i64 },
    /// The newest signed profile the answering node holds of each of
    /// `authors`, at most [`MAX_PROFILES`], so a post's author can be
    /// reached for its files (ADR 0047 §5): only of someone with posts in
    /// `community` there, its own owner included. Posting in a community
    /// lets the profile go to the community's participating nodes, and to
    /// nobody else (the maintainer, 2026-12-10), so it's asked from the
    /// asking node's community media endpoint, with `from`, that
    /// endpoint's binding (ADR 0024); anyone else gets none.
    Profiles {
        community: CommunityId,
        authors: Vec<PublicKey>,
        from: crate::EndpointBinding,
    },
    /// A holder's announcement (ADR 0047, amended 2026-12-13): the asking
    /// node came to hold these new posts' files of `community`, at most
    /// [`MAX_ANNOUNCED`], whole and checked. Sent once, to some of its
    /// reachable peers there, from its community media endpoint with
    /// `from`, that endpoint's binding. A hint for choosing sources: it
    /// says who sent it, it's never passed on, and it earns nothing.
    Announce {
        community: CommunityId,
        blobs: Vec<crate::BlobHash>,
        from: crate::EndpointBinding,
    },
}

/// Most files named in one `announce`: a sender's files taken an hour.
pub const MAX_ANNOUNCED: usize = 32;

/// Most authors asked about in one `profiles`.
pub const MAX_PROFILES: usize = 16;

/// Most peers named in one answer to `peers`.
pub const MAX_REFERRALS: usize = 8;

/// What became of an introduction (ADR 0047 §4.2, amended for run E). None
/// of these makes the introducer reachable, a partner or anything toward
/// standing: the introducer uses it only to decide when to introduce
/// itself again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntroductionOutcome {
    /// Taken as a potential peer.
    Accepted,
    /// A peer of the answering node already, potential or reachable.
    Known,
    /// Not taken now: the day's introductions are taken, the tables are
    /// full, or it won't take it. Which isn't said.
    Deferred,
}

/// Most files asked about in one `have`.
pub const MAX_HAVE_BLOBS: usize = 256;

/// A record listed in an `ids`, `path` or `thread` page.
///
/// `author` and `published_ms` are given for discussion (ADR 0049, 6.0f),
/// so a node passes by what it won't take, before its horizon or over a
/// limit, without fetching it. They're hints, never facts: nothing in a
/// list is signed. A hint only makes the asking node pass the record by
/// in this one peer's list, and a record that comes and doesn't match its
/// entry is bad data from that peer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldRecord {
    pub seq: u64,
    pub id: ObjectId,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<PublicKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_ms: Option<i64>,
    /// For a delete of discussion, the record it deletes: a node takes
    /// such a delete only for a record it holds or is fetching, and
    /// passes the others by without fetching them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<ObjectId>,
}

impl HeldRecord {
    /// An entry with no hints, as every scope but discussion lists.
    pub fn bare(seq: u64, id: ObjectId, kind: impl Into<String>) -> Self {
        HeldRecord {
            seq,
            id,
            kind: kind.into(),
            author: None,
            published_ms: None,
            target: None,
        }
    }
}

/// What travels beside a record in a `get` answer (ADR 0049, 6.0f): for a
/// structure record that was deleted, its author's delete, so the asking
/// node takes both together and the record is never shown there (6.0g).
/// For a placement the answering node shows, its post (6.1): the original
/// signed post, which the asking node holds against the placement before
/// it takes either. For a reply the answering node holds live, its text
/// and salt (6.2), checked against what the reply commits to. A node
/// ignores what it doesn't know.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Beside {
    /// The record, among those of the same answer, this is beside.
    pub record: ObjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete: Option<crate::SignedObject>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post: Option<crate::SignedObject>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<crate::reply::ReplyText>,
    /// For a placement its author took out (6.3): her withdrawal of it.
    /// A placement that comes without its post says why by this, or by
    /// its delete.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub withdrawal: Option<crate::SignedObject>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum CommunityResponse {
    /// At most [`MAX_IDS_PAGE`] records by `seq`, and the answering node's
    /// epoch: if it isn't the one asked with, the list is from the start.
    /// `more` if the scope goes on past them.
    Ids {
        epoch: String,
        records: Vec<HeldRecord>,
        more: bool,
    },
    /// Those asked for that this node holds and may serve, in the order
    /// asked, up to [`MAX_GET_PAGE_BYTES`]. Any left out past the bound can
    /// be asked for again; any it may not serve are left out without a
    /// reason. `beside`: what travels with some of them, counted in the
    /// same bound.
    Records {
        records: Vec<crate::SignedObject>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        beside: Vec<Beside>,
    },
    /// The answer to `peers`: media endpoints, at most [`MAX_REFERRALS`].
    Peers {
        peers: Vec<iroh_base::EndpointId>,
    },
    /// The answer to `introduce`: what became of it (ADR 0047 §4.2,
    /// amended for run E). None from a node built before, which said
    /// nothing of it.
    Introduced {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        outcome: Option<IntroductionOutcome>,
    },
    /// The answer to `have`: those asked about that the node holds for the
    /// community while it subscribes to it, in the order asked.
    Have {
        blobs: Vec<crate::BlobHash>,
    },
    /// The answer to `deliver`: the record is stored here, now or before.
    Held,
    /// The answer to `deliver`: it failed a check, or this node doesn't
    /// carry the community. Not worth trying this node again. Anything
    /// temporary (busy, waiting, no room) is an `error`.
    Refused {
        reason: String,
    },
    /// The answer to `worker`: the day's assignment, signed by the
    /// answering endpoint, and its worker's word that the endpoint is
    /// theirs. The asking node never sends either on.
    Worker {
        assignment: crate::work::DayAssignment,
        /// A [`Serves`](crate::types::Serves), as signed.
        word: crate::SignedObject,
    },
    /// The answer to `profiles`: those it holds and may give, as signed,
    /// up to [`MAX_GET_PAGE_BYTES`] (at least one). The asking node checks
    /// each as a follower checks an author who moved.
    Profiles {
        profiles: Vec<crate::SignedObject>,
    },
    /// The answer to `announce`, the same whatever the answering node made
    /// of it.
    Announced,
    Error {
        message: String,
    },
}

/// Most nodes a community's code names, and most contacts a subscribe
/// request carries (ADR 0047, amended 2026-12-22, part 3).
pub const MAX_CODE_NODES: usize = 8;

/// Reads a community's code: its ID, then the codes of up to
/// [`MAX_CODE_NODES`] nodes to reach it through, each a node's media
/// endpoint, apart by spaces. A node named twice counts once, and the ID
/// said again names no node: so another code of the same community can
/// follow it, for the nodes that one names. A code with one node, or none,
/// reads as it did before 2026-12-22. Until communities can be found
/// (stages 6 and 9), that's what a code is.
pub fn parse_code(code: &str) -> Result<(CommunityId, Vec<crate::EndpointId>), String> {
    let mut parts = code.split_whitespace();
    let community: CommunityId = parts
        .next()
        .and_then(|id| id.parse().ok())
        .ok_or_else(|| "that isn't a community's code".to_string())?;
    let mut nodes: Vec<crate::EndpointId> = Vec::new();
    for part in parts {
        if part.parse().ok() == Some(community) {
            continue;
        }
        let node = part
            .parse()
            .map_err(|_| "a node in that code isn't a node's code".to_string())?;
        if !nodes.contains(&node) {
            nodes.push(node);
        }
    }
    if nodes.len() > MAX_CODE_NODES {
        return Err(format!(
            "a community's code names {MAX_CODE_NODES} nodes at most"
        ));
    }
    Ok((community, nodes))
}

#[cfg(test)]
mod tests {
    use iroh_base::SecretKey;

    use super::*;
    use crate::{Payload, SignedObject, object::MAX_PAYLOAD_BYTES};

    fn key(byte: u8) -> SecretKey {
        SecretKey::from_bytes(&[byte; 32])
    }

    const PUBLISHED: &str = "2026-12-01T12:00:00.000Z";

    fn record(by: &SecretKey, community: Option<CommunityId>, body: CommunityBody) -> Payload {
        Payload::Community(CommunityRecord {
            actor: by.public(),
            published: PUBLISHED.into(),
            community,
            body,
        })
    }

    fn some_community() -> CommunityId {
        CommunityId::from_bytes([7; 32])
    }

    fn delete(object: ObjectId) -> CommunityBody {
        CommunityBody::Delete(CommunityDelete::own(object))
    }

    /// The answer to `introduce` says what became of it, and nodes built
    /// before and after understand each other: an old answer has no
    /// outcome, and an old node reads a new answer as the bare one it knew.
    #[test]
    fn an_introductions_answer_says_what_became_of_it_and_old_nodes_still_understand() {
        let new = CommunityResponse::Introduced {
            outcome: Some(IntroductionOutcome::Deferred),
        };
        let json = serde_json::to_string(&new).unwrap();
        assert_eq!(json, r#"{"result":"introduced","outcome":"deferred"}"#);

        let old: CommunityResponse = serde_json::from_str(r#"{"result":"introduced"}"#).unwrap();
        assert!(matches!(
            old,
            CommunityResponse::Introduced { outcome: None }
        ));

        #[derive(Deserialize)]
        #[serde(tag = "result", rename_all = "snake_case")]
        enum Before {
            Introduced,
        }
        let read: Before = serde_json::from_str(&json).unwrap();
        assert!(matches!(read, Before::Introduced));
    }

    /// A `profiles` question at its largest, with its binding, is well
    /// within what the community protocol reads of a question.
    #[test]
    fn the_largest_profiles_question_fits_a_request() {
        let (node, media) = (key(1), key(2));
        let from = crate::EndpointBinding::new(
            &node,
            &media,
            crate::EndpointKind::Media,
            1_700_000_000_000,
        );
        let req = CommunityRequest::Profiles {
            community: some_community(),
            authors: (0..MAX_PROFILES as u8).map(|i| key(i).public()).collect(),
            from,
        };
        let len = serde_json::to_vec(&req).unwrap().len();
        assert!(
            len * 8 <= crate::social::MAX_REQUEST_LEN as usize,
            "{len} bytes"
        );
        let back: CommunityRequest =
            serde_json::from_slice(&serde_json::to_vec(&req).unwrap()).unwrap();
        assert!(
            matches!(back, CommunityRequest::Profiles { authors, .. } if authors.len() == MAX_PROFILES)
        );
    }

    /// `announce` carries the asker's binding and comes back as it went,
    /// and a full one fits a request.
    #[test]
    fn a_full_announce_round_trips() {
        let from = crate::EndpointBinding::new(
            &key(1),
            &key(2),
            crate::EndpointKind::Media,
            1_700_000_000_000,
        );
        let full = CommunityRequest::Announce {
            community: some_community(),
            blobs: (0..MAX_ANNOUNCED as u8)
                .map(|i| crate::BlobHash::from_bytes([i; 32]))
                .collect(),
            from,
        };
        let bytes = serde_json::to_vec(&full).unwrap();
        assert!(bytes.len() * 8 <= crate::social::MAX_REQUEST_LEN as usize);
        let back: CommunityRequest = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(serde_json::to_vec(&back).unwrap(), bytes);
        assert!(
            matches!(back, CommunityRequest::Announce { blobs, .. } if blobs.len() == MAX_ANNOUNCED)
        );
    }

    #[test]
    fn a_delete_round_trips_with_its_scope_and_dependencies() {
        let alice = key(1);
        let target = ObjectId::from_bytes([3; 32]);
        let payload = record(&alice, Some(some_community()), delete(target));
        let obj = SignedObject::sign(&alice, &payload).unwrap();
        let back: SignedObject =
            serde_json::from_str(&serde_json::to_string(&obj).unwrap()).unwrap();
        assert_eq!(back.verify().unwrap(), payload);

        let json: serde_json::Value = serde_json::from_slice(obj.payload_bytes()).unwrap();
        assert_eq!(json["type"], "Community");
        assert_eq!(json["body"]["kind"], "delete");
        assert_eq!(json["community"], some_community().to_string());

        let Payload::Community(r) = payload else {
            unreachable!()
        };
        assert_eq!(r.body.scope(), KindScope::SameAs(target));
        assert_eq!(r.dependencies(), vec![some_community().founding()]);
        assert_eq!(r.deletes(), Some(target));
        assert_eq!(r.community_of(obj.id()), some_community());
    }

    /// ADR 0047 §4.1: a participation record says only which community, in
    /// the membership scope; a withdrawal names it and depends on it.
    #[test]
    fn a_participation_and_its_withdrawal_round_trip_in_the_membership_scope() {
        let kim = key(2);
        let joined = record(
            &kim,
            Some(some_community()),
            CommunityBody::Participation(Participation {}),
        );
        let declared = SignedObject::sign(&kim, &joined).unwrap();
        let json: serde_json::Value = serde_json::from_slice(declared.payload_bytes()).unwrap();
        assert_eq!(json["body"], serde_json::json!({ "kind": "participation" }));
        assert_eq!(declared.verify().unwrap(), joined);

        let left = record(
            &kim,
            Some(some_community()),
            CommunityBody::Withdrawal(Withdrawal {
                declaration: declared.id(),
            }),
        );
        let withdrawn = SignedObject::sign(&kim, &left).unwrap();
        assert_eq!(withdrawn.verify().unwrap(), left);
        for payload in [joined, left] {
            let Payload::Community(r) = payload else {
                unreachable!()
            };
            assert_eq!(r.body.scope(), KindScope::Is(Scope::Membership));
            assert!(!r.body.is_founding());
            if let CommunityBody::Withdrawal(_) = r.body {
                assert_eq!(
                    r.dependencies(),
                    vec![some_community().founding(), declared.id()]
                );
            }
        }

        // Like any record but a founding one, it names its community.
        let nowhere = record(&kim, None, CommunityBody::Participation(Participation {}));
        assert!(SignedObject::sign(&kim, &nowhere).is_err());
    }

    #[test]
    fn a_delete_must_name_its_community() {
        let alice = key(1);
        let payload = record(&alice, None, delete(ObjectId::from_bytes([3; 32])));
        let err = SignedObject::sign(&alice, &payload).unwrap_err();
        assert!(err.to_string().contains("name its community"), "{err}");
    }

    #[test]
    fn an_unknown_kind_is_refused() {
        let alice = key(1);
        let raw = serde_json::json!({
            "type": "Community",
            "actor": alice.public(),
            "published": PUBLISHED,
            "community": some_community(),
            "body": { "kind": "frobnicate", "object": ObjectId::from_bytes([3; 32]) },
        });
        let obj = SignedObject::sign_raw(&alice, serde_json::to_vec(&raw).unwrap());
        let err = format!("{:#}", obj.verify().unwrap_err());
        assert!(err.contains("not a valid object"), "{err}");
    }

    #[test]
    fn the_sync_order_puts_governance_first_and_names_every_scope() {
        assert_eq!(Scope::SYNC_ORDER[0], Scope::Administration);
        let mut all = Scope::SYNC_ORDER.to_vec();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 6);
        // Discussion is said under content, so it's pulled after it.
        let place = |s| Scope::SYNC_ORDER.iter().position(|x| *x == s).unwrap();
        assert!(place(Scope::Content) < place(Scope::Discussion));
        assert!(place(Scope::Discussion) < place(Scope::Discovery));
        // Stored by the name serde gives it, and read back.
        for scope in Scope::SYNC_ORDER {
            let json = serde_json::to_string(&scope).unwrap();
            assert_eq!(json, format!("\"{}\"", scope.as_str()));
            assert_eq!(Scope::from_name(scope.as_str()), Some(scope));
        }
        assert_eq!(Scope::from_name("Content"), None);
    }

    /// A delete signed with its JSON padded by whitespace to exactly `len`
    /// bytes: still valid JSON, and the only way to make a small kind big.
    fn padded_delete(len: usize) -> SignedObject {
        let alice = key(1);
        let payload = record(
            &alice,
            Some(some_community()),
            delete(ObjectId::from_bytes([3; 32])),
        );
        let mut bytes = serde_json::to_vec(&payload).unwrap();
        bytes.resize(len, b' ');
        SignedObject::sign_raw(&alice, bytes)
    }

    #[test]
    fn a_record_at_its_kinds_limit_passes_and_one_byte_over_doesnt() {
        assert!(padded_delete(MAX_RECORD_BYTES).verify().is_ok());
        let err = padded_delete(MAX_RECORD_BYTES + 1).verify().unwrap_err();
        assert!(err.to_string().contains("larger than"), "{err}");
        // Both under the limit for objects in general.
        const { assert!(MAX_FOUNDING_BYTES < MAX_PAYLOAD_BYTES) };
    }

    #[test]
    fn thread_ids_match_their_test_vector() {
        let community = CommunityId::from_bytes([1; 32]);
        let post = ObjectId::from_bytes([2; 32]);
        let id = thread_id(&community, &post);
        let laid_out = [&b"osp-thread-v0"[..], &[1; 32], &[2; 32]].concat();
        assert_eq!(id.as_bytes(), blake3::hash(&laid_out).as_bytes());
        assert_eq!(
            id.to_string(),
            "b981cd19d439650fe8c90a748e9bcad3e8def1b5f52a42131dfd39d1e43b8841"
        );
        // Order matters: a post can't pass for a community.
        let swapped = thread_id(
            &CommunityId::from_bytes(*post.as_bytes()),
            &ObjectId::from_bytes(*community.as_bytes()),
        );
        assert_ne!(swapped, thread_id(&community, &post));
    }

    #[test]
    fn set_commitments_match_their_test_vectors() {
        let hex = |h: [u8; 32]| data_encoding::HEXLOWER.encode(&h);
        let empty = set_commitment("electorate", []).unwrap();
        let laid_out = [&b"osp-set-v0:electorate"[..], &[0, 0, 0, 0]].concat();
        assert_eq!(&empty, blake3::hash(&laid_out).as_bytes());
        assert_eq!(
            hex(empty),
            "6bb56859b4498926c0b4d7921f650bcf32c317e5aa9e2680647193bd3e3e0e0f"
        );
        // Given out of order, hashed sorted.
        let two = set_commitment("electorate", [[2; 32], [1; 32]]).unwrap();
        let laid_out = [
            &b"osp-set-v0:electorate"[..],
            &[0, 0, 0, 2],
            &[1; 32],
            &[2; 32],
        ]
        .concat();
        assert_eq!(&two, blake3::hash(&laid_out).as_bytes());
        assert_eq!(
            hex(two),
            "4d4cffb1338a030578e4612aae52ce8bd6fd4d24296a27a35759d1f4228e507d"
        );
    }

    #[test]
    fn a_set_is_the_same_in_any_order_and_differs_by_domain() {
        let a = set_commitment("roster", [[1; 32], [2; 32], [3; 32]]).unwrap();
        let b = set_commitment("roster", [[3; 32], [1; 32], [2; 32]]).unwrap();
        assert_eq!(a, b);
        let c = set_commitment("electorate", [[1; 32], [2; 32], [3; 32]]).unwrap();
        assert_ne!(a, c);
    }

    #[test]
    fn a_set_with_a_duplicate_or_a_bad_name_is_refused() {
        let err = set_commitment("roster", [[1; 32], [2; 32], [1; 32]]).unwrap_err();
        assert!(err.to_string().contains("twice"), "{err}");
        for bad in ["", "Roster", "roster:x", "roster\0", "rôster"] {
            assert!(set_commitment(bad, [[1; 32]]).is_err(), "{bad:?}");
        }
    }

    #[cfg(feature = "community-fixtures")]
    mod fixtures {
        use super::*;

        fn founding(members: Vec<PublicKey>, rules: String) -> CommunityBody {
            CommunityBody::FixtureFounding(FixtureFounding {
                name: "Gardeners".into(),
                members,
                rules,
                founders: Vec::new(),
                writers: Vec::new(),
                restricted: Vec::new(),
            })
        }

        fn note(text: &str) -> CommunityBody {
            CommunityBody::FixtureNote(FixtureNote {
                content: text.into(),
                media: Vec::new(),
            })
        }

        #[test]
        fn a_founding_record_has_no_community_and_founds_its_own() {
            let alice = key(1);
            let payload = record(&alice, None, founding(vec![alice.public()], String::new()));
            let obj = SignedObject::sign(&alice, &payload).unwrap();
            let json: serde_json::Value = serde_json::from_slice(obj.payload_bytes()).unwrap();
            assert!(json.get("community").is_none(), "{json}");
            assert_eq!(json["body"]["kind"], "fixture_founding");

            let Payload::Community(r) = obj.verify().unwrap() else {
                unreachable!()
            };
            assert_eq!(r.body.scope(), KindScope::Is(Scope::Administration));
            assert!(r.dependencies().is_empty());
            assert_eq!(r.community_of(obj.id()).founding(), obj.id());
            assert_eq!(r.deletes(), None);

            // Naming a community, it isn't a founding record any more.
            let named = record(
                &alice,
                Some(some_community()),
                founding(vec![alice.public()], String::new()),
            );
            assert!(SignedObject::sign(&alice, &named).is_err());
        }

        #[test]
        fn a_note_round_trips_and_depends_on_its_founding() {
            let alice = key(1);
            let payload = record(&alice, Some(some_community()), note("hello"));
            let obj = SignedObject::sign(&alice, &payload).unwrap();
            assert_eq!(obj.verify().unwrap(), payload);
            let Payload::Community(r) = payload else {
                unreachable!()
            };
            assert_eq!(r.body.kind(), "fixture_note");
            assert_eq!(r.body.scope(), KindScope::Is(Scope::Content));
            assert_eq!(r.dependencies(), vec![some_community().founding()]);
        }

        #[test]
        fn fixture_fields_are_checked() {
            let alice = key(1);
            let sign =
                |community, body| SignedObject::sign(&alice, &record(&alice, community, body));
            assert!(sign(None, founding(vec![], String::new())).is_err());
            assert!(sign(None, founding(vec![alice.public(); 2], String::new())).is_err());
            assert!(sign(Some(some_community()), note("  ")).is_err());
            assert!(sign(None, note("hello")).is_err());
        }

        /// A founding record whose rules pad it to exactly `len` bytes.
        fn founding_of_len(len: usize) -> Payload {
            let alice = key(1);
            let short = record(&alice, None, founding(vec![alice.public()], "r".into()));
            let base = serde_json::to_vec(&short).unwrap().len();
            record(
                &alice,
                None,
                founding(vec![alice.public()], "r".repeat(len - base + 1)),
            )
        }

        #[test]
        fn a_founding_record_may_be_four_times_the_size_of_others() {
            let alice = key(1);
            let at = founding_of_len(MAX_FOUNDING_BYTES);
            assert_eq!(serde_json::to_vec(&at).unwrap().len(), MAX_FOUNDING_BYTES);
            let obj = SignedObject::sign(&alice, &at).unwrap();
            assert!(obj.verify().is_ok());
            let over = founding_of_len(MAX_FOUNDING_BYTES + 1);
            assert!(SignedObject::sign(&alice, &over).is_err());
            let bytes = serde_json::to_vec(&over).unwrap();
            assert!(SignedObject::sign_raw(&alice, bytes).verify().is_err());
        }
    }
}

#[cfg(test)]
mod code_tests {
    use super::*;

    fn node(n: u8) -> crate::EndpointId {
        crate::SecretKey::from_bytes(&[n; 32]).public()
    }

    #[test]
    fn a_code_is_an_id_and_up_to_eight_nodes() {
        let id = CommunityId::from_bytes([7; 32]);
        // A code of before, with no node or one, reads the same.
        assert_eq!(parse_code(&id.to_string()).unwrap(), (id, vec![]));
        assert_eq!(
            parse_code(&format!("  {id}   {} ", node(1))).unwrap(),
            (id, vec![node(1)])
        );
        // Several, in the order given; one named twice counts once.
        let three = format!("{id} {} {} {} {}", node(1), node(2), node(1), node(3));
        assert_eq!(
            parse_code(&three).unwrap(),
            (id, vec![node(1), node(2), node(3)])
        );
        // The same community's code after it, pasted where a node's goes:
        // its nodes are taken, and its ID isn't one, though this one would
        // read as one.
        let birds = CommunityId::from_bytes(*node(20).as_bytes());
        let twice = format!("{birds} {} {birds} {} {}", node(1), node(1), node(2));
        assert_eq!(parse_code(&twice).unwrap(), (birds, vec![node(1), node(2)]));
        let nodes = |n: u8| -> String {
            (1..=n)
                .map(|i| node(i).to_string())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(
            parse_code(&format!("{id} {}", nodes(8))).unwrap().1.len(),
            8
        );
        assert!(parse_code(&format!("{id} {}", nodes(9))).is_err());
        assert!(parse_code("gardeners").is_err());
        assert!(parse_code("").is_err());
        assert!(parse_code(&format!("{id} nobody")).is_err());
    }
}
