//! Placements and receipts (ADR 0049, 6.1): the records and the rules
//! every node reads them by.
//!
//! Alice wrote a post. To start a thread with it in a community she signs
//! a **placement**: a small record naming the post, the files it uses and
//! why she may. The post isn't in it; it travels beside it (6.0b). A
//! Writer, Moderator or Founder names why they are one and why they were a
//! recognized member at the placement's date, as a sponsorship names its
//! sponsor's ([`crate::sponsorship`]). Anyone else names a sponsorship of
//! that post.
//!
//! A **receipt** says what one member's node saw: it held the placement
//! and its post, found the placement's authority standing by its own
//! records, and its clock gave the receipt's date. A recognized member's
//! node signs one by itself.
//!
//! **A placement counts** when two receipts are held for it, by different
//! members whose basis shows them recognized at their receipt's date,
//! neither of them its author or its sponsor, each dated from 10 minutes
//! before the placement's date to 24 hours after it ([`counts`]). Then it
//! counts on every node and for good, whatever its author or sponsor sign
//! later. That's read from the placement and its receipts alone, so nodes
//! that hold the same records reach the same answer.
//!
//! **The sponsor is named in the placement,** beside the sponsorship's ID.
//! A node that meets a placement after its first day goes by the receipts
//! alone and never asks for the sponsorship, so it couldn't otherwise
//! tell which receipt is the sponsor's. A node that does hold the
//! sponsorship checks the name against it before it shows the placement
//! or signs for it.
//!
//! **Taking a post out, and putting it back** (6.3). Its author withdraws
//! a placement with a [`PlacementWithdrawal`], for this community only,
//! and puts the post back with a new placement that names the withdrawal
//! in `after`. Her placements and withdrawals in a thread are a chain
//! ([`thread_chain`]), read from the records alone, so nodes that hold
//! the same records agree on whether the post is there. Deleting the post
//! is another thing: a community `delete` of a placement, her own or one
//! that carries the post's own signed delete as its proof
//! ([`proves_deleted`]), and nothing puts a deleted post back.

use anyhow::{Result, ensure};
use iroh_base::PublicKey;
use serde::{Deserialize, Serialize};

use crate::community::{
    CommunityBody, CommunityId, CommunityMedia, CommunityRecord, ThreadId, thread_id,
};
use crate::object::{ObjectId, SignedObject};
use crate::sponsorship::{SponsorshipFacts, WriterBasis};
use crate::standing::{self, DAY_MS, IssuerBasis};
use crate::types::{MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS, Payload};

/// A witness signs for a placement dated at most this far back, and a
/// receipt counts if it's dated at most this long after its placement.
pub const WITNESS_WITHIN_MS: i64 = DAY_MS;
/// A witness signs for a placement dated at most this far ahead of its
/// clock, and a receipt counts if it's dated at most this long before its
/// placement: clocks differ.
pub const AHEAD_MS: i64 = 10 * 60 * 1000;
/// How long a node shows and serves a placement it took in its first day
/// with good authority, while two receipts haven't come.
pub const UNCONFIRMED_FOR_MS: i64 = 3 * DAY_MS;
/// Receipts a placement needs to count, from different members.
pub const WITNESSES: usize = 2;
/// Most receipts a node keeps for one placement: those it has checked
/// first, then the lowest IDs.
pub const MAX_RECEIPTS: usize = 4;
/// An author's node signs a new placement of a post no sooner than this
/// after the last, which wasn't confirmed.
pub const PLACE_AGAIN_AFTER_MS: i64 = DAY_MS;
/// An author's node signs a placement only if some node has read its
/// list of the community's posts to the end at most this long ago: a
/// witness has [`WITNESS_WITHIN_MS`] from the placement's date, and no
/// node can see one that none pulls.
pub const LIST_READ_WITHIN_MS: i64 = DAY_MS;
/// A witness has read a peer's list to its end at most this long ago, in
/// each scope authority is read from (provisional).
pub const LISTS_READ_WITHIN_MS: i64 = 60 * 60 * 1000;
/// Most files a placement lists: a post's attachments, and a thumbnail
/// for each.
pub const MAX_PLACEMENT_MEDIA: usize = 2 * MAX_ATTACHMENTS;

/// The author of `post` starts a thread with it in this community.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    /// The original signed post's object ID.
    pub post: ObjectId,
    /// The files the post uses: hash and size of each. Distribution reads
    /// them from here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<CommunityMedia>,
    /// Why its author may place it.
    pub authority: Authority,
    /// Its author's last record in this thread, if any: a placement that
    /// wasn't confirmed, or from stage 6.3 a withdrawal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<ObjectId>,
}

