//! Real community work (ADR 0048 §5.1, part 5.1b), the node's side: noting
//! what peers served, asking their endpoints whose work it was, and
//! answering for its own (`db::community_work` keeps the tables).
//!
//! Jo's node pulled records it lacked from Bob's media endpoint. After the
//! round's pulls it asks that endpoint `worker` for the day the records
//! came, on a new connection carrying only that question: the connection
//! the records came on may be long closed, and asking brings nothing, so
//! it can't make work. The answer counts only if it names that endpoint,
//! that community and that day, is signed by the endpoint, and carries Bob's
//! own word that the endpoint is his. That says nothing else of him: his
//! profile would say it too, and it goes to a community's nodes only if he
//! agreed (ADR 0047, amended 2027-01-01). A missing or late answer costs
//! nothing; the
//! items wait, asked again at most hourly, until their day is 2 days past.

use std::{collections::BTreeSet, time::Duration};

use n0_future::time::Instant;

use anyhow::{Context, Result, bail, ensure};
use iroh::{EndpointId, PublicKey, SecretKey};
use osp_proto::{
    CommunityId, Payload, SignedObject,
    community::{CommunityRequest, CommunityResponse},
    types::Serves,
    work::{DayAssignment, answers_for, binds, day_of},
};
use tracing::debug;

use crate::{
    community_diag::{PhaseKind, WorkEvent},
    db::{
        community_work::{Answered, MAX_ASKS_A_ROUND, Taken, Waiting},
        now_ms,
    },
    node::Core,
    standing_events::{StandingEvent, TakenAs},
};

/// The event logged for a question that got no answer, or one that didn't
/// check out (`refused`).
fn failed(
    w: &Waiting,
    e: &anyhow::Error,
    refused: bool,
    answer: Option<(DayAssignment, osp_proto::ObjectId)>,
) -> StandingEvent {
    StandingEvent::WorkerFailed {
        community: w.community,
        endpoint: w.endpoint,
        day: w.day,
        why: format!("{e:#}"),
        refused,
        answer,
        at_ms: now_ms(),
    }
}

