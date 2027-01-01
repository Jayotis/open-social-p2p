//! Fixed samples of what nodes sign and send (the consolidation's
//! protocol baseline, 2026-12-10): every signed kind, built from fixed keys
//! and values, and `wire_samples.txt` recording each one's JSON. The test
//! fails if a sample is written differently now, or if a recorded one no
//! longer reads back as the same bytes: either would change what other
//! nodes accept. A signed sample also keeps its ID, must still verify, and
//! its payload must write back to the bytes that were signed, or a node
//! that writes it again gives it another ID.
//!
//! When a format changes on purpose, write the record again with
//! `OSP_WRITE_WIRE=1 cargo test -p osp-proto --lib wire_samples` and commit
//! it, so the change shows in review.

use std::path::Path;

use anyhow::{Result, ensure};
use serde::{Serialize, de::DeserializeOwned};

use iroh_base::{CustomAddr, TransportAddr};

use crate::{
    BlobHash, BoundEndpoint, CommunityBody, CommunityId, CommunityRecord, EndpointAddr, EndpointId,
    ObjectId, Payload, SecretKey, SignedObject,
    binding::{EndpointBinding, EndpointKind},
    closing::{ThreadClosure, ThreadReopening},
    community::{
        Beside, CommunityDelete, CommunityRequest, CommunityResponse, HeldRecord,
        IntroductionOutcome, Participation, Scope, ThreadId, Withdrawal,
    },
    governance::{
        Acceptance, Approval, Change, Entry, Proposal, Resignation, Revision, RevisionRef,
        WithdrawalOfConsent,
    },
    machine::{
        IntroduceRequest, ListedReshare, ListingEntry, ListingItem, MachineInfo, MachineRecord,
        MachineRequest, MachineResponse,
    },
    object::CertifiedKey,
    placement::{Authority, Placement, PlacementWithdrawal, Receipt},
    reply::{Reply, ReplyText},
    social::{
        CarriedVouch, CircuitOffer, HostingReshare, OutboxEntry, PlacedAt, ReplyState,
        SocialRequest, SocialResponse, SponsorAnswer,
    },
    sponsorship::{Sponsorship, SponsorshipWithdrawal, WriterBasis},
    standing::{IssuerBasis, MembershipReactivation, MembershipVoucher, MembershipWithdrawal},
    types::{
        Announce, Attachment, BlobRef, Delete, EarlierKeys, ForwardDelete, Key, Like, MediaKind,
        Note, Person, ProfileLink, Serves, Undo, Vouch, VouchKind,
    },
    work::DayAssignment,
    writer::{ModeratorBasis, Nomination, WriterAcceptance, WriterRecognition, WriterResignation},
};

mod client;

/// The record of every sample, under the crate's directory.
const RECORD: &str = "src/wire_samples.txt";

/// One sample: its label, what's recorded of it, and how to read a recorded
/// one back from the JSON that's sent: what's then recorded of it.
struct Sample {
    label: String,
    fields: Vec<String>,
    reread: fn(&str) -> Result<Vec<String>>,
}

impl Sample {
    /// Its line in the record: its label and fields, by tabs. JSON escapes
    /// tabs in strings, so none is ever inside a field.
    fn line(&self) -> String {
        format!("{}\t{}", self.label, self.fields.join("\t"))
    }
}

/// A value sent as JSON. Recorded: the JSON.
fn sent<T: Serialize + DeserializeOwned>(label: &str, value: &T) -> Sample {
    Sample {
        label: label.into(),
        fields: vec![serde_json::to_string(value).unwrap()],
        reread: |s| Ok(vec![serde_json::to_string(&serde_json::from_str::<T>(s)?)?]),
    }
}

/// A signed object. Recorded: its ID, the payload's JSON it signs (sent
/// encoded, so shown here for review), and the object's JSON. Read back,
/// it must verify, and its payload must write back to the signed bytes.
fn signed(label: &str, obj: &SignedObject) -> Sample {
    fn fields(obj: &SignedObject) -> Result<Vec<String>> {
        Ok(vec![
            obj.id().to_string(),
            String::from_utf8(obj.payload_bytes().to_vec())?,
            serde_json::to_string(obj)?,
        ])
    }
    Sample {
        label: label.into(),
        fields: fields(obj).unwrap(),
        reread: |s| {
            let obj: SignedObject = serde_json::from_str(s)?;
            let payload = obj.verify()?;
            ensure!(
                serde_json::to_vec(&payload)? == obj.payload_bytes(),
                "its payload doesn't write back to the bytes that were signed"
            );
            fields(&obj)
        },
    }
}

fn key(n: u8) -> SecretKey {
    SecretKey::from_bytes(&[n; 32])
}

fn id(n: u8) -> ObjectId {
    ObjectId::from_bytes([n; 32])
}

fn blob(n: u8) -> BlobHash {
    BlobHash::from_bytes([n; 32])
}

fn endpoint(n: u8) -> EndpointId {
    key(n).public()
}

/// 2026-12-10T12:00:00Z, and `minutes` later.
fn at(minutes: u64) -> String {
    crate::rfc3339_from_ms(SINCE_MS + minutes * 60_000)
}