/// Why a placement's author may place the post, as the placement names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "as", rename_all = "snake_case")]
pub enum Authority {
    /// A Writer, Moderator or Founder: why they are one, and why they were
    /// a recognized member at the placement's date.
    Writer {
        writer_basis: WriterBasis,
        member_basis: IssuerBasis,
    },
    /// Anyone else: a sponsorship of this post and author, dated at most
    /// 14 days before the placement, and who signed it.
    Sponsorship {
        sponsorship: ObjectId,
        sponsor: PublicKey,
    },
}

/// A recognized member's node saw `placement` with its post, and found its
/// authority standing by its own records.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    pub placement: ObjectId,
    /// Why the witness was a recognized member at the receipt's date.
    pub member_basis: IssuerBasis,
}

/// The author of `placement` takes the post out of this community (ADR
/// 0049, 6.3): this community only, and the thread stays. A new placement
/// that names this record in `after` puts the post back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacementWithdrawal {
    pub placement: ObjectId,
}

/// Most links of one author's chain in a thread that are read: her
/// placements and withdrawals of one post (provisional). Past that the
/// chain stays as it is.
pub const MAX_THREAD_LINKS: usize = 16;

/// Field checks that need only the record itself.
pub(crate) fn check_record(record: &CommunityRecord) -> Result<()> {
    match &record.body {
        CommunityBody::PlacementWithdrawal(_) => {
            crate::governance::parse_time(&record.published, "`published`")?;
        }
        CommunityBody::Delete(d) => {
            if let Some(proof) = &d.proof {
                ensure!(
                    matches!(proof.stored_payload(), Ok(Payload::Delete(_))),
                    "a delete's proof is a post's own signed delete"
                );
            }
        }
        CommunityBody::Placement(p) => {
            crate::governance::parse_time(&record.published, "`published`")?;
            ensure!(
                p.media.len() <= MAX_PLACEMENT_MEDIA,
                "a placement lists at most {MAX_PLACEMENT_MEDIA} files"
            );
            for (i, m) in p.media.iter().enumerate() {
                ensure!(
                    m.size > 0 && m.size <= MAX_ATTACHMENT_BYTES,
                    "a file's size is out of bounds"
                );
                ensure!(
                    p.media[..i].iter().all(|n| n.blob != m.blob),
                    "a placement lists the same file twice"
                );
            }
            match &p.authority {
                Authority::Writer { member_basis, .. } => standing::check_basis(member_basis)?,
                // A sponsor's own posts need no sponsorship.
                Authority::Sponsorship { sponsor, .. } => ensure!(
                    *sponsor != record.actor,
                    "nobody places their own post by their own sponsorship"
                ),
            }
        }
        CommunityBody::Receipt(r) => {
            crate::governance::parse_time(&record.published, "`published`")?;
            standing::check_basis(&r.member_basis)?;
        }
        _ => {}
    }
    Ok(())
}

/// What the rules read of a placement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacementFacts {
    pub id: ObjectId,
    pub community: CommunityId,
    pub author: PublicKey,
    pub post: ObjectId,
    pub media: Vec<CommunityMedia>,
    /// From the signed record, never clamped to when a node got it.
    pub published_ms: i64,
    pub authority: Authority,
    pub after: Option<ObjectId>,
}

impl PlacementFacts {
    pub fn of(id: ObjectId, record: &CommunityRecord) -> Option<Self> {
        let CommunityBody::Placement(p) = &record.body else {
            return None;
        };
        Some(Self {
            id,
            community: record.community?,
            author: record.actor,
            post: p.post,
            media: p.media.clone(),
            published_ms: crate::parse_rfc3339_ms(&record.published)?,
            authority: p.authority.clone(),
            after: p.after,
        })
    }

    /// The thread it starts, or starts again: one for a post and a
    /// community, whatever placements of that post come and go (Doc 36,
    /// decision 31).
    pub fn thread(&self) -> ThreadId {
        thread_id(&self.community, &self.post)
    }

    /// Who sponsored it, as it says, if it was placed by a sponsorship.
    pub fn sponsor(&self) -> Option<PublicKey> {
        match &self.authority {
            Authority::Writer { .. } => None,
            Authority::Sponsorship { sponsor, .. } => Some(*sponsor),
        }
    }

    /// A Writer's own authority, as the rules of a sponsorship read a
    /// sponsor's: the same two bases, read at the placement's date. None
    /// for a placement by a sponsorship.
    pub fn writer_claim(&self) -> Option<SponsorshipFacts> {
        match &self.authority {
            Authority::Writer {
                writer_basis,
                member_basis,
            } => Some(SponsorshipFacts {
                id: self.id,
                community: self.community,
                sponsor: self.author,
                post: self.post,
                author: self.author,
                published_ms: self.published_ms,
                writer_basis: writer_basis.clone(),
                member_basis: member_basis.clone(),
            }),
            Authority::Sponsorship { .. } => None,
        }
    }

