//! Community work (ADR 0048 §5.1): who a node's work in a community counts
//! for, one day at a time.
//!
//! Alice's node pulls a record it lacked from Kim's node, and checks it.
//! Before Alice's node notes the day for Kim, it asks Kim's endpoint who its
//! work in that community counts for that day, the **day's worker**. The
//! answer is a [`DayAssignment`] signed by the endpoint's own key, with the
//! worker's own word that the endpoint is theirs ([`Serves`]). Neither is
//! enough alone. Mallory can say that Kim's endpoint is hers, and only its
//! key can say whose its work is; and Mallory's endpoint can name Kim, whose
//! word it doesn't have.
//!
//! Until 2027-01-01 the worker's whole profile came with it, which says the
//! same. That gave Kim's name, picture and home nodes to any node that asked
//! hers, whatever she had answered about showing them there.
//!
//! On a node several people share, the node picks the day's worker before
//! the day starts, and never changes it ([`day_worker`]). A receiver keeps
//! the first assignment it gets for an endpoint, community and day; a
//! second, different one is proof the endpoint changed its answer, and
//! costs the endpoint its work at that receiver for 30 days.
//!
//! Nothing here is a record: assignments go only from the endpoint to the
//! node that asked, which never sends them on.

use anyhow::{Context, Result, ensure};
use iroh_base::{EndpointId, PublicKey, SecretKey, Signature};
use serde::{Deserialize, Serialize};

use crate::binding::EndpointKind;
use crate::community::CommunityId;
use crate::object::base64url;
use crate::standing::DAY_MS;
use crate::types::{Person, Serves};

const WORKER_DOMAIN: &[u8] = b"osp-worker-v0:";

/// How long a receiver keeps an assignment, and how long one that sent
/// bad data, or changed its answer, earns no work there.
pub const KEPT_MS: i64 = 30 * DAY_MS;

/// How long what came in one answer waits for a record of it that's
/// checked only after it's stored, a voucher, or one that names some (ADR
/// 0048, 5.1b): half a day from when it came. An endpoint names a day's
/// worker until the end of the next day ([`answers_for`]), so what's
/// credited only then can still be asked about for half a day or more.
pub const CHECK_WAIT_MS: i64 = DAY_MS / 2;

/// The UTC day `ms` falls on, counted from the Unix epoch.
pub fn day_of(ms: i64) -> i64 {
    ms.div_euclid(DAY_MS)
}

/// Whether an endpoint answers for `day` at `now`: today or yesterday by
/// its clock, so a receiver noting work just before midnight, or with a
/// clock a little off, can still ask.
pub fn answers_for(day: i64, now: i64) -> bool {
    let today = day_of(now);
    day == today || day == today - 1
}

/// "This endpoint's work in this community, on this UTC day, counts for
/// this identity." Signed by the endpoint's key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayAssignment {
    pub community: CommunityId,
    /// The UTC day, counted from the Unix epoch.
    pub day: i64,
    pub identity: PublicKey,
    pub endpoint: EndpointId,
    #[serde(with = "base64url")]
    sig: Vec<u8>,
}

impl DayAssignment {
    pub fn sign(
        endpoint: &SecretKey,
        community: CommunityId,
        day: i64,
        identity: PublicKey,
    ) -> Self {
        let input = signing_input(&community, day, &identity, &endpoint.public());
        Self {
            community,
            day,
            identity,
            endpoint: endpoint.public(),
            sig: endpoint.sign(&input).to_bytes().to_vec(),
        }
    }

    /// Checks the endpoint's signature.
    pub fn verify(&self) -> Result<()> {
        let input = signing_input(&self.community, self.day, &self.identity, &self.endpoint);
        let sig: [u8; Signature::LENGTH] = self
            .sig
            .as_slice()
            .try_into()
            .context("signature must be 64 bytes")?;
        self.endpoint
            .verify(&input, &Signature::from_bytes(&sig))
            .map_err(|_| anyhow::anyhow!("invalid signature on a day assignment"))
    }