/// Questions asked at once.
pub(crate) const ASKS_AT_ONCE: usize = 4;
/// A round stops asking once it has spent this long on questions.
pub(crate) const ASK_BUDGET: Duration = Duration::from_secs(20);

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

    /// The identities this node carries `community` for: its owner, or
    /// those `osp-sim` set for a shared node. Read only when a day's worker
    /// is fixed, so a change applies from the first day not yet fixed.
    pub(crate) fn day_candidates(&self, community: &CommunityId) -> Vec<PublicKey> {
        self.day_worker_candidates
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(community)
            .filter(|c| !c.is_empty())
            .cloned()
            .unwrap_or_else(|| vec![self.signer.identity()])
    }

    /// Asks the endpoints of work waiting for its assignment whose it was,
    /// up to [`MAX_ASKS_A_ROUND`] a round, [`ASKS_AT_ONCE`] at a time,
    /// stopping once the round has spent [`ASK_BUDGET`] on them, so slow
    /// endpoints can't hold up the rest of the round. What isn't asked
    /// waits for the next. Returns the days credited.
    pub(crate) async fn ask_workers(&self) -> Result<usize> {
        let started = Instant::now();
        let diag = &self.community_diag;
        let log = self.db.standing_log();
        let (due, expired) = self.db.work_to_ask(now_ms(), MAX_ASKS_A_ROUND)?;
        diag.work(WorkEvent::Expired, expired as u64);
        let mut credited = 0;
        for (i, batch) in due.chunks(ASKS_AT_ONCE).enumerate() {
            if started.elapsed() >= ASK_BUDGET {
                diag.work(WorkEvent::CutShort, 1);
                debug!(
                    left = due.len() - i * ASKS_AT_ONCE,
                    "worker questions wait for the next round"
                );
                break;
            }
            let answers = n0_future::join_all(batch.iter().map(|w| async move {
                self.db.work_asked(w, now_ms())?;
                diag.work(WorkEvent::Asked, 1);
                log.push(|| StandingEvent::WorkerAsked {
                    community: w.community,
                    endpoint: w.endpoint,
                    day: w.day,
                    at_ms: now_ms(),
                });
                let req = CommunityRequest::Worker {
                    community: w.community,
                    day: w.day,
                };
                anyhow::Ok(self.ask_community(w.endpoint, &req).await)
            }))
            .await;
            for (w, answer) in batch.iter().zip(answers) {
                let answer = match answer? {
                    Ok(answer) => answer,
                    Err(e) => {
                        diag.work(WorkEvent::Failed, 1);
                        log.push(|| failed(w, &e, false, None));
                        debug!(endpoint = %w.endpoint.fmt_short(), "no day assignment: {e:#}");
                        continue;
                    }
                };
                diag.work(WorkEvent::Answered, 1);
                // The signed answer, kept as evidence whatever the check
                // says: the assignment, and the word that came with it.
                let evidence = match &answer {
                    CommunityResponse::Worker { assignment, word } if log.on() => {
                        Some((assignment.clone(), log.evidence(word)))
                    }
                    _ => None,
                };
                let answered = match self.check_worker_answer(w, answer) {
                    Ok(answered) => answered,
                    Err(e) => {
                        diag.work(WorkEvent::Refused, 1);
                        log.push(|| failed(w, &e, true, evidence.clone()));
                        debug!(endpoint = %w.endpoint.fmt_short(), "day assignment not taken: {e:#}");
                        continue;
                    }
                };
                // Logged after the credit its taking caused, which the
                // write numbered as it committed.
                let taken = self.db.take_assignment(w, &answered, now_ms())?;
                if let Some((assignment, word)) = evidence {
                    log.push(|| StandingEvent::WorkerTaken {
                        community: w.community,
                        endpoint: w.endpoint,
                        day: w.day,
                        worker: answered.worker,
                        taken_as: match taken {
                            Taken::Kept { credited } => TakenAs::Kept { credited },
                            Taken::Same => TakenAs::Same,
                            Taken::Conflict => TakenAs::Conflict,
                            Taken::Declined(_) => TakenAs::Declined,
                            Taken::Stopped => TakenAs::Stopped,
                        },
                        limit: match taken {
                            Taken::Declined(full) => Some(full),
                            _ => None,
                        },
                        assignment,
                        word,
                        at_ms: now_ms(),
                    });
                }
                match taken {
                    Taken::Kept { credited: c } => {
                        diag.work(WorkEvent::Kept, 1);
                        if c {
                            diag.work(WorkEvent::Credited, 1);
                            credited += 1;
                        }
                    }
                    Taken::Conflict => {
                        diag.work(WorkEvent::Conflict, 1);
                        debug!(
                            endpoint = %w.endpoint.fmt_short(),
                            community = %w.community.fmt_short(),
                            "an endpoint changed its day assignment: its work here doesn't count for 30 days"
                        );
                    }
                    Taken::Declined(_) => diag.work(WorkEvent::Declined, 1),
                    Taken::Stopped => diag.work(WorkEvent::Stopped, 1),
                    Taken::Same => {}
                }
            }
        }
        diag.phase(PhaseKind::Workers, started.elapsed());
        Ok(credited)
    }

    /// The day's worker an answer to `worker` names, if it checks out
    /// against what was asked and the word it carries, signed by a key not
    /// revoked as far as this node knows, and checked against any later
    /// profile of the worker this node holds.
    fn check_worker_answer(&self, w: &Waiting, answer: CommunityResponse) -> Result<Answered> {
        let CommunityResponse::Worker { assignment, word } = answer else {
            bail!("it didn't answer with a day assignment");
        };
        ensure!(
            !self.db.signed_by_revoked_key(&word)?,
            "the worker's word is signed by a key they revoked"
        );
        let held = self.db.profile(&assignment.identity)?;
        check_assignment(w, &assignment, &word, held.as_ref())
    }

    /// The answer to `worker` from this node's media endpoint, signed with
    /// `key`, its key: the day's worker, fixed for the day, and their word
    /// that the endpoint is theirs. Only for a community it carries, today
    /// or yesterday.
    pub(crate) fn answer_worker(
        &self,
        community: &CommunityId,
        day: i64,
        key: &SecretKey,
        asker: &EndpointId,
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
        let lie = self.sim.worker_answer.as_ref().and_then(|hook| {
            (hook.0)(&crate::node::WorkerQuestion {
                asker: *asker,
                community: *community,
                day,
            })
        });
        let worker = match lie {
            Some(named) => named,
            None => self
                .db
                .day_worker(community, day, &self.day_candidates(community), now)?,
        };
        Ok(CommunityResponse::Worker {
            assignment: DayAssignment::sign(key, *community, day, worker),
            word: self.worker_word(&worker, key.public())?,
        })
    }

    /// `worker`'s word that `endpoint` is theirs: signed now by this node's
    /// owner, or the one `osp-sim` gave it for somebody who shares the node.
    fn worker_word(&self, worker: &PublicKey, endpoint: EndpointId) -> Result<SignedObject> {
        if *worker != self.signer.identity() {
            return self
                .day_worker_words
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(worker)
                .cloned()
                .context("the day's worker has given this node no word yet");
        }
        // Only of an endpoint their profile names, as ever: work through
        // another counts for nobody (5.6, part 6). What's said then is of
        // the node's public one, which the asking node sees isn't this.
        let named = matches!(
            self.profile().stored_payload()?,
            Payload::Person(own) if binds(&own, &endpoint)
        );
        let endpoint = match named {
            true => endpoint,
            false => self.endpoint.id(),
        };
        self.signer.sign(&Payload::Serves(Serves {
            actor: *worker,
            endpoint,
            published: osp_proto::now_rfc3339(),
        }))
    }
}