    /// Whether `sponsorship` is the one it names and lets it be placed:
    /// signed by the sponsor it names, for this post, author and
    /// community, and dated no later than it nor more than 14 days before.
    pub fn placed_by(&self, sponsorship: &SponsorshipFacts) -> bool {
        matches!(
            &self.authority,
            Authority::Sponsorship { sponsorship: id, sponsor }
                if *id == sponsorship.id && *sponsor == sponsorship.sponsor
        ) && sponsorship.covers(&self.community, &self.post, &self.author, self.published_ms)
    }

    /// Whether `earlier` is a record it may name in `after`: its author's
    /// placement of the same post here, dated before it.
    pub fn follows(&self, earlier: &PlacementFacts) -> bool {
        self.after == Some(earlier.id)
            && earlier.author == self.author
            && earlier.community == self.community
            && earlier.post == self.post
            && earlier.published_ms < self.published_ms
    }

    /// Whether `withdrawal` is a record it may name in `after`, given the
    /// placement that withdrawal takes out: its author's withdrawal of
    /// her placement of the same post here, dated before it (6.3).
    pub fn returns_after(&self, withdrawal: &WithdrawalFacts, withdrawn: &PlacementFacts) -> bool {
        self.after == Some(withdrawal.id)
            && withdrawal.withdraws(withdrawn)
            && withdrawn.author == self.author
            && withdrawn.community == self.community
            && withdrawn.post == self.post
            && withdrawal.published_ms < self.published_ms
    }
}

/// What the rules read of a placement's withdrawal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithdrawalFacts {
    pub id: ObjectId,
    pub community: CommunityId,
    pub author: PublicKey,
    pub placement: ObjectId,
    pub published_ms: i64,
}

impl WithdrawalFacts {
    pub fn of(id: ObjectId, record: &CommunityRecord) -> Option<Self> {
        let CommunityBody::PlacementWithdrawal(w) = &record.body else {
            return None;
        };
        Some(Self {
            id,
            community: record.community?,
            author: record.actor,
            placement: w.placement,
            published_ms: crate::parse_rfc3339_ms(&record.published)?,
        })
    }

    /// Whether it takes `placement` out: it names it, in its community,
    /// by its author's hand, dated after it.
    pub fn withdraws(&self, placement: &PlacementFacts) -> bool {
        self.placement == placement.id
            && self.community == placement.community
            && self.author == placement.author
            && self.published_ms > placement.published_ms
    }
}

/// Whether `proof` is the post's own signed delete, for `placement` (ADR
/// 0049, 6.0g): an ordinary delete of the post the placement names, by
/// the identity that signed the placement. Whoever carries it deletes
/// nothing: it's the author's own decision, delivered. The caller has
/// checked `proof`'s signature.
pub fn proves_deleted(placement: &PlacementFacts, proof: &SignedObject) -> bool {
    proof.signer() == placement.author
        && matches!(
            proof.stored_payload(),
            Ok(Payload::Delete(d)) if d.object == placement.post && d.actor == placement.author
        )
}

/// Whether `delete`, a community delete, takes `placement` back (6.0g):
/// it names it, in its community, and is its author's own, or carries
/// the post's own signed delete. With a proof the signer isn't read: a
/// carrier signs with a key made for that one record. The caller has
/// checked the proof's signature.
pub fn deletes_placement(delete: &CommunityRecord, placement: &PlacementFacts) -> bool {
    let CommunityBody::Delete(d) = &delete.body else {
        return false;
    };
    d.object == placement.id
        && delete.community == Some(placement.community)
        && match &d.proof {
            Some(proof) => proves_deleted(placement, proof),
            None => delete.actor == placement.author,
        }
}

/// A placement or a withdrawal, as the chain reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadLinkKind {
    Placement,
    Withdrawal,
}

/// One of an author's placements and withdrawals of a post in a
/// community: what [`thread_chain`] reads of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadLink {
    pub id: ObjectId,
    pub author: PublicKey,
    /// From the signed record, never clamped to when a node got it.
    pub published_ms: i64,
    pub kind: ThreadLinkKind,
    /// A placement's `after`, or the placement a withdrawal takes out.
    pub names: Option<ObjectId>,
}

impl ThreadLink {
    /// The link `record` is, if it's a placement or a withdrawal.
    pub fn of(id: ObjectId, record: &CommunityRecord) -> Option<Self> {
        let (kind, names) = match &record.body {
            CommunityBody::Placement(p) => (ThreadLinkKind::Placement, p.after),
            CommunityBody::PlacementWithdrawal(w) => {
                (ThreadLinkKind::Withdrawal, Some(w.placement))
            }
            _ => return None,
        };
        Some(Self {
            id,
            author: record.actor,
            published_ms: crate::parse_rfc3339_ms(&record.published)?,
            kind,
            names,
        })
    }