const SINCE_MS: u64 = 1_796_904_000_000;
const ALICE: u8 = 1;
const KIM: u8 = 2;

fn record(by: u8, community: Option<CommunityId>, body: CommunityBody) -> Result<SignedObject> {
    let payload = Payload::Community(CommunityRecord {
        actor: key(by).public(),
        published: at(1),
        community,
        body,
    });
    SignedObject::sign(&key(by), &payload)
}

fn sign(by: u8, payload: Payload) -> SignedObject {
    SignedObject::sign(&key(by), &payload).unwrap()
}

/// Kim's profile, with only what a profile must have.
fn kim_profile() -> SignedObject {
    sign(
        KIM,
        Payload::Person(Person {
            actor: key(KIM).public(),
            name: "Kim".into(),
            summary: None,
            discoverable: false,
            nodes: vec![endpoint(12)],
            media_endpoints: Vec::new(),
            icon: None,
            attachment: Vec::new(),
            published: at(0),
        }),
    )
}

fn kim_note() -> SignedObject {
    sign(
        KIM,
        Payload::Note(Note {
            actor: key(KIM).public(),
            content: "Tomatoes are in".into(),
            published: at(3),
            attachment: Vec::new(),
            in_reply_to: None,
        }),
    )
}

/// Kim's reply to Alice's post.
fn kim_reply() -> SignedObject {
    sign(
        KIM,
        Payload::Note(Note {
            actor: key(KIM).public(),
            content: "Mine too".into(),
            published: at(3),
            attachment: Vec::new(),
            in_reply_to: Some(id(9)),
        }),
    )
}

/// What Kim's node, `node`, says of one of its endpoints.
fn bound(kind: EndpointKind, n: u8) -> BoundEndpoint {
    BoundEndpoint {
        binding: EndpointBinding::new(&key(12), &key(n), kind, SINCE_MS),
        addr: address(n),
    }
}

/// An address with one of each kind of way to reach it.
fn address(n: u8) -> EndpointAddr {
    EndpointAddr::from_parts(
        endpoint(n),
        [
            TransportAddr::Relay("https://relay.example.org./".parse().unwrap()),
            TransportAddr::Ip("192.0.2.7:4433".parse().unwrap()),
            TransportAddr::Ip("[2001:db8::7]:4433".parse().unwrap()),
            TransportAddr::Custom(CustomAddr::from_parts(0x5e, &[1, 2, 3])),
        ],
    )
}

/// Every signed kind, and each variant of the enums inside them.
fn signed_samples() -> Vec<Sample> {
    let alice = key(ALICE).public();
    let kim = key(KIM).public();
    let person = Person {
        actor: alice,
        name: "Alice".into(),
        summary: Some("Gardener".into()),
        discoverable: true,
        nodes: vec![endpoint(10)],
        media_endpoints: vec![EndpointBinding::new(
            &key(10),
            &key(11),
            EndpointKind::Media,
            SINCE_MS,
        )],
        icon: Some(BlobRef {
            blob: blob(1),
            size: 2048,
            media_type: "image/webp".into(),
        }),
        attachment: vec![ProfileLink {
            name: "Site".into(),
            value: "https://example.org".into(),
        }],
        published: at(0),
    };
    let note = Note {
        actor: alice,
        content: "Tomatoes are in".into(),
        published: at(2),
        attachment: vec![Attachment {
            kind: MediaKind::Video,
            media_type: "video/mp4".into(),
            blob: blob(2),
            size: 1_000_000,
            width: 1280,
            height: 720,
            duration_ms: Some(8000),
            name: Some("A tomato".into()),
            thumbnail: Some(BlobRef {
                blob: blob(3),
                size: 4096,
                media_type: "image/webp".into(),
            }),
            profile: "v1-720p".into(),
        }],
        in_reply_to: None,
    };
    let plain_note = Note {
        actor: alice,
        content: "Hello".into(),
        published: at(3),
        attachment: Vec::new(),
        in_reply_to: None,
    };
    let mut out = vec![
        signed(
            "Person",
            &SignedObject::sign(&key(ALICE), &Payload::Person(person)).unwrap(),
        ),
        signed(
            "Note",
            &SignedObject::sign(&key(ALICE), &Payload::Note(note)).unwrap(),
        ),
        signed("Note reply", &kim_reply()),
        signed("Person bare", &kim_profile()),
        signed(
            "Announce",
            &SignedObject::sign(
                &key(KIM),
                &Payload::Announce(Announce {
                    actor: kim,
                    object: id(4),
                    object_actor: alice,
                    published: at(4),
                    hosting: true,
                }),
            )
            .unwrap(),
        ),
        signed(
            "Delete",
            &SignedObject::sign(
                &key(ALICE),
                &Payload::Delete(Delete {
                    actor: alice,
                    object: id(4),
                    published: at(5),
                }),
            )
            .unwrap(),
        ),
        signed(
            "ForwardDelete",
            &SignedObject::sign(
                &key(KIM),
                &Payload::ForwardDelete(ForwardDelete {
                    actor: kim,
                    delete: id(5),
                    published: at(6),
                }),
            )
            .unwrap(),
        ),
        signed(
            "Like",
            &SignedObject::sign(
                &key(KIM),
                &Payload::Like(Like {
                    actor: kim,
                    object: id(4),
                    published: at(7),
                }),
            )
            .unwrap(),
        ),
        signed(
            "Undo",
            &SignedObject::sign(
                &key(KIM),
                &Payload::Undo(Undo {
                    actor: kim,
                    object: id(6),
                    published: at(8),
                }),
            )
            .unwrap(),
        ),
        signed(
            "Serves",
            &SignedObject::sign(
                &key(KIM),
                &Payload::Serves(Serves {
                    actor: kim,
                    endpoint: key(12).public(),
                    published: at(3),
                }),
            )
            .unwrap(),
        ),
    ];
    for (kind, name) in [
        (VouchKind::Reshare, "Vouch reshare"),
        (VouchKind::FoundEarly, "Vouch found early"),
    ] {
        let vouch = Payload::Vouch(Vouch {
            actor: alice,
            subject: kim,
            kind,
            valid_until: at(60 * 24 * 90),
            published: at(9),
        });
        out.push(signed(
            name,
            &SignedObject::sign(&key(ALICE), &vouch).unwrap(),
        ));
    }
    // Key certificates of both kinds, and a note signed with a certified
    // key rather than the identity key.
    for (earlier, name) in [
        (EarlierKeys::Retired, "Key retired"),
        (EarlierKeys::Revoked, "Key revoked"),
    ] {
        let cert = Payload::Key(Key {
            actor: alice,
            key: key(20).public(),
            published: at(10),
            earlier_keys: earlier,
        });
        out.push(signed(
            name,
            &SignedObject::sign(&key(ALICE), &cert).unwrap(),
        ));
    }
    let certified =
        CertifiedKey::certify(&key(ALICE), key(20), at(10), EarlierKeys::Retired).unwrap();
    out.push(signed(
        "Note by a certified key",
        &SignedObject::sign_certified(&certified, &Payload::Note(plain_note)).unwrap(),
    ));
    out.extend(community_samples());
    out
}