/// Checks a day assignment and the worker's word against what was asked: it
/// names the endpoint asked, which served the work, the community and the
/// day the work came; the endpoint signed it; the worker signed that the
/// endpoint is theirs; and no later profile of theirs this node holds
/// (`held`) says otherwise. Returns it as taken, with when they gave their
/// word and its signing key was certified.
pub(crate) fn check_assignment(
    w: &Waiting,
    assignment: &DayAssignment,
    word: &SignedObject,
    held: Option<&SignedObject>,
) -> Result<Answered> {
    ensure!(
        assignment.endpoint == w.endpoint,
        "it names another endpoint than the one that served the work"
    );
    ensure!(
        assignment.community == w.community,
        "it's for another community"
    );
    ensure!(assignment.day == w.day, "it's for another day");
    let (payload, key) = word.verify_with_key()?;
    let Payload::Serves(theirs) = payload else {
        bail!("what came doesn't say whose the endpoint is");
    };
    assignment.check(&theirs)?;
    let said_ms = osp_proto::parse_rfc3339_ms(&theirs.published).context("the word has no date")?;
    let key_ms = match key {
        Some(key) => Some(
            osp_proto::parse_rfc3339_ms(&key.published)
                .context("the key certificate has no date")?,
        ),
        None => None,
    };
    if let Some(Ok(Payload::Person(later))) = held.map(SignedObject::verify)
        && later.actor == theirs.actor
        && osp_proto::parse_rfc3339_ms(&later.published) > Some(said_ms)
    {
        ensure!(
            binds(&later, &w.endpoint),
            "a later profile of the worker no longer binds the endpoint"
        );
    }
    Ok(Answered {
        worker: assignment.identity,
        said_ms,
        key_ms,
    })
}

/// What `osp-sim` does with work and the day's worker, for the measured
/// run of ADR 0048 §5.6. Each goes through the node's own signing, checking
/// and keeping; only who is a candidate, which question is asked again and
/// which voucher is signed are the harness's choice.
#[cfg(feature = "sim")]
impl crate::Node {
    /// The identities this node carries `community` for, as a shared node
    /// would: the day's worker is chosen among them by the node's own rule.
    /// A change applies from the first day whose worker isn't fixed yet;
    /// a fixed day stays. Empty: the owner alone. Kept in memory only, so
    /// it's set again after a restart.
    pub fn set_day_worker_candidates(&self, community: CommunityId, candidates: Vec<PublicKey>) {
        self.core
            .day_worker_candidates
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(community, candidates);
    }