    /// Whether it may follow `named`, the link it names: by the same
    /// author, dated later, and a withdrawal only after a placement. A
    /// placement follows either: a withdrawal, to put the post back, or
    /// a placement that wasn't confirmed (6.1).
    pub fn follows(&self, named: &ThreadLink) -> bool {
        self.names == Some(named.id)
            && self.author == named.author
            && self.published_ms > named.published_ms
            && (self.kind == ThreadLinkKind::Placement || named.kind == ThreadLinkKind::Placement)
    }
}

/// One author's chain among `links`, her placements and withdrawals of
/// one post in one community (6.3): a placement naming nothing starts it,
/// and each link follows the one before. Where links fork, or two
/// placements name nothing, the lowest ID counts; the others count for
/// nothing, and so does whatever names them. At most
/// [`MAX_THREAD_LINKS`] are read. The same whatever order they came in.
///
/// The caller gives the links of one thread and one author: a withdrawal
/// doesn't say which post it's about, only which placement.
pub fn thread_chain(links: &[ThreadLink]) -> Vec<ThreadLink> {
    standing::chain_of(
        links,
        |l| l.id,
        |l| l.kind == ThreadLinkKind::Placement && l.names.is_none(),
        ThreadLink::follows,
        MAX_THREAD_LINKS,
    )
}

/// The placements a chain ends in: those after its last withdrawal. None
/// if it ends in a withdrawal. The post is there when one of them counts
/// (6.3: "that placement, or one before it back to the last withdrawal").
pub fn standing_run(chain: &[ThreadLink]) -> &[ThreadLink] {
    let from = chain
        .iter()
        .rposition(|l| l.kind == ThreadLinkKind::Withdrawal)
        .map_or(0, |i| i + 1);
    &chain[from..]
}

/// What the rules read of a receipt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptFacts {
    pub id: ObjectId,
    pub community: CommunityId,
    pub witness: PublicKey,
    pub placement: ObjectId,
    pub published_ms: i64,
    pub member_basis: IssuerBasis,
}

impl ReceiptFacts {
    pub fn of(id: ObjectId, record: &CommunityRecord) -> Option<Self> {
        let CommunityBody::Receipt(r) = &record.body else {
            return None;
        };
        Some(Self {
            id,
            community: record.community?,
            witness: record.actor,
            placement: r.placement,
            published_ms: crate::parse_rfc3339_ms(&record.published)?,
            member_basis: r.member_basis.clone(),
        })
    }
}

/// Whether `post`, as it came beside a placement, is that placement's
/// post: the object it names, signed by the placement's author, an
/// original post (not a reply, and a reshare is another kind of object),
/// using exactly the files the placement lists. The caller has checked
/// `post`'s signature.
pub fn post_fits(placement: &PlacementFacts, post: &SignedObject) -> Result<()> {
    ensure!(
        post.id() == placement.post,
        "the post beside a placement isn't the one it names"
    );
    ensure!(
        post.signer() == placement.author,
        "a placement and its post are by different identities"
    );
    let Payload::Note(note) = post.stored_payload()? else {
        anyhow::bail!("a placement names an original post, and that isn't one");
    };
    ensure!(!note.is_reply(), "a reply can't be placed as a thread");
    let mut files: Vec<(crate::BlobHash, u64)> = Vec::new();
    for file in note.sized_blobs() {
        if !files.iter().any(|f| f.0 == file.0) {
            files.push(file);
        }
    }
    let mut listed: Vec<(crate::BlobHash, u64)> =
        placement.media.iter().map(|m| (m.blob, m.size)).collect();
    files.sort_unstable_by_key(|f| f.0.to_string());
    listed.sort_unstable_by_key(|f| f.0.to_string());
    ensure!(
        files == listed,
        "a placement lists its post's files, each once, and those aren't they"
    );
    Ok(())
}

/// The files a post uses, each once, as its placement lists them.
pub fn media_of(post: &crate::types::Note) -> Vec<CommunityMedia> {
    let mut files: Vec<CommunityMedia> = Vec::new();
    for (blob, size) in post.sized_blobs() {
        if !files.iter().any(|f| f.blob == blob) {
            files.push(CommunityMedia { blob, size });
        }
    }
    files
}

/// Whether a receipt dated `receipt_ms` is in time for a placement dated
/// `placement_ms`: from 10 minutes before it to 24 hours after it. Read
/// from the two signed dates alone: when a receipt reaches a node changes
/// when that node learns the answer, never the answer.
pub fn in_time(placement_ms: i64, receipt_ms: i64) -> bool {
    receipt_ms >= placement_ms - AHEAD_MS && receipt_ms <= placement_ms + WITNESS_WITHIN_MS
}