    /// Checks the assignment against its identity's word, already verified:
    /// the endpoint's signature, and that they say this endpoint is theirs.
    /// Whether they've said otherwise since is for the caller to check,
    /// against any later profile of theirs it holds.
    pub fn check(&self, word: &Serves) -> Result<()> {
        self.verify()?;
        ensure!(
            word.actor == self.identity,
            "the word is another identity's"
        );
        ensure!(
            word.endpoint == self.endpoint,
            "the identity doesn't say this endpoint is theirs"
        );
        Ok(())
    }

    /// Whether `other` is a different answer for the same endpoint,
    /// community and day: proof the endpoint changed its answer, once both
    /// are verified.
    pub fn conflicts_with(&self, other: &DayAssignment) -> bool {
        self.endpoint == other.endpoint
            && self.community == other.community
            && self.day == other.day
            && self.identity != other.identity
    }
}

/// Whether `profile` binds `endpoint`: it's one of the profile's nodes, or
/// a media endpoint bound to one by a binding that checks out.
pub fn binds(profile: &Person, endpoint: &EndpointId) -> bool {
    profile.nodes.contains(endpoint)
        || profile
            .media_endpoints()
            .any(|b| b.kind == EndpointKind::Media && b.endpoint == *endpoint)
}

fn signing_input(
    community: &CommunityId,
    day: i64,
    identity: &PublicKey,
    endpoint: &EndpointId,
) -> Vec<u8> {
    [
        WORKER_DOMAIN,
        community.as_bytes(),
        &day.to_be_bytes(),
        identity.as_bytes(),
        endpoint.as_bytes(),
    ]
    .concat()
}

/// One identity a node works for in a community, as its node sees it when
/// picking the day's worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    pub identity: PublicKey,
    /// When their standing there ends if nothing renews it (`valid_until`),
    /// or None if they hold none.
    pub standing_until: Option<i64>,
    /// Days of the last 30 this node gave them in this community.
    pub recent_days: u32,
}