    /// The day's worker this node has fixed for `community` on `day`, fixing
    /// it now among the candidates if it isn't yet.
    pub fn day_worker_now(&self, community: &CommunityId, day: i64) -> Result<PublicKey> {
        self.core.db.day_worker(
            community,
            day,
            &self.core.day_candidates(community),
            now_ms(),
        )
    }

    /// Keeps `profile`, another identity's, as a profile received would
    /// be: what this node checks an answer's worker against.
    pub fn keep_profile(&self, profile: &SignedObject) -> Result<()> {
        let Payload::Person(person) = profile.verify()? else {
            bail!("not a profile");
        };
        self.core.db.upsert_profile(&person, profile)
    }

    /// Gives this node `word`, a `Serves` by somebody who shares it: its
    /// answers carry the word of the day's worker. Kept in memory only, so
    /// it's given again after a restart.
    pub fn keep_worker_word(&self, word: SignedObject) -> Result<()> {
        let Payload::Serves(theirs) = word.verify()? else {
            bail!("it doesn't say whose an endpoint is");
        };
        self.core
            .day_worker_words
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(theirs.actor, word);
        Ok(())
    }

    /// Has the next round ask `endpoint` again whose day `day` was in
    /// `community`, though an assignment is kept for it: the receiver's
    /// half of a changed answer (§5.6, part 4). Without it a receiver never
    /// asks twice, so a changed answer would never reach it. The answer
    /// goes through the same check and `take_assignment` as any.
    pub fn ask_worker_again(
        &self,
        community: &CommunityId,
        endpoint: &EndpointId,
        day: i64,
    ) -> Result<()> {
        self.core.db.ask_again(community, endpoint, day, now_ms())
    }

    /// Signs a membership voucher for `subject` whatever the node's own
    /// rules say: a circle's, or a colluder's for a withdrawn member (§5.6,
    /// parts 7 and 8). It goes through the checking path, and the walk
    /// decides it, as for any voucher. It's logged as the node's own
    /// vouchers are, so the harness's judge of standing has it.
    pub fn sign_voucher_anyway(
        &self,
        community: &CommunityId,
        subject: PublicKey,
        renews: Option<osp_proto::ObjectId>,
        issuer_basis: osp_proto::standing::IssuerBasis,
    ) -> Result<osp_proto::ObjectId> {
        let body = voucher(subject, renews, issuer_basis.clone());
        let id = self.core.sign_community(community, body)?;
        if let Some(obj) = self.core.db.community_record(&id)? {
            self.log_signed(community, &obj, subject, renews, issuer_basis);
        }
        Ok(id)
    }

    /// Signs a membership voucher as `sign_voucher_anyway` does, and
    /// stores nothing: a withdrawn member's (§5.6, part 8), whose node let
    /// the community go when she left and serves nothing of it. The
    /// harness carries it to other nodes, which take it as from a peer and
    /// walk it as any voucher. It's logged as the node's own vouchers are.
    pub fn sign_voucher_unstored(
        &self,
        community: &CommunityId,
        subject: PublicKey,
        renews: Option<osp_proto::ObjectId>,
        issuer_basis: osp_proto::standing::IssuerBasis,
    ) -> Result<SignedObject> {
        let body = voucher(subject, renews, issuer_basis.clone());
        let obj = self.core.sign_community_record(community, body)?;
        self.log_signed(community, &obj, subject, renews, issuer_basis);
        Ok(obj)
    }

    /// Why `identity` is a recognized member of `community` now by what
    /// this node holds, as a voucher signed now would name it: founding
    /// standing, or the vouchers for it this node has walked and found
    /// valid. None if neither. Withdrawals don't enter it, as they don't
    /// enter the issuer check (ADR 0048 §5.2, rule 5): this is a withdrawn
    /// member's basis as her colluders' nodes read it (§5.6, part 8).
    pub fn issuer_basis(
        &self,
        community: &CommunityId,
        identity: &PublicKey,
    ) -> Result<Option<osp_proto::standing::IssuerBasis>> {
        self.core.db.issuer_basis(community, identity, now_ms())
    }