/// Whether `receipt` is one of `placement`'s that may count, by the two
/// records alone: it names the placement, in its community, in time, and
/// its witness is neither the placement's author nor its sponsor. Whether
/// the witness was a recognized member then is read from the receipt's
/// basis ([`standing::basis_check`]).
pub fn witnesses(receipt: &ReceiptFacts, placement: &PlacementFacts) -> bool {
    receipt.placement == placement.id
        && receipt.community == placement.community
        && receipt.witness != placement.author
        && Some(receipt.witness) != placement.sponsor()
        && in_time(placement.published_ms, receipt.published_ms)
}

/// Whether `placement` counts, given its receipts whose basis holds: two
/// of them, by different members, that witness it ([`witnesses`]).
pub fn counts<'a>(
    placement: &PlacementFacts,
    proved: impl IntoIterator<Item = &'a ReceiptFacts>,
) -> bool {
    let mut seen: Vec<PublicKey> = Vec::new();
    for r in proved {
        if witnesses(r, placement) && !seen.contains(&r.witness) {
            seen.push(r.witness);
        }
    }
    seen.len() >= WITNESSES
}

/// Whether a node whose clock says `now` is in time to take a placement
/// dated `placement_ms` on its authority, and to sign for it: dated at
/// most 24 hours back and at most 10 minutes ahead. A node that meets it
/// later goes by the receipts alone.
pub fn fresh(placement_ms: i64, now: i64) -> bool {
    now - placement_ms <= WITNESS_WITHIN_MS && placement_ms - now <= AHEAD_MS
}

/// Whether a placement dated `placement_ms`, taken fresh and not yet
/// confirmed, is still shown and served at `now`: for 72 hours from its
/// date.
pub fn shown_unconfirmed(placement_ms: i64, now: i64) -> bool {
    now - placement_ms < UNCONFIRMED_FOR_MS
}

#[cfg(test)]
mod tests {
    use iroh_base::SecretKey;

    use super::*;
    use crate::community::{KindScope, Scope};
    use crate::types::Note;

    fn key(byte: u8) -> SecretKey {
        SecretKey::from_bytes(&[byte; 32])
    }

    fn id(n: u32) -> ObjectId {
        let mut b = [0u8; 32];
        b[..4].copy_from_slice(&n.to_be_bytes());
        ObjectId::from_bytes(b)
    }

    fn community() -> CommunityId {
        CommunityId::from_bytes([7; 32])
    }

    const T0: i64 = 1_800_000_000_000;
    const HOUR: i64 = 60 * 60 * 1000;

    fn record_at(by: &SecretKey, at: i64, body: CommunityBody) -> CommunityRecord {
        CommunityRecord {
            actor: by.public(),
            published: crate::rfc3339_from_ms(at as u64),
            community: Some(community()),
            body,
        }
    }

    fn writer() -> Authority {
        Authority::Writer {
            writer_basis: WriterBasis::Founding,
            member_basis: IssuerBasis::Founding,
        }
    }

    fn placement(by: &SecretKey, at: i64, authority: Authority) -> PlacementFacts {
        let record = record_at(
            by,
            at,
            CommunityBody::Placement(Placement {
                post: id(5),
                media: Vec::new(),
                authority,
                after: None,
            }),
        );
        PlacementFacts::of(id(100), &record).unwrap()
    }

    fn receipt(by: &SecretKey, n: u32, at: i64) -> ReceiptFacts {
        let record = record_at(
            by,
            at,
            CommunityBody::Receipt(Receipt {
                placement: id(100),
                member_basis: IssuerBasis::Founding,
            }),
        );
        ReceiptFacts::of(id(n), &record).unwrap()
    }

    #[test]
    fn both_kinds_round_trip_in_the_content_scope_and_make_nothing_essential() {
        let alice = key(1);
        let bob = key(2);
        let cases = [
            (
                CommunityBody::Placement(Placement {
                    post: id(5),
                    media: vec![CommunityMedia {
                        blob: crate::BlobHash::from_bytes([3; 32]),
                        size: 10,
                    }],
                    authority: Authority::Sponsorship {
                        sponsorship: id(9),
                        sponsor: bob.public(),
                    },
                    after: Some(id(8)),
                }),
                "placement",
                vec![id(8)],
            ),
            (
                CommunityBody::Placement(Placement {
                    post: id(5),
                    media: Vec::new(),
                    authority: Authority::Writer {
                        writer_basis: WriterBasis::Recognition {
                            recognition: id(20),
                            acceptance: id(21),
                        },
                        member_basis: IssuerBasis::Vouchers {
                            vouchers: vec![id(30), id(31)],
                        },
                    },
                    after: None,
                }),
                "placement",
                Vec::new(),
            ),
            (
                CommunityBody::Receipt(Receipt {
                    placement: id(100),
                    member_basis: IssuerBasis::Vouchers {
                        vouchers: vec![id(30), id(31)],
                    },
                }),
                "receipt",
                vec![id(100), id(30), id(31)],
            ),
        ];
        for (body, kind, kept_with) in cases {
            let record = record_at(&alice, T0, body);
            let signed = SignedObject::sign(&alice, &Payload::Community(record.clone())).unwrap();
            let Payload::Community(back) = signed.verify().unwrap() else {
                panic!("not a community record");
            };
            assert_eq!(back, record);
            assert_eq!(back.body.kind(), kind);
            assert_eq!(back.body.scope(), KindScope::Is(Scope::Content));
            // Nothing a placement or a receipt names is essential for it
            // (6.0a): only its founding record is a dependency.
            assert_eq!(back.dependencies(), vec![community().founding()]);
            assert_eq!(back.kept_with(), kept_with, "{kind}");
            assert!(back.place().is_none());
        }
    }