/// Every community record kind, and each variant of the enums inside.
fn community_samples() -> Vec<Sample> {
    let c = Some(CommunityId::from_bytes([30; 32]));
    let kim = key(KIM).public();
    let vouchers = IssuerBasis::Vouchers {
        vouchers: vec![id(31), id(32)],
    };
    let bodies: Vec<(&str, u8, CommunityBody)> = vec![
        (
            "Delete",
            ALICE,
            CommunityBody::Delete(CommunityDelete::own(id(33))),
        ),
        (
            "Participation",
            KIM,
            CommunityBody::Participation(Participation {}),
        ),
        (
            "Withdrawal",
            KIM,
            CommunityBody::Withdrawal(Withdrawal {
                declaration: id(34),
            }),
        ),
        (
            "Proposal",
            ALICE,
            CommunityBody::Proposal(Proposal {
                base: RevisionRef {
                    height: 3,
                    id: id(35),
                },
                changes: vec![Change::PromoteModerator { candidate: kim }],
            }),
        ),
        (
            "Approval",
            ALICE,
            CommunityBody::Approval(Approval {
                proposal: id(36),
                until: at(60 * 24 * 14),
            }),
        ),
        (
            "Acceptance",
            KIM,
            CommunityBody::Acceptance(Acceptance {
                proposal: id(36),
                until: at(60 * 24 * 14),
            }),
        ),
        (
            "WithdrawalOfConsent",
            KIM,
            CommunityBody::WithdrawalOfConsent(WithdrawalOfConsent { consent: id(37) }),
        ),
        (
            "Resignation",
            KIM,
            CommunityBody::Resignation(Resignation {
                appointment: id(38),
            }),
        ),
        (
            "Revision",
            ALICE,
            CommunityBody::Revision(Revision {
                height: 4,
                previous: id(35),
                as_of: at(20),
                entries: vec![
                    Entry::Proposal {
                        proposal: id(36),
                        approvals: vec![id(39), id(40)],
                        acceptance: Some(id(41)),
                        evidence: Vec::new(),
                    },
                    Entry::Resignation {
                        resignation: id(43),
                    },
                ],
            }),
        ),
        (
            "MembershipVoucher founding",
            ALICE,
            CommunityBody::MembershipVoucher(MembershipVoucher {
                subject: kim,
                renews: None,
                issuer_basis: IssuerBasis::Founding,
                policy: 0,
            }),
        ),
        (
            "MembershipVoucher vouchers",
            ALICE,
            CommunityBody::MembershipVoucher(MembershipVoucher {
                subject: kim,
                renews: Some(id(44)),
                issuer_basis: vouchers.clone(),
                policy: 0,
            }),
        ),
        (
            "MembershipWithdrawal",
            KIM,
            CommunityBody::MembershipWithdrawal(MembershipWithdrawal {
                after: Some(id(45)),
            }),
        ),
        (
            "MembershipReactivation",
            KIM,
            CommunityBody::MembershipReactivation(MembershipReactivation { withdrawal: id(46) }),
        ),
        (
            "Nomination",
            ALICE,
            CommunityBody::Nomination(Nomination { subject: kim }),
        ),
        (
            "WriterRecognition founding",
            ALICE,
            CommunityBody::WriterRecognition(WriterRecognition {
                subject: kim,
                moderator_basis: ModeratorBasis::Founding,
                member_basis: IssuerBasis::Founding,
            }),
        ),
        (
            "WriterRecognition revision",
            ALICE,
            CommunityBody::WriterRecognition(WriterRecognition {
                subject: kim,
                moderator_basis: ModeratorBasis::Revision { revision: id(47) },
                member_basis: vouchers.clone(),
            }),
        ),
        (
            "WriterAcceptance",
            KIM,
            CommunityBody::WriterAcceptance(WriterAcceptance {
                recognition: id(48),
            }),
        ),
        (
            "WriterResignation",
            KIM,
            CommunityBody::WriterResignation(WriterResignation {
                recognition: id(48),
            }),
        ),
        (
            "Sponsorship founding",
            ALICE,
            CommunityBody::Sponsorship(Sponsorship {
                post: id(49),
                author: kim,
                writer_basis: WriterBasis::Founding,
                member_basis: IssuerBasis::Founding,
            }),
        ),
        (
            "Sponsorship recognition",
            ALICE,
            CommunityBody::Sponsorship(Sponsorship {
                post: id(49),
                author: kim,
                writer_basis: WriterBasis::Recognition {
                    recognition: id(48),
                    acceptance: id(50),
                },
                member_basis: vouchers.clone(),
            }),
        ),
        (
            "Sponsorship revision",
            ALICE,
            CommunityBody::Sponsorship(Sponsorship {
                post: id(49),
                author: kim,
                writer_basis: WriterBasis::Revision { revision: id(47) },
                member_basis: IssuerBasis::Founding,
            }),
        ),
        (
            "SponsorshipWithdrawal",
            ALICE,
            CommunityBody::SponsorshipWithdrawal(SponsorshipWithdrawal {
                sponsorship: id(51),
            }),
        ),
        // A Writer's placement of her own post (ADR 0049, 6.1), with the
        // files the post uses.
        (
            "Placement writer",
            ALICE,
            CommunityBody::Placement(Placement {
                post: id(52),
                media: vec![crate::community::CommunityMedia {
                    blob: blob(3),
                    size: 1_024,
                }],
                authority: Authority::Writer {
                    writer_basis: WriterBasis::Founding,
                    member_basis: vouchers.clone(),
                },
                after: None,
            }),
        ),
        // Kim's, by Alice's sponsorship, after one of hers that wasn't
        // confirmed.
        (
            "Placement sponsored",
            KIM,
            CommunityBody::Placement(Placement {
                post: id(49),
                media: Vec::new(),
                authority: Authority::Sponsorship {
                    sponsorship: id(51),
                    sponsor: key(ALICE).public(),
                },
                after: Some(id(53)),
            }),
        ),
        (
            "Receipt",
            ALICE,
            CommunityBody::Receipt(Receipt {
                placement: id(54),
                member_basis: IssuerBasis::Founding,
            }),
        ),
        // A newcomer's emoji reply to a post (ADR 0049, 6.2): no parent
        // and no basis.
        (
            "Reply emoji",
            KIM,
            CommunityBody::Reply(Reply {
                thread: ThreadId::from_bytes([55; 32]),
                parent: None,
                declaration: id(33),
                basis: None,
                text: ReplyText::new([7; 16], "\u{1F44D}").hash().unwrap(),
                profile: false,
            }),
        ),
        // A text reply under another, by an author one member's node
        // vouched for.
        (
            "Reply text",
            KIM,
            CommunityBody::Reply(Reply {
                thread: ThreadId::from_bytes([55; 32]),
                parent: Some(id(56)),
                declaration: id(33),
                basis: Some(IssuerBasis::Vouchers {
                    vouchers: vec![id(40)],
                }),
                text: ReplyText::new([7; 16], "It looks like blight.")
                    .hash()
                    .unwrap(),
                profile: false,
            }),
        ),
        // Stage 6.6 (ADR 0047, amended 2027-01-01): its author agreed that
        // their profile goes with it here.
        (
            "Reply with its author's yes",
            KIM,
            CommunityBody::Reply(Reply {
                thread: ThreadId::from_bytes([55; 32]),
                parent: None,
                declaration: id(33),
                basis: Some(IssuerBasis::Founding),
                text: ReplyText::new([7; 16], "Mine too").hash().unwrap(),
                profile: true,
            }),
        ),
        // Stage 6.3 (ADR 0049): a post taken out of a community, a
        // thread closed and reopened, and a post's own signed delete
        // carried by another node, under a key made for it.
        (
            "PlacementWithdrawal",
            KIM,
            CommunityBody::PlacementWithdrawal(PlacementWithdrawal { placement: id(57) }),
        ),
        (
            "ThreadClosure",
            ALICE,
            CommunityBody::ThreadClosure(ThreadClosure {
                thread: ThreadId::from_bytes([55; 32]),
                after: None,
            }),
        ),
        (
            "ThreadClosure after a reopening",
            ALICE,
            CommunityBody::ThreadClosure(ThreadClosure {
                thread: ThreadId::from_bytes([55; 32]),
                after: Some(id(58)),
            }),
        ),
        (
            "ThreadReopening",
            ALICE,
            CommunityBody::ThreadReopening(ThreadReopening { closure: id(59) }),
        ),
        (
            "Delete carried",
            ALICE,
            CommunityBody::Delete(CommunityDelete {
                object: id(57),
                proof: Some(Box::new(
                    SignedObject::sign(
                        &key(KIM),
                        &Payload::Delete(Delete {
                            actor: key(KIM).public(),
                            object: id(49),
                            published: at(5),
                        }),
                    )
                    .unwrap(),
                )),
            }),
        ),
    ];
    bodies
        .into_iter()
        .map(|(name, by, body)| {
            let obj = record(by, c, body).unwrap_or_else(|e| panic!("{name}: {e:#}"));
            signed(&format!("Community {name}"), &obj)
        })
        .collect()
}

