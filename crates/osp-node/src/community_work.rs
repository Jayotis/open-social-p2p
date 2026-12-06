//! Real community work (ADR 0048 §5.1, part 5.1b), the node's side: noting
//! what peers served, asking their endpoints whose work it was, and
//! answering for its own (`db::community_work` keeps the tables).
//!
//! Jo's node pulled records it lacked from Bob's media endpoint. After the
//! round's pulls it asks that endpoint `worker` for the day the records
//! came, on a new connection carrying only that question: the connection
//! the records came on may be long closed, and asking brings nothing, so
//! it can't make work. The answer counts only if it names that endpoint,
//! that community and that day, is signed by the endpoint, and Bob's latest
//! profile binds the endpoint. A missing or late answer costs nothing; the
//! items wait, asked again at most hourly, until their day is 2 days past.

use std::collections::BTreeSet;

use anyhow::{Context, Result, bail, ensure};
use iroh::{EndpointId, PublicKey, SecretKey};
use osp_proto::{
    CommunityId, Payload, SignedObject,
    community::{CommunityRequest, CommunityResponse},
    work::{DayAssignment, answers_for, binds, day_of},
};
use tracing::debug;

use crate::{
    db::{
        community_work::{MAX_ASKS_A_ROUND, Taken, Waiting},
        now_ms,
    },
    node::Core,
};

impl Core {
    /// Notes an item of qualifying work `endpoint` served this node in
    /// `community` just now, with the authors of what it served (§5.1).
    pub(crate) fn note_work(
        &self,
        community: &CommunityId,
        endpoint: EndpointId,
        authors: BTreeSet<PublicKey>,
    ) -> Result<()> {
        let now = now_ms();
        self.db
            .note_work(community, &endpoint, day_of(now), &authors, now)
    }

    /// Asks the endpoints of work waiting for its assignment whose it was,
    /// up to [`MAX_ASKS_A_ROUND`] a round. Returns the days credited.
    pub(crate) async fn ask_workers(&self) -> Result<usize> {
        let mut credited = 0;
        for w in self.db.work_to_ask(now_ms(), MAX_ASKS_A_ROUND)? {
            self.db.work_asked(&w, now_ms())?;
            let req = CommunityRequest::Worker {
                community: w.community,
                day: w.day,
            };
            let answer = match self.ask_community(w.endpoint, &req).await {
                Ok(answer) => answer,
                Err(e) => {
                    debug!(endpoint = %w.endpoint.fmt_short(), "no day assignment: {e:#}");
                    continue;
                }
            };
            let worker = match self.check_worker_answer(&w, answer) {
                Ok(worker) => worker,
                Err(e) => {
                    debug!(endpoint = %w.endpoint.fmt_short(), "day assignment not taken: {e:#}");
                    continue;
                }
            };
            match self.db.take_assignment(&w, &worker, now_ms())? {
                Taken::Kept { credited: true } => credited += 1,
                Taken::Conflict => debug!(
                    endpoint = %w.endpoint.fmt_short(),
                    community = %w.community.fmt_short(),
                    "an endpoint changed its day assignment: its work here doesn't count for 30 days"
                ),
                _ => {}
            }
        }
        Ok(credited)
    }

    /// The day's worker an answer to `worker` names, if it checks out
    /// against what was asked and the profile it carries; checked against
    /// any later profile of the worker this node holds.
    fn check_worker_answer(&self, w: &Waiting, answer: CommunityResponse) -> Result<PublicKey> {
        let CommunityResponse::Worker {
            assignment,
            profile,
        } = answer
        else {
            bail!("it didn't answer with a day assignment");
        };
        let held = self.db.profile(&assignment.identity)?;
        check_assignment(w, &assignment, &profile, held.as_ref())?;
        Ok(assignment.identity)
    }

    /// The answer to `worker` from this node's media endpoint, signed with
    /// `key`, its key: the day's worker, fixed for the day, and the owner's
    /// profile. Only for a community it carries, today or yesterday.
    pub(crate) fn answer_worker(
        &self,
        community: &CommunityId,
        day: i64,
        key: &SecretKey,
    ) -> Result<CommunityResponse> {
        let now = now_ms();
        ensure!(
            self.db.subscription_active(community)?,
            "this node doesn't carry the community"
        );
        ensure!(
            answers_for(day, now),
            "this node answers for today and yesterday only"
        );
        let owner = self.signer.identity();
        let worker = self.db.day_worker(community, day, &owner, now)?;
        let profile = self
            .db
            .profile(&worker)?
            .context("the day's worker has no profile here yet")?;
        Ok(CommunityResponse::Worker {
            assignment: DayAssignment::sign(key, *community, day, worker),
            profile,
        })
    }
}