    #[test]
    fn a_placement_lists_its_files_once_and_names_another_as_its_sponsor() {
        let alice = key(1);
        let file = |b: u8, size| CommunityMedia {
            blob: crate::BlobHash::from_bytes([b; 32]),
            size,
        };
        let with = |media, authority| {
            SignedObject::sign(
                &alice,
                &Payload::Community(record_at(
                    &alice,
                    T0,
                    CommunityBody::Placement(Placement {
                        post: id(5),
                        media,
                        authority,
                        after: None,
                    }),
                )),
            )
        };
        assert!(with(vec![file(1, 10), file(2, 10)], writer()).is_ok());
        let twice = with(vec![file(1, 10), file(1, 10)], writer()).unwrap_err();
        assert!(
            format!("{twice:#}").contains("same file twice"),
            "{twice:#}"
        );
        assert!(with(vec![file(1, 0)], writer()).is_err());
        let many = (0..=MAX_PLACEMENT_MEDIA as u8)
            .map(|b| file(b, 10))
            .collect();
        assert!(with(many, writer()).is_err());
        let own = with(
            Vec::new(),
            Authority::Sponsorship {
                sponsorship: id(9),
                sponsor: alice.public(),
            },
        )
        .unwrap_err();
        assert!(format!("{own:#}").contains("own sponsorship"), "{own:#}");
    }

    /// Two receipts by different members count, and nothing less: one,
    /// two by one member, the author's own, the sponsor's.
    #[test]
    fn a_placement_counts_with_two_members_receipts_and_nothing_less() {
        let (alice, bob, jimmy, kim) = (key(1), key(2), key(3), key(4));
        let p = placement(&alice, T0, writer());
        let (b, j) = (receipt(&bob, 1, T0 + HOUR), receipt(&jimmy, 2, T0 + HOUR));
        assert!(counts(&p, [&b, &j]));
        assert!(!counts(&p, [&b]));
        let b2 = receipt(&bob, 3, T0 + 2 * HOUR);
        assert!(!counts(&p, [&b, &b2]), "two from one member");
        let own = receipt(&alice, 4, T0 + HOUR);
        assert!(!counts(&p, [&b, &own]), "the author's own");

        // Kim's post, placed by Alice's sponsorship: Alice's receipt
        // doesn't count, and the same receipts do for a Writer's.
        let sponsored = placement(
            &kim,
            T0,
            Authority::Sponsorship {
                sponsorship: id(9),
                sponsor: alice.public(),
            },
        );
        assert!(!counts(&sponsored, [&b, &own]), "the sponsor's");
        assert!(counts(&sponsored, [&b, &j]));

        // A receipt of another placement, or of another community.
        let mut other = receipt(&jimmy, 5, T0 + HOUR);
        other.placement = id(101);
        assert!(!counts(&p, [&b, &other]));
        let mut elsewhere = receipt(&jimmy, 6, T0 + HOUR);
        elsewhere.community = CommunityId::from_bytes([8; 32]);
        assert!(!counts(&p, [&b, &elsewhere]));
    }

    /// A receipt counts by its signed date alone: from 10 minutes before
    /// the placement's to 24 hours after it.
    #[test]
    fn a_receipt_is_in_time_from_ten_minutes_before_to_a_day_after() {
        assert!(in_time(T0, T0));
        assert!(in_time(T0, T0 - AHEAD_MS));
        assert!(!in_time(T0, T0 - AHEAD_MS - 1));
        assert!(in_time(T0, T0 + WITNESS_WITHIN_MS));
        assert!(!in_time(T0, T0 + WITNESS_WITHIN_MS + 1));

        // A witness's clock: the placement at most a day back, at most 10
        // minutes ahead.
        assert!(fresh(T0, T0 + WITNESS_WITHIN_MS));
        assert!(!fresh(T0, T0 + WITNESS_WITHIN_MS + 1));
        assert!(fresh(T0, T0 - AHEAD_MS));
        assert!(!fresh(T0, T0 - AHEAD_MS - 1));

        // Unconfirmed, it's shown for 72 hours from its date.
        assert!(shown_unconfirmed(T0, T0 + UNCONFIRMED_FOR_MS - 1));
        assert!(!shown_unconfirmed(T0, T0 + UNCONFIRMED_FOR_MS));
    }