/// Every request and answer nodes send each other, on the social,
/// community and machine protocols, and each variant of the enums inside.
fn message_samples() -> Vec<Sample> {
    let alice = key(ALICE).public();
    let kim = key(KIM).public();
    let c = CommunityId::from_bytes([30; 32]);
    let profile = kim_profile;
    let by_kim = |payload| sign(KIM, payload);
    let announce = by_kim(Payload::Announce(Announce {
        actor: kim,
        object: id(4),
        object_actor: alice,
        published: at(4),
        hosting: true,
    }));
    let post = sign(
        ALICE,
        Payload::Note(Note {
            actor: alice,
            content: "Hello".into(),
            published: at(3),
            attachment: Vec::new(),
            in_reply_to: None,
        }),
    );
    let vouch = by_kim(Payload::Vouch(Vouch {
        actor: kim,
        subject: alice,
        kind: VouchKind::Reshare,
        valid_until: at(60 * 24 * 90),
        published: at(9),
    }));
    let circuit = CircuitOffer {
        carrier: "Y2Fycmllcg".into(),
        slot: [5; 16],
        endpoint: endpoint(13),
    };
    let from = EndpointBinding::new(&key(12), &key(11), EndpointKind::Media, SINCE_MS);
    let machine = MachineRecord::new(&key(12), Vec::new(), at(0)).unwrap();
    let directory = MachineRecord::sign(
        &key(14),
        &MachineInfo {
            machine: endpoint(14),
            offers: vec!["directory".into()],
            published: at(0),
            started_at: Some(1_796_900_000),
            carrier: Some("Y2Fycmllcg".into()),
        },
    )
    .unwrap();
    let introduce = IntroduceRequest::new(
        &key(12),
        [6; 16],
        endpoint(14),
        endpoint(15),
        at(30),
        machine.clone(),
    )
    .unwrap();

    use SocialRequest as Sq;
    let mut out = vec![
        sent("Social GetProfile", &Sq::GetProfile),
        sent(
            "Social GetOutbox",
            &Sq::GetOutbox {
                since: 5,
                limit: 50,
            },
        ),
        sent(
            "Social Subscribe",
            &Sq::Subscribe {
                addr: address(12),
                shares_prefetched: true,
                media: Some(Box::new(bound(EndpointKind::Media, 11))),
                direct: Some(Box::new(bound(EndpointKind::Direct, 13))),
            },
        ),
        sent(
            "Social Subscribe bare",
            &Sq::Subscribe {
                addr: EndpointAddr::new(endpoint(12)),
                shares_prefetched: false,
                media: None,
                direct: None,
            },
        ),
        sent(
            "Social Notify",
            &Sq::Notify {
                actor: alice,
                seq: 7,
            },
        ),
        sent("Social WhoHosts", &Sq::WhoHosts { blob: blob(2) }),
        sent(
            "Social Hosting",
            &Sq::Hosting {
                blob: blob(2),
                reshare: Some(Box::new(HostingReshare {
                    announce: announce.clone(),
                    profile: profile(),
                })),
            },
        ),
        sent(
            "Social Hosting bare",
            &Sq::Hosting {
                blob: blob(2),
                reshare: None,
            },
        ),
        sent(
            "Social Moved",
            &Sq::Moved {
                profile: profile(),
                addr: address(12),
            },
        ),
        sent(
            "Social GetObjects",
            &Sq::GetObjects {
                ids: vec![id(4), id(5)],
            },
        ),
        sent(
            "Social AskTrust",
            &Sq::AskTrust {
                profile: profile(),
                note: "We met at the market".into(),
            },
        ),
        sent(
            "Social AskSponsor",
            &Sq::AskSponsor {
                community: c,
                post: kim_note(),
                profile: profile(),
                note: "Could you have a look?".into(),
                open_ms: 1_209_600_000,
            },
        ),
        sent(
            "Social AskSponsorBack",
            &Sq::AskSponsorBack {
                community: c,
                post: id(4),
            },
        ),
        sent(
            "Social NotSponsored",
            &Sq::NotSponsored {
                community: c,
                post: id(4),
            },
        ),
        sent(
            "Social Endpoints",
            &Sq::Endpoints {
                direct: Some(bound(EndpointKind::Direct, 13)),
            },
        ),
        sent("Social Endpoints bare", &Sq::Endpoints { direct: None }),
        sent("Social AskListing", &Sq::AskListing { profile: profile() }),
        sent(
            "Social SubmitReply",
            &Sq::SubmitReply {
                reply: kim_reply(),
                profile: profile(),
            },
        ),
        sent(
            "Social DeleteReply",
            &Sq::DeleteReply {
                delete: by_kim(Payload::Delete(Delete {
                    actor: kim,
                    object: kim_reply().id(),
                    published: at(5),
                })),
                profile: profile(),
            },
        ),
        sent(
            "Social Reshared",
            &Sq::Reshared {
                announce: announce.clone(),
                profile: profile(),
            },
        ),
        sent(
            "Social Vouch",
            &Sq::Vouch {
                vouch: vouch.clone(),
                profile: profile(),
            },
        ),
        sent(
            "Social Like",
            &Sq::Like {
                like: by_kim(Payload::Like(Like {
                    actor: kim,
                    object: id(4),
                    published: at(7),
                })),
                profile: profile(),
            },
        ),
        sent(
            "Social Unlike",
            &Sq::Unlike {
                undo: by_kim(Payload::Undo(Undo {
                    actor: kim,
                    object: id(6),
                    published: at(8),
                })),
                profile: profile(),
            },
        ),
        sent("Social WhoVouched", &Sq::WhoVouched),
        sent(
            "Social ShowVouches",
            &Sq::ShowVouches {
                reply: kim_reply().id(),
                side: vec![vouch.clone()],
            },
        ),
        sent(
            "Social PlaceWithin",
            &Sq::PlaceWithin {
                identities: vec![alice, kim],
            },
        ),
    ];

    use SocialResponse as Sr;
    out.extend([
        sent("Social answer Profile", &Sr::Profile { profile: profile() }),
        sent(
            "Social answer Outbox",
            &Sr::Outbox {
                entries: vec![OutboxEntry {
                    seq: 7,
                    object: announce.clone(),
                }],
                referenced: vec![post.clone()],
                latest: 7,
            },
        ),
        sent("Social answer Ok", &Sr::Ok),
        sent(
            "Social answer Hosts",
            &Sr::Hosts {
                nodes: vec![address(11)],
            },
        ),
        sent(
            "Social answer BoundHosts",
            &Sr::BoundHosts {
                hosts: vec![bound(EndpointKind::Media, 11)],
                circuit: Some(Box::new(circuit.clone())),
            },
        ),
        sent(
            "Social answer BoundHosts bare",
            &Sr::BoundHosts {
                hosts: Vec::new(),
                circuit: None,
            },
        ),
        sent(
            "Social answer Objects",
            &Sr::Objects {
                objects: vec![post.clone()],
            },
        ),
        sent(
            "Social answer Placed",
            &Sr::Placed {
                placed: vec![PlacedAt {
                    actor: alice,
                    steps: 2,
                }],
            },
        ),
        sent(
            "Social answer Vouches",
            &Sr::Vouches {
                vouches: vec![CarriedVouch {
                    vouch: vouch.clone(),
                    profile: profile(),
                }],
            },
        ),
        sent(
            "Social answer SponsorAsked",
            &Sr::SponsorAsked {
                answer: SponsorAnswer::Asked,
            },
        ),
        sent(
            "Social answer SponsorAsked, one is open",
            &Sr::SponsorAsked {
                answer: SponsorAnswer::OneOpen,
            },
        ),
        sent(
            "Social answer Endpoints",
            &Sr::Endpoints {
                media: Some(Box::new(bound(EndpointKind::Media, 11))),
                direct: Some(Box::new(bound(EndpointKind::Direct, 13))),
                circuit: Some(Box::new(circuit)),
            },
        ),
        sent(
            "Social answer Endpoints bare",
            &Sr::Endpoints {
                media: None,
                direct: None,
                circuit: None,
            },
        ),
        sent(
            "Social answer Error",
            &Sr::Error {
                message: "not now".into(),
            },
        ),
    ]);
    for (state, name) in [
        (ReplyState::Published, "published"),
        (ReplyState::AwaitingApproval, "awaiting approval"),
        (ReplyState::NotPublished, "not published"),
        (ReplyState::Closed, "closed"),
        (ReplyState::Deleted, "deleted"),
    ] {
        out.push(sent(
            &format!("Social answer Reply {name}"),
            &Sr::Reply {
                state,
                show_vouches: state == ReplyState::NotPublished,
            },
        ));
    }

    use CommunityRequest as Cq;
    for (scope, name) in [
        (Scope::Discovery, "discovery"),
        (Scope::Content, "content"),
        (Scope::Discussion, "discussion"),
        (Scope::Membership, "membership"),
        (Scope::Moderation, "moderation"),
        (Scope::Administration, "administration"),
    ] {
        out.push(sent(
            &format!("Community Ids {name}"),
            &Cq::Ids {
                community: c,
                scope,
                after: 3,
                epoch: "e1".into(),
                since_ms: None,
            },
        ));
    }
    out.extend([
        // Discussion, from the asking node's horizon on (ADR 0049, 6.0f).
        sent(
            "Community Ids discussion since",
            &Cq::Ids {
                community: c,
                scope: Scope::Discussion,
                after: 3,
                epoch: "e1".into(),
                since_ms: Some(SINCE_MS as i64),
            },
        ),
        sent(
            "Community Get",
            &Cq::Get {
                community: c,
                ids: vec![id(33), id(34)],
            },
        ),
        sent(
            "Community Path",
            &Cq::Path {
                community: c,
                record: id(33),
            },
        ),
        sent(
            "Community Thread",
            &Cq::Thread {
                community: c,
                thread: id(34),
                after: 3,
            },
        ),
        sent("Community Peers", &Cq::Peers { community: c }),
        sent("Community Introduce", &Cq::Introduce { community: c }),
        sent(
            "Community Have",
            &Cq::Have {
                community: c,
                blobs: vec![blob(2), blob(3)],
            },
        ),
        sent(
            "Community Deliver",
            &Cq::Deliver {
                community: c,
                record: record(KIM, Some(c), CommunityBody::Participation(Participation {}))
                    .unwrap(),
            },
        ),
        sent(
            "Community Worker",
            &Cq::Worker {
                community: c,
                day: 20_797,
            },
        ),
        sent(
            "Community Profiles",
            &Cq::Profiles {
                community: c,
                authors: vec![alice, kim],
                from: from.clone(),
            },
        ),
        sent(
            "Community Announce",
            &Cq::Announce {
                community: c,
                blobs: vec![blob(2), blob(3)],
                from,
            },
        ),
    ]);

    use CommunityResponse as Cr;
    out.extend([
        sent(
            "Community answer Ids",
            &Cr::Ids {
                epoch: "e1".into(),
                records: vec![HeldRecord::bare(4, id(33), "participation")],
                more: true,
            },
        ),
        // A list of discussion, a path or a thread: each entry with its
        // author and date, which are hints (ADR 0049, 6.0f).
        sent(
            "Community answer Ids hinted",
            &Cr::Ids {
                epoch: "e1".into(),
                records: vec![HeldRecord {
                    author: Some(endpoint(12)),
                    published_ms: Some(SINCE_MS as i64),
                    target: Some(id(33)),
                    ..HeldRecord::bare(5, id(34), "delete")
                }],
                more: false,
            },
        ),
        sent(
            "Community answer Records",
            &Cr::Records {
                records: vec![
                    record(KIM, Some(c), CommunityBody::Participation(Participation {})).unwrap(),
                ],
                beside: Vec::new(),
            },
        ),
        // A deleted structure record comes with its author's delete beside
        // it (ADR 0049, 6.0g). The record here stands in for one: no
        // structure kind exists outside the tests yet.
        sent(
            "Community answer Records beside",
            &Cr::Records {
                records: vec![
                    record(KIM, Some(c), CommunityBody::Participation(Participation {})).unwrap(),
                ],
                beside: vec![Beside {
                    record: id(33),
                    delete: Some(
                        record(
                            ALICE,
                            Some(c),
                            CommunityBody::Delete(CommunityDelete::own(id(33))),
                        )
                        .unwrap(),
                    ),
                    post: None,
                    text: None,
                    withdrawal: None,
                }],
            },
        ),
        // A placement comes with its post beside it (ADR 0049, 6.1). The
        // record here stands in for the placement.
        sent(
            "Community answer Records beside post",
            &Cr::Records {
                records: vec![
                    record(KIM, Some(c), CommunityBody::Participation(Participation {})).unwrap(),
                ],
                beside: vec![Beside {
                    record: id(33),
                    delete: None,
                    text: None,
                    post: Some(
                        SignedObject::sign(
                            &key(KIM),
                            &Payload::Note(Note {
                                actor: key(KIM).public(),
                                content: "The first crocuses are out.".into(),
                                published: at(0),
                                attachment: Vec::new(),
                                in_reply_to: None,
                            }),
                        )
                        .unwrap(),
                    ),
                    withdrawal: None,
                }],
            },
        ),
        // A reply comes with its text and salt beside it (ADR 0049, 6.2).
        // The record here stands in for the reply.
        sent(
            "Community answer Records beside text",
            &Cr::Records {
                records: vec![
                    record(KIM, Some(c), CommunityBody::Participation(Participation {})).unwrap(),
                ],
                beside: vec![Beside {
                    record: id(33),
                    delete: None,
                    post: None,
                    text: Some(ReplyText::new([7; 16], "It looks like blight.")),
                    withdrawal: None,
                }],
            },
        ),
        sent(
            "Community answer Peers",
            &Cr::Peers {
                peers: vec![endpoint(12), endpoint(14)],
            },
        ),
        sent(
            "Community answer Introduced bare",
            &Cr::Introduced { outcome: None },
        ),
        sent(
            "Community answer Have",
            &Cr::Have {
                blobs: vec![blob(3)],
            },
        ),
        sent("Community answer Held", &Cr::Held),
        sent(
            "Community answer Refused",
            &Cr::Refused {
                reason: "busy".into(),
            },
        ),
        sent(
            "Community answer Worker",
            &Cr::Worker {
                assignment: DayAssignment::sign(&key(12), c, 20_797, kim),
                word: sign(
                    KIM,
                    Payload::Serves(Serves {
                        actor: kim,
                        endpoint: key(12).public(),
                        published: at(3),
                    }),
                ),
            },
        ),
        sent(
            "Community answer Profiles",
            &Cr::Profiles {
                profiles: vec![profile()],
            },
        ),
        sent("Community answer Announced", &Cr::Announced),
        sent(
            "Community answer Error",
            &Cr::Error {
                message: "not a member".into(),
            },
        ),
    ]);
    for (outcome, name) in [
        (IntroductionOutcome::Accepted, "accepted"),
        (IntroductionOutcome::Known, "known"),
        (IntroductionOutcome::Deferred, "deferred"),
    ] {
        out.push(sent(
            &format!("Community answer Introduced {name}"),
            &Cr::Introduced {
                outcome: Some(outcome),
            },
        ));
    }

    use MachineRequest as Mq;
    out.extend([
        sent(
            "Machine Hello",
            &Mq::Hello {
                record: machine.clone(),
            },
        ),
        sent(
            "Machine Listing",
            &Mq::Listing {
                since: 9,
                limit: 100,
            },
        ),
        sent("Machine Known", &Mq::Known),
        sent(
            "Machine Introduce",
            &Mq::Introduce {
                request: introduce.clone(),
            },
        ),
        sent(
            "Machine Introduction",
            &Mq::Introduction { request: introduce },
        ),
        sent("Machine Unknown", &Mq::Unknown),
    ]);

    use MachineResponse as Mr;
    let listed = |seq, item| ListingEntry { seq, item };
    out.extend([
        sent(
            "Machine answer Hello",
            &Mr::Hello {
                record: directory.clone(),
            },
        ),
        sent(
            "Machine answer Listing",
            &Mr::Listing {
                entries: vec![
                    listed(
                        1,
                        ListingItem::Machine {
                            record: directory.clone(),
                        },
                    ),
                    listed(
                        2,
                        ListingItem::Person {
                            profile: profile(),
                            posts: vec![kim_reply()],
                            reshares: vec![ListedReshare {
                                announce,
                                post,
                                hosting: true,
                            }],
                        },
                    ),
                    listed(
                        3,
                        ListingItem::Person {
                            profile: profile(),
                            posts: Vec::new(),
                            reshares: Vec::new(),
                        },
                    ),
                    listed(4, ListingItem::Gone { actor: alice }),
                    listed(5, ListingItem::Unknown),
                ],
                latest: 5,
            },
        ),
        sent(
            "Machine answer Known",
            &Mr::Known {
                records: vec![machine, directory],
            },
        ),
        sent(
            "Machine answer Introduce",
            &Mr::Introduce { passed_on: true },
        ),
        sent("Machine answer Introduction", &Mr::Introduction),
        sent(
            "Machine answer Error",
            &Mr::Error {
                message: "unknown machine".into(),
            },
        ),
    ]);
    out
}