    /// Logs `obj`, a voucher signed with the owner's key, as the node logs
    /// its own vouchers: the signed record as evidence, then what it says
    /// was signed.
    fn log_signed(
        &self,
        community: &CommunityId,
        obj: &SignedObject,
        subject: PublicKey,
        renews: Option<osp_proto::ObjectId>,
        issuer_basis: osp_proto::standing::IssuerBasis,
    ) {
        let log = self.core.db.standing_log();
        if !log.on() {
            return;
        }
        let id = log.evidence(obj);
        log.push(|| StandingEvent::VoucherSigned {
            community: *community,
            id,
            subject,
            renews,
            issuer_basis,
            at_ms: now_ms(),
        });
    }
}

/// A membership voucher's body, as the node signs its own.
#[cfg(feature = "sim")]
fn voucher(
    subject: PublicKey,
    renews: Option<osp_proto::ObjectId>,
    issuer_basis: osp_proto::standing::IssuerBasis,
) -> osp_proto::community::CommunityBody {
    osp_proto::community::CommunityBody::MembershipVoucher(osp_proto::standing::MembershipVoucher {
        subject,
        renews,
        issuer_basis,
        policy: osp_proto::standing::POLICY,
    })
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

    /// The word of the identity with key `who`, at `published`, that the
    /// endpoint with key `endpoint` is theirs.
    fn word(who: u8, endpoint: u8, published: &str) -> SignedObject {
        let theirs = Serves {
            actor: key(who).public(),
            endpoint: key(endpoint).public(),
            published: published.into(),
        };
        SignedObject::sign(&key(who), &Payload::Serves(theirs)).unwrap()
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
        let bobs = word(1, 3, EARLY);
        let good = DayAssignment::sign(&key(3), community(), 20_000, bob);
        check_assignment(&waiting(), &good, &bobs, None).unwrap();
        // Signed by Bob's node, but the work came from its media endpoint.
        let other_endpoint = DayAssignment::sign(&key(2), community(), 20_000, bob);
        assert!(check_assignment(&waiting(), &other_endpoint, &bobs, None).is_err());
        // Yesterday's, or another community's, replayed.
        let yesterday = DayAssignment::sign(&key(3), community(), 19_999, bob);
        assert!(check_assignment(&waiting(), &yesterday, &bobs, None).is_err());
        let elsewhere = DayAssignment::sign(&key(3), CommunityId::from_bytes([8; 32]), 20_000, bob);
        assert!(check_assignment(&waiting(), &elsewhere, &bobs, None).is_err());
        // Naming somebody who didn't say the endpoint is theirs.
        let mallory = DayAssignment::sign(&key(3), community(), 20_000, key(9).public());
        assert!(check_assignment(&waiting(), &mallory, &bobs, None).is_err());
        // Bob's word of another endpoint, or Mallory's of his.
        assert!(check_assignment(&waiting(), &good, &word(1, 2, EARLY), None).is_err());
        assert!(check_assignment(&waiting(), &good, &word(9, 3, EARLY), None).is_err());
        // A profile isn't taken in its place: nobody has to send one.
        assert!(check_assignment(&waiting(), &good, &bobs_profile(EARLY, true), None).is_err());
    }

    #[test]
    fn a_later_profile_without_the_binding_wins() {
        let bob = key(1).public();
        let a = DayAssignment::sign(&key(3), community(), 20_000, bob);
        // His word from before, while this node holds a later profile that
        // doesn't name the endpoint any more.
        let held = bobs_profile(LATE, false);
        assert!(check_assignment(&waiting(), &a, &word(1, 3, EARLY), Some(&held)).is_err());
        // Holding an older one changes nothing.
        let older = bobs_profile(EARLY, false);
        check_assignment(&waiting(), &a, &word(1, 3, LATE), Some(&older)).unwrap();
    }
}