    fn post(by: &SecretKey, in_reply_to: Option<ObjectId>) -> SignedObject {
        SignedObject::sign(
            by,
            &Payload::Note(Note {
                actor: by.public(),
                content: "The first crocuses are out.".into(),
                published: crate::rfc3339_from_ms(T0 as u64),
                attachment: Vec::new(),
                in_reply_to,
            }),
        )
        .unwrap()
    }

    #[test]
    fn a_placements_post_is_the_one_it_names_by_its_author_and_no_reply() {
        let (alice, kim) = (key(1), key(4));
        let hers = post(&alice, None);
        let mut p = placement(&alice, T0, writer());
        p.post = hers.id();
        post_fits(&p, &hers).unwrap();

        let another = post(&kim, None);
        let e = post_fits(&p, &another).unwrap_err();
        assert!(format!("{e:#}").contains("isn't the one it names"), "{e:#}");

        // Kim's post under Alice's name: one identity signs both.
        let mut stolen = p.clone();
        stolen.post = another.id();
        let e = post_fits(&stolen, &another).unwrap_err();
        assert!(format!("{e:#}").contains("different identities"), "{e:#}");

        let reply = post(&alice, Some(id(77)));
        let mut under = p.clone();
        under.post = reply.id();
        let e = post_fits(&under, &reply).unwrap_err();
        assert!(format!("{e:#}").contains("reply"), "{e:#}");

        // A file the post doesn't use.
        let mut extra = p.clone();
        extra.media.push(CommunityMedia {
            blob: crate::BlobHash::from_bytes([3; 32]),
            size: 10,
        });
        let e = post_fits(&extra, &hers).unwrap_err();
        assert!(format!("{e:#}").contains("files"), "{e:#}");
    }

    #[test]
    fn a_second_placement_follows_its_authors_earlier_one_of_the_same_post() {
        let (alice, kim) = (key(1), key(4));
        let first = placement(&alice, T0, writer());
        let mut second = placement(&alice, T0 + DAY_MS, writer());
        second.id = id(101);
        second.after = Some(first.id);
        assert!(second.follows(&first));

        let mut same_day = second.clone();
        same_day.published_ms = T0;
        assert!(!same_day.follows(&first), "not dated after it");
        let mut hers = placement(&kim, T0, writer());
        hers.id = first.id;
        assert!(!second.follows(&hers), "another author's");
        let mut other_post = first.clone();
        other_post.post = id(6);
        assert!(!second.follows(&other_post), "another post");
    }

    fn link(n: u32, by: &SecretKey, at: i64, body: CommunityBody) -> ThreadLink {
        ThreadLink::of(id(n), &record_at(by, at, body)).unwrap()
    }

    fn placed(n: u32, by: &SecretKey, at: i64, after: Option<u32>) -> ThreadLink {
        let body = CommunityBody::Placement(Placement {
            post: id(5),
            media: Vec::new(),
            authority: writer(),
            after: after.map(id),
        });
        link(n, by, at, body)
    }

    fn withdrawn(n: u32, by: &SecretKey, at: i64, placement: u32) -> ThreadLink {
        let body = CommunityBody::PlacementWithdrawal(PlacementWithdrawal {
            placement: id(placement),
        });
        link(n, by, at, body)
    }

    fn ids(links: &[ThreadLink]) -> Vec<ObjectId> {
        links.iter().map(|l| l.id).collect()
    }

    /// The chain of `links`, which is the same in every rotation and
    /// reversed: it's read from the set, not from an order of arrival.
    fn read(links: &[ThreadLink]) -> Vec<ThreadLink> {
        let chain = thread_chain(links);
        let mut turned = links.to_vec();
        for _ in 0..links.len() {
            turned.rotate_left(1);
            assert_eq!(thread_chain(&turned), chain);
            let back: Vec<ThreadLink> = turned.iter().rev().cloned().collect();
            assert_eq!(thread_chain(&back), chain);
        }
        chain
    }

    /// Alice places a post, takes it out and puts it back: the chain
    /// ends in a placement after a withdrawal, and only what follows the
    /// withdrawal can show the post.
    #[test]
    fn a_post_taken_out_and_put_back_is_one_chain() {
        let alice = key(1);
        let links = [
            placed(1, &alice, T0, None),
            withdrawn(2, &alice, T0 + HOUR, 1),
            placed(3, &alice, T0 + 2 * HOUR, Some(2)),
        ];
        let chain = read(&links);
        assert_eq!(ids(&chain), [id(1), id(2), id(3)]);
        assert_eq!(ids(standing_run(&chain)), [id(3)]);
        // Before she put it back there was nothing to show.
        let chain = read(&links[..2]);
        assert!(standing_run(&chain).is_empty());
        // And before she took it out, the first.
        assert_eq!(ids(standing_run(&read(&links[..1]))), [id(1)]);
        // A placement that wasn't confirmed and the one after it stand
        // together (6.1): either may count.
        let again = [
            placed(1, &alice, T0, None),
            placed(4, &alice, T0 + 30 * HOUR, Some(1)),
        ];
        assert_eq!(ids(standing_run(&read(&again))), [id(1), id(4)]);
    }