/// The day's worker on a node shared by several people, picked
/// automatically (ADR 0048, "A shared node"): whoever needs it most. The
/// one with no standing, or whose standing ends soonest; then the one with
/// fewest days lately; then by key. None with no candidates.
pub fn day_worker(candidates: &[Candidate]) -> Option<PublicKey> {
    candidates
        .iter()
        .min_by_key(|c| {
            (
                c.standing_until.unwrap_or(i64::MIN),
                c.recent_days,
                *c.identity.as_bytes(),
            )
        })
        .map(|c| c.identity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::binding::EndpointBinding;

    fn key(byte: u8) -> SecretKey {
        SecretKey::from_bytes(&[byte; 32])
    }

    fn community() -> CommunityId {
        CommunityId::from_bytes([7; 32])
    }

    /// The word of the identity with key `who` that the endpoint with key
    /// `endpoint` is theirs.
    fn word(who: u8, endpoint: u8) -> Serves {
        Serves {
            actor: key(who).public(),
            endpoint: key(endpoint).public(),
            published: "2026-12-06T12:00:00.000Z".into(),
        }
    }

    /// Kim's profile, listing her node (key 2) and its media endpoint
    /// (key 3).
    fn kim_profile() -> Person {
        Person {
            actor: key(1).public(),
            name: "Kim".into(),
            summary: None,
            discoverable: false,
            nodes: vec![key(2).public()],
            media_endpoints: vec![EndpointBinding::new(
                &key(2),
                &key(3),
                EndpointKind::Media,
                1,
            )],
            icon: None,
            attachment: Vec::new(),
            published: "2026-12-06T12:00:00.000Z".into(),
        }
    }

    #[test]
    fn an_assignment_checks_out_against_its_identitys_word_for_its_endpoint() {
        let kim = key(1).public();
        // Signed by the media endpoint, and by the node itself.
        for endpoint in [3, 2] {
            let a = DayAssignment::sign(&key(endpoint), community(), 20_000, kim);
            a.check(&word(1, endpoint)).unwrap();
            assert!(binds(&kim_profile(), &key(endpoint).public()));
            let json = serde_json::to_string(&a).unwrap();
            let back: DayAssignment = serde_json::from_str(&json).unwrap();
            assert_eq!(back, a);
            back.check(&word(1, endpoint)).unwrap();
        }
        assert!(!binds(&kim_profile(), &key(9).public()));
    }

    #[test]
    fn an_assignment_or_a_word_alone_isnt_enough() {
        // Mallory's endpoint names Kim, whose word is for hers.
        let a = DayAssignment::sign(&key(9), community(), 20_000, key(1).public());
        assert!(a.check(&word(1, 3)).is_err());
        // Mallory says that Kim's endpoint is hers, and it names Kim.
        let kims = DayAssignment::sign(&key(3), community(), 20_000, key(1).public());
        assert!(kims.check(&word(8, 3)).is_err());
        kims.check(&word(1, 3)).unwrap();
    }

    #[test]
    fn a_changed_field_breaks_the_signature() {
        let a = DayAssignment::sign(&key(3), community(), 20_000, key(1).public());
        for changed in [
            DayAssignment {
                day: 20_001,
                ..a.clone()
            },
            DayAssignment {
                community: CommunityId::from_bytes([8; 32]),
                ..a.clone()
            },
            DayAssignment {
                identity: key(4).public(),
                ..a.clone()
            },
            DayAssignment {
                endpoint: key(2).public(),
                ..a.clone()
            },
        ] {
            assert!(changed.verify().is_err());
        }
    }

    #[test]
    fn a_different_identity_for_the_same_day_conflicts() {
        let kim = DayAssignment::sign(&key(3), community(), 20_000, key(1).public());
        let sam = DayAssignment::sign(&key(3), community(), 20_000, key(4).public());
        assert!(kim.conflicts_with(&sam));
        assert!(!kim.conflicts_with(&kim.clone()));
        // Another day, community or endpoint isn't a conflict.
        let next = DayAssignment::sign(&key(3), community(), 20_001, key(4).public());
        assert!(!kim.conflicts_with(&next));
        let other = DayAssignment::sign(
            &key(3),
            CommunityId::from_bytes([8; 32]),
            20_000,
            key(4).public(),
        );
        assert!(!kim.conflicts_with(&other));
        let elsewhere = DayAssignment::sign(&key(5), community(), 20_000, key(4).public());
        assert!(!kim.conflicts_with(&elsewhere));
    }

    #[test]
    fn the_day_goes_to_whoever_needs_it_most() {
        let (kim, sam, jo) = (key(1).public(), key(4).public(), key(5).public());
        let c = |identity, standing_until, recent_days| Candidate {
            identity,
            standing_until,
            recent_days,
        };
        // Standing that ends soonest first.
        assert_eq!(
            day_worker(&[c(kim, Some(30), 0), c(sam, Some(10), 9), c(jo, Some(20), 0)]),
            Some(sam)
        );
        // No standing at all needs it most.
        assert_eq!(
            day_worker(&[c(kim, Some(10), 0), c(jo, None, 20)]),
            Some(jo)
        );
        // Then fewest days lately, then by key.
        assert_eq!(
            day_worker(&[c(kim, Some(10), 5), c(sam, Some(10), 2)]),
            Some(sam)
        );
        let by_key = day_worker(&[c(sam, None, 0), c(kim, None, 0)]);
        let lower = if kim.as_bytes() < sam.as_bytes() {
            kim
        } else {
            sam
        };
        assert_eq!(by_key, Some(lower));
        // Alone, the owner is the worker every day.
        assert_eq!(day_worker(&[c(kim, Some(1), 30)]), Some(kim));
        assert_eq!(day_worker(&[]), None);
    }

    #[test]
    fn an_endpoint_answers_for_today_and_yesterday_only() {
        let now = 20_000 * DAY_MS + 5;
        assert!(answers_for(20_000, now));
        assert!(answers_for(19_999, now));
        assert!(!answers_for(19_998, now));
        assert!(!answers_for(20_001, now));
        assert_eq!(day_of(-1), -1);
    }
}