/// Checks a day assignment and its profile against what was asked: it
/// names the endpoint asked, which served the work, the community and the
/// day the work came; the endpoint signed it; the profile is the worker's,
/// checks out and binds the endpoint; and no later profile of theirs this
/// node holds (`held`) drops that binding.
pub(crate) fn check_assignment(
    w: &Waiting,
    assignment: &DayAssignment,
    profile: &SignedObject,
    held: Option<&SignedObject>,
) -> Result<()> {
    ensure!(
        assignment.endpoint == w.endpoint,
        "it names another endpoint than the one that served the work"
    );
    ensure!(
        assignment.community == w.community,
        "it's for another community"
    );
    ensure!(assignment.day == w.day, "it's for another day");
    let Payload::Person(person) = profile.verify()? else {
        bail!("what came as the profile isn't one");
    };
    assignment.check(&person)?;
    if let Some(Ok(Payload::Person(later))) = held.map(SignedObject::verify)
        && later.actor == person.actor
        && osp_proto::parse_rfc3339_ms(&later.published)
            > osp_proto::parse_rfc3339_ms(&person.published)
    {
        ensure!(
            binds(&later, &w.endpoint),
            "a later profile of the worker no longer binds the endpoint"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use osp_proto::{EndpointBinding, EndpointKind, types::Person};

    use super::*;

    fn key(byte: u8) -> SecretKey {
        SecretKey::from_bytes(&[byte; 32])
    }

    fn community() -> CommunityId {
        CommunityId::from_bytes([7; 32])
    }

    /// Bob's profile at `published`, binding his node (key 2) and its media
    /// endpoint (key 3) if `bound`.
    fn bobs_profile(published: &str, bound: bool) -> SignedObject {
        let person = Person {
            actor: key(1).public(),
            name: "Bob".into(),
            summary: None,
            discoverable: false,
            nodes: if bound { vec![key(2).public()] } else { vec![] },
            media_endpoints: if bound {
                vec![EndpointBinding::new(
                    &key(2),
                    &key(3),
                    EndpointKind::Media,
                    1,
                )]
            } else {
                vec![]
            },
            icon: None,
            attachment: Vec::new(),
            published: published.into(),
        };
        SignedObject::sign(&key(1), &Payload::Person(person)).unwrap()
    }

    const EARLY: &str = "2026-12-01T12:00:00.000Z";
    const LATE: &str = "2026-12-05T12:00:00.000Z";

    fn waiting() -> Waiting {
        Waiting {
            community: community(),
            endpoint: key(3).public(),
            day: 20_000,
        }
    }

    #[test]
    fn an_assignment_must_name_the_endpoint_community_and_day_of_the_work() {
        let bob = key(1).public();
        let profile = bobs_profile(EARLY, true);
        let good = DayAssignment::sign(&key(3), community(), 20_000, bob);
        check_assignment(&waiting(), &good, &profile, None).unwrap();
        // Signed by Bob's node, but the work came from its media endpoint.
        let other_endpoint = DayAssignment::sign(&key(2), community(), 20_000, bob);
        assert!(check_assignment(&waiting(), &other_endpoint, &profile, None).is_err());
        // Yesterday's, or another community's, replayed.
        let yesterday = DayAssignment::sign(&key(3), community(), 19_999, bob);
        assert!(check_assignment(&waiting(), &yesterday, &profile, None).is_err());
        let elsewhere = DayAssignment::sign(&key(3), CommunityId::from_bytes([8; 32]), 20_000, bob);
        assert!(check_assignment(&waiting(), &elsewhere, &profile, None).is_err());
        // Naming someone whose profile doesn't bind the endpoint.
        let mallory = DayAssignment::sign(&key(3), community(), 20_000, key(9).public());
        assert!(check_assignment(&waiting(), &mallory, &profile, None).is_err());
    }

    #[test]
    fn a_later_profile_without_the_binding_wins() {
        let bob = key(1).public();
        let a = DayAssignment::sign(&key(3), community(), 20_000, bob);
        // An older profile binding the endpoint, while this node holds a
        // later one that dropped it.
        let held = bobs_profile(LATE, false);
        assert!(check_assignment(&waiting(), &a, &bobs_profile(EARLY, true), Some(&held)).is_err());
        // Holding an older one changes nothing.
        let older = bobs_profile(EARLY, false);
        check_assignment(&waiting(), &a, &bobs_profile(LATE, true), Some(&older)).unwrap();
    }
}