    /// Where the chain forks the lowest ID counts, and what names the
    /// other counts for nothing: a withdrawal and a second placement
    /// that both name the first.
    #[test]
    fn a_fork_in_a_threads_chain_is_settled_by_the_lowest_id() {
        let alice = key(1);
        let links = [
            placed(1, &alice, T0, None),
            withdrawn(7, &alice, T0 + HOUR, 1),
            placed(6, &alice, T0 + 30 * HOUR, Some(1)),
            // Names the withdrawal, which doesn't count.
            placed(2, &alice, T0 + 40 * HOUR, Some(7)),
        ];
        let chain = read(&links);
        assert_eq!(ids(&chain), [id(1), id(6)]);
        assert_eq!(ids(standing_run(&chain)), [id(1), id(6)]);
        // Two placements that name nothing: the lowest ID starts it.
        let links = [
            placed(9, &alice, T0, None),
            placed(8, &alice, T0 + HOUR, None),
            withdrawn(3, &alice, T0 + 2 * HOUR, 9),
        ];
        assert_eq!(ids(&read(&links)), [id(8)]);
    }

    /// A link follows only its own author's, dated before it; a
    /// withdrawal follows a placement and nothing else; and the chain
    /// reads 16 links and no more.
    #[test]
    fn a_threads_links_follow_their_authors_earlier_ones_up_to_sixteen() {
        let (alice, mallory) = (key(1), key(2));
        let first = placed(1, &alice, T0, None);
        assert!(!withdrawn(2, &mallory, T0 + HOUR, 1).follows(&first));
        assert!(!withdrawn(2, &alice, T0, 1).follows(&first));
        assert!(!withdrawn(2, &alice, T0 - HOUR, 1).follows(&first));
        let out = withdrawn(2, &alice, T0 + HOUR, 1);
        assert!(out.follows(&first));
        assert!(!withdrawn(3, &alice, T0 + 2 * HOUR, 2).follows(&out));
        assert!(!placed(3, &mallory, T0 + 2 * HOUR, Some(2)).follows(&out));
        assert!(placed(3, &alice, T0 + 2 * HOUR, Some(2)).follows(&out));

        let mut links = vec![placed(1, &alice, T0, None)];
        for n in 2..=20u32 {
            let at = T0 + i64::from(n) * HOUR;
            links.push(match n % 2 {
                0 => withdrawn(n, &alice, at, n - 1),
                _ => placed(n, &alice, at, Some(n - 1)),
            });
        }
        let chain = read(&links);
        assert_eq!(chain.len(), MAX_THREAD_LINKS);
        // The 16th is a withdrawal: past it the chain stays as it is.
        assert!(standing_run(&chain).is_empty());
    }

    /// A carried delete counts by its proof alone: the post's own signed
    /// delete, by the identity that signed the placement. The author's
    /// own needs none.
    #[test]
    fn a_placements_delete_is_its_authors_or_carries_the_posts_own() {
        let (alice, carrier, mallory) = (key(1), key(8), key(2));
        let p = placement(&alice, T0, writer());
        let ordinary = |by: &SecretKey, post: ObjectId| {
            SignedObject::sign(
                by,
                &Payload::Delete(crate::types::Delete {
                    actor: by.public(),
                    object: post,
                    published: crate::rfc3339_from_ms(T0 as u64),
                }),
            )
            .unwrap()
        };
        let delete = |by: &SecretKey, proof: Option<SignedObject>| {
            record_at(
                by,
                T0 + HOUR,
                CommunityBody::Delete(crate::community::CommunityDelete {
                    object: p.id,
                    proof: proof.map(Box::new),
                }),
            )
        };
        assert!(deletes_placement(&delete(&alice, None), &p));
        assert!(!deletes_placement(&delete(&mallory, None), &p));
        assert!(deletes_placement(
            &delete(&carrier, Some(ordinary(&alice, p.post))),
            &p
        ));
        // Mallory's own delete of Alice's post proves nothing, and nor
        // does Alice's delete of another post.
        assert!(!deletes_placement(
            &delete(&carrier, Some(ordinary(&mallory, p.post))),
            &p
        ));
        assert!(!deletes_placement(
            &delete(&carrier, Some(ordinary(&alice, id(77)))),
            &p
        ));
        // A proof that isn't a delete is refused with the record.
        let record = delete(&carrier, Some(post(&alice, None)));
        assert!(check_record(&record).is_err());
    }
}