fn all() -> Vec<Sample> {
    let mut out = signed_samples();
    out.extend(message_samples());
    out.extend(client::samples());
    out
}

#[test]
fn every_sample_is_written_as_recorded_and_reads_back_the_same() {
    let samples = all();
    let mut labels: Vec<&str> = samples.iter().map(|s| s.label.as_str()).collect();
    labels.sort();
    labels.dedup();
    assert_eq!(labels.len(), samples.len(), "two samples have one label");
    let now: String = samples.iter().map(|s| s.line() + "\n").collect();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(RECORD);
    if std::env::var_os("OSP_WRITE_WIRE").is_some() {
        std::fs::write(&path, &now).unwrap();
        return;
    }
    let recorded = std::fs::read_to_string(&path).unwrap_or_default();
    let mut problems = Vec::new();
    // What's recorded still reads, and writes back the same.
    for line in recorded.lines() {
        let (label, rest) = line.split_once('\t').unwrap_or((line, ""));
        let json = rest.rsplit('\t').next().unwrap_or_default();
        match samples.iter().find(|s| s.label == label) {
            None => problems.push(format!("{label}: recorded, and no sample of it now")),
            Some(s) => match (s.reread)(json) {
                Ok(again) if again.join("\t") == rest => {}
                Ok(again) => problems.push(format!("{label}: reads back as {}", again.join(" "))),
                Err(e) => problems.push(format!("{label}: doesn't read: {e:#}")),
            },
        }
    }
    // What's built now is written as recorded.
    for s in &samples {
        if !recorded.lines().any(|r| r == s.line()) {
            problems.push(format!(
                "{}: now written as {}",
                s.label,
                s.fields.join(" ")
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "the wire format isn't the one recorded in {RECORD}. If the change is meant, write it \
         again with OSP_WRITE_WIRE=1 and commit it.\n{}",
        problems.join("\n")
    )
}
