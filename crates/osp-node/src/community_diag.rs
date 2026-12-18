//! What a node's community rounds did, counted for the diagnostic of the
//! measured run (P12 4.6): how introductions and referrals were taken or
//! dropped, how potential peers' tries went and why each exclusion came,
//! which place each pull went to, what came of file fetches and `have`
//! asks, how long connections took, and the time in each phase of a round.
//! In memory only, atomics on the hot paths; the rare exclusions are kept
//! as events until `osp-sim` takes them (`Node::take_community_exclusions`).

use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};

use iroh::EndpointId;
use osp_proto::{BlobHash, community::CommunityId};
use serde::{Deserialize, Serialize};

use crate::{
    community_copies::{Ranked, SourceTier},
    db::{
        community_copies::Spent,
        community_distribution::Why,
        community_fill::{Coverage, FillEnd},
        community_peers::Referral,
    },
    introductions::{Answer, Change, Due},
    store::{AttemptCounts, CheckFailedAt, CheckStage, DownloadFailure, Outcome},
};

/// Counts by what became of a referral or an introduction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByReferral {
    pub taken: u64,
    pub known: u64,
    pub excluded: u64,
    pub too_many: u64,
    pub full: u64,
    pub not_subscribed: u64,
}

/// Referral asks of reachable peers (`ask_referrals`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asks {
    /// Turns taken: an ask started.
    pub asked: u64,
    /// Answered with at least one referral, or with none.
    pub answered: u64,
    pub empty: u64,
    /// No answer: the connection or a request failed or timed out.
    pub failed: u64,
    /// Referrals in the answers, before they're taken or dropped.
    pub referrals: u64,
    /// Of the asks, retries after an unsuccessful one, and those answered
    /// with a referral (ADR 0047 §4.2, amended 2026-12-07).
    #[serde(default)]
    pub retries: u64,
    #[serde(default)]
    pub retries_referred: u64,
    /// Asks not made: the peer's retries for the rolling day were spent,
    /// or the node's.
    #[serde(default)]
    pub spent: u64,
    #[serde(default)]
    pub no_allowance: u64,
    #[serde(default)]
    pub by_retry: ByRetry,
}

/// Referral retries in detail (ADR 0047 §4.2, amended 2026-12-07): asks
/// and those answered with a referral by retry number, how long the first
/// referral took after the first unsuccessful ask, and retries and refusals
/// for a community subscribed in the last day.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByRetry {
    pub asked: [u64; 6],
    pub referred: [u64; 6],
    /// A referral at last, after unsuccessful asks: within 1, 2, 6 and 24
    /// hours of the first, and the milliseconds summed.
    pub waited: [u64; 4],
    pub waited_ms: u64,
    /// Retries, and asks passed over as the node's retries were spent, for
    /// a community subscribed less than a day before.
    pub retries_new: u64,
    pub no_allowance_new: u64,
}

/// Tries of potential peers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tries {
    pub attempted: u64,
    /// A potential peer due a try was passed over: the node's tries for
    /// the day were used up.
    pub none_left: u64,
    /// Served a checked record: now reachable.
    pub served: u64,
    /// Failed, by cause.
    pub connect_timeout: u64,
    pub connect_error: u64,
    /// Connected, then a request failed or timed out.
    pub request_failed: u64,
    /// Answered, with no checked record this node lacked.
    pub unserved: u64,
    /// Failures that spent the last try: dropped and excluded for 30 days.
    pub excluded: u64,
    /// Answered busy (ADR 0047 §4.2, busy peers): the try counts, but never toward an
    /// exclusion.
    #[serde(default)]
    pub busy: u64,
}

/// One place of a round: the pulls that went to it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub attempts: u64,
    pub answered: u64,
    pub failed: u64,
    /// Answered with a record this node stored.
    pub served: u64,
    pub records: u64,
}

/// Places by kind (ADR 0047 §4.2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Places {
    pub partner: Place,
    pub unworked: Place,
    pub potential: Place,
    /// A place whose kind had no one, given to a reachable peer.
    pub fallback: Place,
}

/// File fetches (`fetch_community_files`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fetches {
    /// Files picked to fetch.
    pub picked: u64,
    /// Already here for another reason: only held for the community too.
    pub already_held: u64,
    /// No reachable peer to fetch from: the round's fetches stopped.
    pub no_peers: u64,
    pub started: u64,
    pub done: u64,
    pub failed: u64,
    /// Cancelled as the subscription stopped.
    pub stopped: u64,
    /// Reachable peers offered as sources, summed over downloads started.
    pub sources: u64,
}

/// Why fetches failed, a fetch at a time: a fetch is one file asked of
/// the endpoints it was offered, one after another (`AttemptsByOutcome`
/// counts each of those).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchFailures {
    /// The owner blocked it, or the hide list holds it.
    pub refused: u64,
    pub no_sources: u64,
    /// No room was made for it.
    pub no_room: u64,
    /// Every source asked, none sent it, and one that has it was busy.
    pub busy: u64,
    /// Every source asked, and none sent it.
    pub none_sent: u64,
    /// Out of time before every source was asked.
    pub timed_out: u64,
    /// More arrived than its post says.
    pub oversized: u64,
    pub other: u64,
}

/// A fetch's attempts, one an endpoint asked, by how each ended (the
/// store's `Outcome`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttemptsByOutcome {
    pub completed: u64,
    pub busy: u64,
    /// It said it doesn't have the file, or won't serve it.
    pub not_hosting: u64,
    pub bad_data: u64,
    pub unreachable: u64,
    /// A dropped connection, an error, nothing sent for a while, or out of
    /// time.
    pub failed: u64,
    /// Slow to start: its part went to a faster endpoint.
    pub handed_on: u64,
    /// More arrived than the post says.
    pub stopped: u64,
    /// This node's room for it ran out as it came (ADR 0047, amended
    /// 2026-12-11: copies go as checked bytes come).
    pub no_room: u64,
    /// Not asked: this node's own connection limits.
    pub not_tried: u64,
}

/// Endpoint attempts, apart by how their fetch ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchAttempts {
    pub of_done: AttemptsByOutcome,
    pub of_failed: AttemptsByOutcome,
}

/// Fetch attempts by what the fetching node knew, when the fetch started,
/// of the source's copy of the file: the latest it had heard of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BySource {
    /// A copy confirmed in the last 7 days: a piece checked, or part of a
    /// checked download sent.
    pub confirmed: AttemptsByOutcome,
    /// Claimed in a `have` answer in the last hour, not confirmed since.
    pub claimed_lately: AttemptsByOutcome,
    /// Claimed earlier, or confirmed more than 7 days ago.
    pub claimed_earlier: AttemptsByOutcome,
    /// It last said it doesn't hold the file: a `have` answer without it, a
    /// piece check or a fetch attempt it said it doesn't host.
    pub said_no: AttemptsByOutcome,
    /// Nothing heard of its copy.
    pub unknown: AttemptsByOutcome,
}

/// Fetches by the best any of their sources was known as.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByBest {
    pub confirmed: u64,
    pub claimed_lately: u64,
    pub claimed_earlier: u64,
    pub said_no: u64,
    pub unknown: u64,
}

/// Failed fetches by the sources they were offered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BySources {
    pub one: u64,
    pub two_or_three: u64,
    pub four_to_seven: u64,
    pub eight_to_fifteen: u64,
    pub more: u64,
}

/// The sources of fetches, by what the node knew of each (P12 4.6
/// trace). Counted only while decisions are recorded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchSources {
    pub of_done: BySource,
    pub of_failed: BySource,
    pub failed_best: ByBest,
    pub failed_by_sources: BySources,
    /// Evidence not kept as the node's table was full.
    pub evidence_dropped: u64,
}

/// Estimating and releasing piece checks of community copies, by how
/// they ended, and the unreachable ones by where they stopped.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PieceChecks {
    pub passed: u64,
    pub bad_data: u64,
    pub not_held: u64,
    pub busy: u64,
    /// Out of time while connecting, asking (opening a stream and sending
    /// the request), or waiting for the answer and reading it.
    pub timed_out_connecting: u64,
    pub timed_out_asking: u64,
    pub timed_out_answering: u64,
    /// Failed otherwise while connecting, or after.
    pub failed_connecting: u64,
    pub failed_later: u64,
}

/// Picking sources for community files (ADR 0047 §4.4, amended
/// 2026-12-07): files passed over for want of a source, the sources
/// offered by what the node knew of each, how each tier's attempts ended,
/// and the evidence against copies noted and ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    /// Files passed over when picking what to fetch: every reachable peer
    /// ready had said lately it doesn't hold the file, or couldn't be
    /// reached for it.
    pub no_source: u64,
    /// Downloads started with a known holder (confirmed, claimed or
    /// announced) among their sources, and those with only peers to
    /// explore.
    pub with_known: u64,
    pub exploring: u64,
    /// Sources offered, by tier, over the downloads started.
    pub offered_confirmed: u64,
    pub offered_claimed: u64,
    pub offered_explored: u64,
    /// Ready peers left out: their latest word was against the file; and
    /// those nothing current was known of, past the 3 explored.
    pub avoided: u64,
    pub unexplored: u64,
    /// Attempts by the tier of their source.
    pub confirmed: AttemptsByOutcome,
    pub claimed: AttemptsByOutcome,
    pub explored: AttemptsByOutcome,
    /// Words against a peer's copy noted: it said no in a `have` answer
    /// (files), a piece check or a fetch; or a piece check or a fetch
    /// couldn't reach it.
    pub no_have: u64,
    pub no_check: u64,
    pub no_fetch: u64,
    pub unreachable_check: u64,
    pub unreachable_fetch: u64,
    /// Such words ended by a later claim or confirmation of the copy.
    pub superseded: u64,
    /// Authors' nodes offered as sources, after the peers (ADR 0047 item
    /// 5), and their attempts.
    #[serde(default)]
    pub offered_author: u64,
    #[serde(default)]
    pub author: AttemptsByOutcome,
    /// Hosts a busy author's node named (part E), offered after the peers
    /// and before the authors' nodes, and their attempts.
    #[serde(default)]
    pub offered_named: u64,
    #[serde(default)]
    pub named: AttemptsByOutcome,
    /// Peers that announced the file (ADR 0047, amended 2026-12-13),
    /// offered after the confirmed and claimed, and their attempts.
    #[serde(default)]
    pub offered_announced: u64,
    #[serde(default)]
    pub announced: AttemptsByOutcome,
}

/// A whole community file fetched, and the source that sent it, while
/// decisions are recorded (`Node::take_community_served`): for the
/// founder's share, what else the fetching node could have asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServedFetch {
    pub server: EndpointId,
    pub blob: BlobHash,
    pub tier: SourceTier,
    /// Its place in the order the sources were asked, from 0.
    pub position: usize,
    /// Sources offered, and the others among them the node knew as
    /// holders (confirmed or claimed).
    pub offered: usize,
    pub known_others: usize,
}

/// A word against a copy, or its end, for `Diag::noted`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Noted {
    NoHave = 0,
    NoCheck = 1,
    NoFetch = 2,
    UnreachableCheck = 3,
    UnreachableFetch = 4,
    Superseded = 5,
}

/// `have` asks, from the asking side; the serving side is in
/// `CommunityTraffic`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Haves {
    pub asked: u64,
    pub answered: u64,
    pub failed: u64,
    pub files_asked: u64,
    pub files_held: u64,
    /// Answers the same as the last one from that peer to the same files.
    pub repeats: u64,
}

/// Busy answers, and this node's waits for the peers that gave them (ADR
/// 0047 §4.2, busy peers, run D): the asking side, then the serving side.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Busy {
    /// Busy answers, by what was asked: a pull of a reachable peer, a try
    /// of a potential one, a `have`, an introduction with its ask for
    /// referrals, a piece check, and an endpoint of a fetch.
    pub pull: u64,
    pub tried: u64,
    pub have: u64,
    pub referral: u64,
    pub check: u64,
    pub fetch: u64,
    /// Waits begun: a first one, or a longer one after a busy answer at the
    /// end of a wait, and of those the ones at the most (30 minutes); and
    /// waits ended early by an answer that wasn't busy.
    pub waits_first: u64,
    pub waits_longer: u64,
    pub waits_most: u64,
    pub waits_ended: u64,
    /// Busy answers that came while a wait went on, to asks made before
    /// it began: the wait stands. Many would show asks not waiting.
    pub during_wait: u64,
    /// Asks passed over as their peer was waited for, by what they would
    /// have been; for a fetch, a source left out.
    pub skipped_pull: u64,
    pub skipped_try: u64,
    pub skipped_have: u64,
    pub skipped_referral: u64,
    pub skipped_check: u64,
    pub skipped_source: u64,
    /// Files not picked to fetch for now, as their known holders were all
    /// waited for, or, none known, every peer that might send one was: not
    /// "no source", picked again once a wait ends.
    pub files_waiting: u64,
    /// Busy piece checks of a copy confirmed then: the confirmation stays.
    pub confirmations_kept: u64,
    /// Potential peers whose tries ran out with a busy one among them:
    /// dropped, not excluded.
    pub dropped: u64,
    /// Serving: strangers' connections closed as busy as all their places
    /// were taken, and community requests answered busy as the node was
    /// serving all it takes at once.
    pub refused_connections: u64,
    pub refused_requests: u64,
    /// Times a stranger took the last of the node's places for strangers
    /// (`strangers::MAX_CONNECTIONS`), so the next was refused.
    pub times_full: u64,
    /// The most strangers' connections this node held at once since it
    /// started.
    pub most_strangers: u64,
}

/// Introductions this node sent (ADR 0047 §4.2, amended for run E): how
/// they were answered, those not sent and why, and the times it stopped
/// introducing itself, having its peers, or started again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntroductionsSent {
    pub sent: u64,
    pub accepted: u64,
    pub known: u64,
    pub deferred: u64,
    /// No answer: the connection or the request failed, or it was busy.
    pub unanswered: u64,
    /// Answered by a node that doesn't say what became of it.
    pub unsaid: u64,
    /// Not sent: the node had its peers; the peer took it or knew it in
    /// the last 24 hours; or it was sent to the peer in the last hour, or
    /// 7 times in its UTC day.
    pub not_needed: u64,
    pub acknowledged: u64,
    pub not_yet: u64,
    /// The node reached 4 usable peers and stopped, or had fewer for an
    /// hour and started again.
    pub stopped: u64,
    pub resumed: u64,
}

/// The estimating checks' allowance (2 a file and 600 on the node a UTC
/// day), as the rounds met it: files with a claim due a check, those left
/// out before any check was chosen, and checks refused as they were taken.
/// Counted while decisions are recorded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckAllowance {
    /// Rounds that looked for claims to check, and those of them with the
    /// node's 600 already spent.
    pub rounds: u64,
    pub rounds_node_spent: u64,
    /// Files with a claim due a check, summed over the rounds.
    pub files_due: u64,
    /// Of them, left out before choosing: the node's 600 were spent; or
    /// the file had had its 2 (the node's not spent).
    pub left_node: u64,
    pub left_file: u64,
    /// Checks chosen, then taken from the allowance, or refused as the
    /// node's 600 or the file's 2 were spent meanwhile.
    pub taken: u64,
    pub refused_node: u64,
    pub refused_file: u64,
}

/// Each download's eligible sources (ADR 0047 §4.4), as ranked: the known
/// holders among them (confirmed or claimed lately), and all of them, the
/// peers nothing current is known of included, before 3 are picked to
/// explore. Peers whose latest word was against the file, or waited for
/// after a busy answer, aren't eligible.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Eligible {
    /// Known holders: none, 1, 2, 3 or more.
    pub known_0: u64,
    pub known_1: u64,
    pub known_2: u64,
    pub known_3: u64,
    /// All eligible: 1, 2 to 3, 4 to 7, 8 to 15, 16 or more.
    pub all_1: u64,
    pub all_2: u64,
    pub all_4: u64,
    pub all_8: u64,
    pub all_16: u64,
}

/// ADR 0051's exploratory variants (B to E), as the rounds met them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScarcityCounts {
    /// Files lacked, by state, summed over the rounds: counted once a
    /// round, as files are picked.
    pub enough: u64,
    pub investigate: u64,
    pub to_copy: u64,
    pub unknown: u64,
    /// Of those: eligible to copy; eligible with no known holder ready nor
    /// on disk; eligible for 24 hours of the node online or more; and,
    /// not eligible, copied early under variant E.
    pub eligible: u64,
    pub eligible_no_holder: u64,
    pub aged: u64,
    pub early: u64,
    /// Deferrals begun; made eligible as the file was to copy, or after
    /// 24 hours online; closed as confirmations reached the target, as the
    /// node held the file, or as no live record used it any more.
    pub deferrals_begun: u64,
    pub eligible_to_copy: u64,
    pub eligible_waited: u64,
    pub closed_confirmed: u64,
    pub closed_held: u64,
    pub closed_gone: u64,
    /// Estimating checks taken, by what they were for (variants C to E).
    pub checks_investigate: u64,
    pub checks_expiring: u64,
    pub checks_other: u64,
    /// Download attempts answered "not hosting" by the endpoint offered as
    /// a holder, and of those within 10 minutes of its claim, its claims
    /// then not taken for 7 days; and partial copies: a peer that sent
    /// some of the file, then lacked a chunk. Under variants B to E.
    pub not_hosting: u64,
    pub not_hosting_fresh: u64,
    pub partial: u64,
    /// Estimating or release checks that couldn't reach a peer, its
    /// confirmation kept, discounted (B to E).
    pub unreachable_kept: u64,
}

/// Ordinary distribution's transfers by cause (ADR 0047, amended
/// 2026-12-10): files of new posts, fetched before anyone looks at them,
/// apart from files the owner opened. Counted while copies aren't
/// (`SimSettings::community_counting` off).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Distribution {
    /// Files of new posts picked to fetch, fetched from another node, and
    /// the bytes of those.
    pub new_picked: u64,
    pub new_done: u64,
    pub new_bytes: u64,
    /// The same of files the owner opened.
    pub opened_picked: u64,
    pub opened_done: u64,
    pub opened_bytes: u64,
    /// The same of files a newcomer's first fill found.
    #[serde(default)]
    pub fill_picked: u64,
    #[serde(default)]
    pub fill_done: u64,
    #[serde(default)]
    pub fill_bytes: u64,
    /// Copies let go at once for a wanted file's room, and their bytes.
    pub turned_over: u64,
    pub turned_over_bytes: u64,
    /// Wanted files passed over as no copy could go for them.
    pub no_room: u64,
    /// Copies let go for records' room, as records come before copies
    /// (ADR 0047, amended 2026-12-11), and their bytes.
    #[serde(default)]
    pub for_records: u64,
    #[serde(default)]
    pub for_records_bytes: u64,
    /// Ordinary records passed over for room, leaving their community
    /// behind.
    #[serde(default)]
    pub records_passed_over: u64,
    /// The owner's own records refused for room: what was left was hers,
    /// or essential.
    #[serde(default)]
    pub own_refused: u64,
    /// Parts of files that stopped community fetches left, kept for their
    /// next tries (ADR 0047, amended 2026-12-11), each time one was kept.
    #[serde(default)]
    pub parts_kept: u64,
    /// Parts let go: for a wanted file's room, once stalled, or at the
    /// round's fit, and their bytes.
    #[serde(default)]
    pub parts_let_go: u64,
    #[serde(default)]
    pub parts_let_go_bytes: u64,
}

/// Newcomers' first fills (ADR 0047, amended 2026-12-10): their questions,
/// and how they ended with what they knew then.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fills {
    pub begun: u64,
    /// `have` questions asked for a fill, answered, about how many files,
    /// and how many of those were said to be held.
    pub asked: u64,
    pub answered: u64,
    pub files_asked: u64,
    pub files_held: u64,
    /// Fills ended: a file didn't fit, every file was asked about, or the
    /// time ran out.
    pub ended_full: u64,
    pub ended_covered: u64,
    pub ended_deadline: u64,
    /// Summed over the fills ended: files asked of enough peers, and of
    /// those held by none and by one; files left unknown; and the online
    /// time they took, in milliseconds.
    pub known: u64,
    pub held_by_none: u64,
    pub held_by_one: u64,
    pub unknown: u64,
    pub online_ms: u64,
}

/// Authors' profiles passed on within communities (ADR 0047 item 5, stage
/// 4 part D).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profiles {
    /// `profiles` questions this node asked, answered and not, the authors
    /// they named, and the profiles their answers held.
    pub asked: u64,
    pub answered: u64,
    pub failed: u64,
    pub authors_asked: u64,
    pub received: u64,
    /// Of those received: kept, newer than any held; no newer than one
    /// held; and refused by a check (not asked for, not an author of a
    /// post here, the signature or a revoked key, dated ahead, blocked).
    pub taken: u64,
    pub not_newer: u64,
    pub refused: u64,
    /// Questions this node answered, the profiles it gave, and questions
    /// it gave none for as they didn't come from a community media
    /// endpoint with its binding.
    pub served_asks: u64,
    pub served: u64,
    pub unbound: u64,
    /// Authors whose node couldn't be reached where their profile said, so
    /// their peers are asked for a newer one.
    pub stale: u64,
}

/// Hosting notifications and the holders a busy author names (ADR 0047,
/// amended 2026-12-10, stage 4 part E).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hosting {
    /// As a subscriber: notifications queued, and dropped as the queue was
    /// full; sent, answered, and kept by the author's node; tried again;
    /// dropped as the file wasn't held for the community any more, as the
    /// author's profile didn't come in time, or after the last try; and
    /// waits for a profile.
    pub queued: u64,
    pub queue_full: u64,
    pub sent: u64,
    pub answered: u64,
    pub kept: u64,
    pub retried: u64,
    pub not_held: u64,
    pub no_profile: u64,
    pub out_of_tries: u64,
    pub profile_waits: u64,
    /// As an author: notifications received; given nothing as not from a
    /// bound media endpoint, or not of the owner's file; announcers new and
    /// announced again; piece checks passed, failed, and deferred (out of
    /// reach or busy); announcements expired, and of those never checked.
    pub received: u64,
    pub unbound: u64,
    pub not_own: u64,
    pub announcers_new: u64,
    pub announcers_renewed: u64,
    pub checks_passed: u64,
    pub checks_failed: u64,
    pub checks_deferred: u64,
    pub expired: u64,
    pub expired_unchecked: u64,
    /// As an author: `who_hosts` answered, the names given, questions given
    /// none (unbound, not the owner's file), and names held back by the
    /// day's limits (an asker's 8, a file's 16).
    pub who_hosts_served: u64,
    pub names_given: u64,
    pub who_hosts_refused: u64,
    pub names_held_back: u64,
    /// As a subscriber: `who_hosts` made due by a busy author's node, asked,
    /// answered, failed, and the names received.
    pub who_hosts_due: u64,
    pub who_hosts_asked: u64,
    pub who_hosts_answered: u64,
    pub who_hosts_failed: u64,
    pub names_received: u64,
}

/// Holders announce (ADR 0047, amended 2026-12-13): what a node announced,
/// and what it made of the announcements it received.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Announcements {
    /// As a holder: files queued to announce, as an author's or as any
    /// holder's, and dropped as the queue was full; files announced, each
    /// to however many peers; messages sent, failed, and files named in
    /// them; and files with no peer to tell.
    pub queued: u64,
    pub queued_author: u64,
    pub queue_full: u64,
    pub files_announced: u64,
    pub messages: u64,
    pub messages_failed: u64,
    pub files_named: u64,
    pub no_peer: u64,
    /// As a receiver: messages and files received; messages dropped as not
    /// from a bound media endpoint, for a community not subscribed or
    /// paused, or from a sender that isn't an established peer (an
    /// introduction then); files past a limit of the sender's, the
    /// community's or the node's an hour.
    pub received: u64,
    pub files_received: u64,
    pub unbound: u64,
    pub not_subscribed: u64,
    pub unknown_sender: u64,
    pub sender_limit: u64,
    pub community_limit: u64,
    pub node_limit: u64,
    /// Files taken: a new announced source, one announced again, a source
    /// kept for a file already held, and those dropped as a table of
    /// sources was full; files not wanted (not a new post's).
    pub taken: u64,
    pub renewed: u64,
    pub already_held: u64,
    pub sources_full: u64,
    pub not_wanted: u64,
    /// Files whose post hadn't been seen: kept to wait for it, dropped as
    /// that table was full, matched by a record later, and expired with
    /// none; pulls brought forward for them, those refused by the hour's
    /// limits, and how the pulls went.
    pub unseen: u64,
    pub unseen_full: u64,
    pub unseen_matched: u64,
    pub unseen_expired: u64,
    pub pulls_forward: u64,
    pub pulls_forward_refused: u64,
    pub pulls_forward_answered: u64,
    pub pulls_forward_failed: u64,
    /// A new source ended a file's wait for a busy source (item 8), and
    /// those it couldn't as the file's 4 a day were spent; a sender's wait
    /// after a no ended by its announcement.
    pub busy_waits_ended: u64,
    pub busy_wait_ends_spent: u64,
    pub unheld_ended: u64,
    /// Recovery (item 9), as the asker: questions sent, and those with no
    /// answer; files named in them, those the peer said it holds (each
    /// then taken as an announced source, counted above) and those it said
    /// it doesn't; rounds with files due that no peer pulled could be
    /// asked about.
    pub recovery_questions: u64,
    pub recovery_failed: u64,
    pub recovery_files_asked: u64,
    pub recovery_held: u64,
    pub recovery_not_held: u64,
    pub recovery_unasked: u64,
    /// Peer recovery (amended 2026-12-13, second, part 4): questions that
    /// named a file brought forward, the files brought forward named in
    /// them, and those of them the peer said it holds.
    pub recovery_early: u64,
    pub recovery_early_files: u64,
    pub recovery_early_held: u64,
    /// The files the owner opened that no peer but their authors' nodes
    /// was known to hold (amended 2026-12-17), as the asker: questions
    /// sent from the viewing endpoints for opened files, and those with no
    /// answer; files named in them, those the peer said it holds (each
    /// then a claimed source of it) and those it said it doesn't; rounds
    /// with such files and no peer that could be asked.
    pub opened_questions: u64,
    pub opened_failed: u64,
    pub opened_files_asked: u64,
    pub opened_held: u64,
    pub opened_not_held: u64,
    pub opened_unasked: u64,
    /// As the peer asked: files noted for an established peer that asked
    /// about them, notes pushed out by the bounds, and peers told first
    /// in an announcement because of a note.
    pub notes_kept: u64,
    pub notes_dropped: u64,
    pub noted_first: u64,
}

/// Each count of `Announcements`, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AnnounceCount {
    Queued,
    QueuedAuthor,
    QueueFull,
    FilesAnnounced,
    Messages,
    MessagesFailed,
    FilesNamed,
    NoPeer,
    Received,
    FilesReceived,
    Unbound,
    NotSubscribed,
    UnknownSender,
    SenderLimit,
    CommunityLimit,
    NodeLimit,
    Taken,
    Renewed,
    AlreadyHeld,
    SourcesFull,
    NotWanted,
    Unseen,
    UnseenFull,
    UnseenMatched,
    UnseenExpired,
    PullsForward,
    PullsForwardRefused,
    PullsForwardAnswered,
    PullsForwardFailed,
    BusyWaitsEnded,
    BusyWaitEndsSpent,
    UnheldEnded,
    RecoveryQuestions,
    RecoveryFailed,
    RecoveryFilesAsked,
    RecoveryHeld,
    RecoveryNotHeld,
    RecoveryUnasked,
    RecoveryEarly,
    RecoveryEarlyFiles,
    RecoveryEarlyHeld,
    OpenedQuestions,
    OpenedFailed,
    OpenedFilesAsked,
    OpenedHeld,
    OpenedNotHeld,
    OpenedUnasked,
    NotesKept,
    NotesDropped,
    NotedFirst,
}

const ANNOUNCE_COUNTS: usize = AnnounceCount::NotedFirst as usize + 1;

/// The author's help, a variant (ADR 0047, amended 2026-12-13, second, part
/// 5): what authors' nodes did for their new posts' files, and what the
/// nodes about to ask them for one did first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Assist {
    /// As an author: piece checks of announced copies of new posts' files
    /// with fewer than 3 checked holders, with fewer than 16, and of any
    /// other file.
    pub checks_first: u64,
    pub checks_more: u64,
    pub checks_rest: u64,
    /// As an author: `who_hosts` about new posts' files answered; of them,
    /// those with no checked holder to name, those that named one, and of
    /// those, the ones naming another than the asker was named before for
    /// the file that day; those that named nobody as the asker had been
    /// named every one of the day's set, and as the day's record of names
    /// given was full.
    pub served: u64,
    pub none_checked: u64,
    pub named: u64,
    pub named_another: u64,
    pub none_left: u64,
    pub record_full: u64,
    /// As the node about to ask an author's node for a new post's file:
    /// `who_hosts` asked first, answered, answered with nobody, names
    /// received, and failed (no answer, or busy). Not asked: the file's 2
    /// a day were used, one went less than a round ago, the round's 4
    /// were used, or recovery hadn't asked about the file yet (peer
    /// recovery on).
    pub asked: u64,
    pub answered: u64,
    pub answered_empty: u64,
    pub names_received: u64,
    pub failed: u64,
    pub day_used: u64,
    pub same_round: u64,
    pub round_full: u64,
    pub waits_recovery: u64,
    /// As a holder: hosting notifications queued to go at once, for new
    /// posts' files that came by automatic distribution.
    pub prompt_notes: u64,
}

/// Each count of `Assist`, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AssistCount {
    ChecksFirst,
    ChecksMore,
    ChecksRest,
    Served,
    NoneChecked,
    Named,
    NamedAnother,
    NoneLeft,
    RecordFull,
    Asked,
    Answered,
    AnsweredEmpty,
    NamesReceived,
    Failed,
    DayUsed,
    SameRound,
    RoundFull,
    WaitsRecovery,
    PromptNotes,
}

const ASSIST_COUNTS: usize = AssistCount::PromptNotes as usize + 1;

/// The route community files are fetched by (ADR 0047, the route's
/// correction): viewing endpoints leased for them, what that cost, and the
/// viewing endpoints made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FetchRoute {
    /// Attempts that asked for a viewing endpoint for their source; of
    /// them, leased one for automatic distribution's fetches, leased one
    /// for files the owner opened, and couldn't have one made. The rest
    /// gave up waiting at the download's deadline.
    pub asked: u64,
    pub leased_automatic: u64,
    pub leased_opened: u64,
    pub failed: u64,
    /// Leases that waited for one of the node's viewing endpoints to be
    /// free (`viewing::MAX_VIEWING`): how many, how long in all, and the
    /// longest.
    pub waited: u64,
    pub wait_ms: u64,
    pub most_wait_ms: u64,
    /// Viewing endpoints the node made, whatever for: its community pulls
    /// and fetches, and its private viewing.
    pub endpoints_made: u64,
}

/// Each count of `FetchRoute` but its longest wait and endpoints made, in
/// its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RouteCount {
    Asked,
    LeasedAutomatic,
    LeasedOpened,
    Failed,
    Waited,
    WaitMs,
}

const ROUTE_COUNTS: usize = RouteCount::WaitMs as usize + 1;

/// Asks of one cause that didn't get the file, by how each ended (ADR 0047,
/// part F).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskOutcomes {
    /// The source said it doesn't host the file.
    pub not_held: u64,
    /// It couldn't be reached.
    pub unreachable: u64,
    /// It answered busy.
    pub busy: u64,
    /// The attempt failed otherwise: a connection kept from before that
    /// no longer answered, nothing sent for a while, or out of time.
    #[serde(default)]
    pub failed: u64,
}

/// Failed asks, the growing wait, and the files that failed (ADR 0047,
/// amended 2026-12-10, stage 4 part F). Counted while copies aren't.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failures {
    /// Sources asked for a file that didn't send it, by why the file was
    /// wanted: a new post's, one the owner opened, one the first fill found.
    pub new: AskOutcomes,
    pub opened: AskOutcomes,
    pub fill: AskOutcomes,
    /// Words against a source and file that began a wait: a first (2
    /// hours), a second (4), a third or later (8); and words that came
    /// while one waited, starting the same wait again. A word is a no, or
    /// an attempt that couldn't reach the source or failed otherwise.
    pub waits_first: u64,
    pub waits_second: u64,
    pub waits_longest: u64,
    pub waits_again: u64,
    /// Waits ended before their time: by a claim, a checked piece, the
    /// author's node naming the source, the author back (a newer post or
    /// profile of hers).
    pub ended_claim: u64,
    pub ended_confirmed: u64,
    pub ended_named: u64,
    pub ended_author_back: u64,
    /// Fetches that failed: a file's first, and again.
    pub files_failed: u64,
    pub files_failed_again: u64,
    /// Failed files put back in their place by fresh word that someone
    /// holds them: a peer's claim, a name from the author's node.
    pub lifted_claim: u64,
    pub lifted_named: u64,
    /// Failed files that came at last; from their first failure to coming,
    /// in milliseconds, summed, and the longest.
    pub recovered: u64,
    pub recovered_ms: u64,
    pub recovered_most_ms: u64,
    /// Rounds with failed files of new posts waiting; of those, every 4th,
    /// whose first place goes to the one tried longest ago: its picks, and
    /// those rounds with no failed file it could pick. Failed files picked
    /// in their place behind the rest.
    pub rounds_waiting: u64,
    pub guard_rounds: u64,
    pub guard_picks: u64,
    pub guard_none: u64,
    pub failed_picked: u64,
    /// A file's own wait (ADR 0047, amended 2026-12-11): fetches cut to
    /// the most sources a cycle asks; fetches that brought nothing, each
    /// beginning a wait; picks passed over as the file waited; sources
    /// whose checked bytes first counted as evidence the file exists, and
    /// of those, ones that ended a wait early; short waits begun.
    #[serde(default)]
    pub cycles_cut: u64,
    #[serde(default)]
    pub file_waits_begun: u64,
    #[serde(default)]
    pub files_waiting: u64,
    #[serde(default)]
    pub evidence: u64,
    #[serde(default)]
    pub file_waits_ended: u64,
    #[serde(default)]
    pub short_waits: u64,
    /// Fetches that brought nothing while a known source of the file
    /// waited out its busy delay (amended 2026-12-12): counted as busy, the
    /// file waited for that delay to end, its own wait unchanged.
    #[serde(default)]
    pub waited_for_busy: u64,
}

/// Each count of `Failures`, in its order, the asks first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FailureCount {
    WaitsFirst = 12,
    WaitsSecond,
    WaitsLongest,
    WaitsAgain,
    EndedClaim,
    EndedConfirmed,
    EndedNamed,
    EndedAuthorBack,
    FilesFailed,
    FilesFailedAgain,
    LiftedClaim,
    LiftedNamed,
    Recovered,
    RecoveredMs,
    RecoveredMostMs,
    RoundsWaiting,
    GuardRounds,
    GuardPicks,
    GuardNone,
    FailedPicked,
    CyclesCut,
    FileWaitsBegun,
    FilesWaiting,
    Evidence,
    FileWaitsEnded,
    ShortWaits,
    WaitedForBusy,
}

const FAILURE_COUNTS: usize = FailureCount::WaitedForBusy as usize + 1;

/// Each count of `Hosting`, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HostingCount {
    Queued,
    QueueFull,
    Sent,
    Answered,
    Kept,
    Retried,
    NotHeld,
    NoProfile,
    OutOfTries,
    ProfileWaits,
    Received,
    Unbound,
    NotOwn,
    AnnouncersNew,
    AnnouncersRenewed,
    ChecksPassed,
    ChecksFailed,
    ChecksDeferred,
    Expired,
    ExpiredUnchecked,
    WhoHostsServed,
    NamesGiven,
    WhoHostsRefused,
    NamesHeldBack,
    WhoHostsDue,
    WhoHostsAsked,
    WhoHostsAnswered,
    WhoHostsFailed,
    NamesReceived,
}

const HOSTING_COUNTS: usize = HostingCount::NamesReceived as usize + 1;

/// What became of one profile in an answer to `profiles`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProfileTaken {
    Taken,
    NotNewer,
    Refused,
}

/// Each count of `ScarcityCounts`, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScarcityCount {
    Enough,
    Investigate,
    ToCopy,
    Unknown,
    Eligible,
    EligibleNoHolder,
    Aged,
    Early,
    DeferralsBegun,
    EligibleToCopy,
    EligibleWaited,
    ClosedConfirmed,
    ClosedHeld,
    ClosedGone,
    ChecksInvestigate,
    ChecksExpiring,
    ChecksOther,
    NotHosting,
    NotHostingFresh,
    Partial,
    UnreachableKept,
}

/// Kinds of `ScarcityCount`.
const SCARCITY_COUNTS: usize = ScarcityCount::UnreachableKept as usize + 1;

/// What a busy answer, or a wait for a busy peer, came in, for `Diag::busy`
/// and `Diag::busy_skipped`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BusyPath {
    Pull = 0,
    Try = 1,
    Have = 2,
    Referral = 3,
    Check = 4,
    /// An endpoint of a fetch; skipped, a source left out.
    Fetch = 5,
}

/// Community work and its `worker` questions (ADR 0048 §5.1, part 5.1b).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    /// Questions asked, answers that came, and those that didn't.
    pub asked: u64,
    pub answered: u64,
    pub failed: u64,
    /// Answers that didn't check out: another endpoint, community or day,
    /// a binding missing, a revoked key.
    pub refused: u64,
    /// Assignments kept, and of those the ones that credited a day.
    pub kept: u64,
    pub credited: u64,
    /// A different assignment where one was kept: the endpoint's penalty.
    pub conflicts: u64,
    /// Assignments not kept because the table was full of ones that
    /// mustn't go: no credit.
    pub declined: u64,
    /// Kept assignments no longer used: a later profile dropped the
    /// binding, or the key that signed it was revoked.
    pub stopped: u64,
    /// Endpoint-days that waited 2 days with no answer, uncredited.
    pub expired: u64,
    /// Rounds whose questions stopped at the time budget.
    pub cut_short: u64,
}

/// Connections of one kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conns {
    pub attempts: u64,
    pub done: u64,
    pub timed_out: u64,
    pub errored: u64,
    /// Time to connect, of those done: under 10 ms, 100 ms, 1 s, and over.
    pub under_10ms: u64,
    pub under_100ms: u64,
    pub under_1s: u64,
    pub over_1s: u64,
    pub connect_ms: u64,
    pub max_connect_ms: u64,
}

/// Connections by what they were for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnsByKind {
    /// Pulls of records, and `have` asks: from a viewing endpoint.
    pub pull: Conns,
    pub have: Conns,
    /// Introductions and referral asks: from the media endpoint.
    pub referral: Conns,
    /// `profiles` questions: from the media endpoint.
    #[serde(default)]
    pub profile: Conns,
    /// Hosting notifications and `who_hosts`: from the media endpoint.
    #[serde(default)]
    pub hosting: Conns,
    /// Announcements and recovery's questions: from the media endpoint
    /// (ADR 0047, amended 2026-12-13).
    #[serde(default)]
    pub announce: Conns,
}

/// Time in one phase of `pull_communities`, over the rounds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Phase {
    pub count: u64,
    pub micros: u64,
    pub max_micros: u64,
}

/// The phases of a round, in order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Phases {
    /// Pending records and checking subscriptions expired, founding records
    /// tried again, files let go.
    pub expire: Phase,
    pub fit_room: Phase,
    pub forget_quiet: Phase,
    pub pull_places: Phase,
    pub survey_copies: Phase,
    /// Voucher walks, standing, rejoining, a community at a time.
    pub standing: Phase,
    /// The owner's vouches and withdrawals, and the budget.
    pub owner: Phase,
    pub fetch_files: Phase,
    pub releases: Phase,
    /// The whole round.
    pub round: Phase,
    /// The `worker` questions (ADR 0048 §5.1).
    #[serde(default)]
    pub workers: Phase,
}

/// A copy of the counts at one moment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityDiag {
    /// Introductions received, by what became of them.
    pub introductions: ByReferral,
    /// Referrals received in answers to this node's asks, by what became
    /// of them.
    pub referrals: ByReferral,
    pub asks: Asks,
    pub tries: Tries,
    pub places: Places,
    pub fetches: Fetches,
    /// Why fetches failed, and how each endpoint attempt of a fetch ended.
    #[serde(default)]
    pub fetch_failures: FetchFailures,
    #[serde(default)]
    pub fetch_attempts: FetchAttempts,
    #[serde(default)]
    pub fetch_sources: FetchSources,
    #[serde(default)]
    pub piece_checks: PieceChecks,
    #[serde(default)]
    pub selection: Selection,
    pub haves: Haves,
    #[serde(default)]
    pub work: Work,
    pub conns: ConnsByKind,
    pub phases: Phases,
    #[serde(default)]
    pub busy: Busy,
    #[serde(default)]
    pub intros_sent: IntroductionsSent,
    #[serde(default)]
    pub allowance: CheckAllowance,
    #[serde(default)]
    pub eligible: Eligible,
    #[serde(default)]
    pub scarcity: ScarcityCounts,
    #[serde(default)]
    pub distribution: Distribution,
    #[serde(default)]
    pub fills: Fills,
    #[serde(default)]
    pub profiles: Profiles,
    #[serde(default)]
    pub hosting: Hosting,
    #[serde(default)]
    pub failures: Failures,
    #[serde(default)]
    pub announcements: Announcements,
    #[serde(default)]
    pub assist: Assist,
    #[serde(default)]
    pub route: FetchRoute,
}

/// Why one try of a potential peer failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TryFailure {
    ConnectTimeout,
    ConnectError,
    RequestFailed,
    /// Answered, with no checked record this node lacked.
    Unserved,
    /// Answered busy: never counted toward an exclusion.
    Busy,
}

/// A potential peer dropped and excluded after its last try failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exclusion {
    pub community: CommunityId,
    pub peer: EndpointId,
    pub at_ms: i64,
    /// Its failed tries, oldest first, as far as this node saw them since
    /// it started.
    pub failures: Vec<TryFailure>,
}

/// `N` counters, for more than `Default` derives for an array.
#[derive(Debug)]
struct Counters<const N: usize>([AtomicU64; N]);

impl<const N: usize> Default for Counters<N> {
    fn default() -> Self {
        Self(std::array::from_fn(|_| AtomicU64::new(0)))
    }
}

impl<const N: usize> std::ops::Deref for Counters<N> {
    type Target = [AtomicU64; N];
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// The counters.
#[derive(Debug, Default)]
pub(crate) struct Diag {
    introductions: ByReferralCounters,
    referrals: ByReferralCounters,
    asks: [AtomicU64; 9],
    tries: [AtomicU64; 9],
    places: [[AtomicU64; 5]; 4],
    fetches: [AtomicU64; 8],
    fetch_failures: [AtomicU64; 8],
    /// Attempts of fetches done, then of those failed, by `Outcome`.
    fetch_attempts: [[AtomicU64; Outcome::COUNT]; 2],
    haves: [AtomicU64; 6],
    work: [AtomicU64; 11],
    conns: [ConnCounters; 6],
    phases: [PhaseCounters; 11],
    /// Each potential peer's failed tries since its last success.
    failures: Mutex<HashMap<(CommunityId, EndpointId), Vec<TryFailure>>>,
    exclusions: Mutex<Vec<Exclusion>>,
    by_retry: Mutex<ByRetry>,
    /// Introductions received since `osp-sim` last took them, by the
    /// endpoint that sent them.
    introduced_by: Mutex<HashMap<EndpointId, ByReferral>>,
    /// A hash of each peer's last `have` answer, with what was asked.
    last_have: Mutex<HashMap<EndpointId, u64>>,
    /// Attempts of fetches done, then failed, by `SourceKnown`, by `Outcome`.
    source_attempts: [[[AtomicU64; Outcome::COUNT]; SOURCE_KINDS]; 2],
    /// Failed fetches by their best source, then by the sources offered.
    failed_best: [AtomicU64; SOURCE_KINDS],
    failed_by_sources: [AtomicU64; 5],
    piece_checks: [AtomicU64; 9],
    /// `Selection`'s counts, in its order, then its attempts by tier.
    selection: [AtomicU64; 17],
    selection_attempts: [[AtomicU64; Outcome::COUNT]; 6],
    /// Whole files fetched and who sent them, while decisions are
    /// recorded, until `osp-sim` takes them.
    served: Mutex<Vec<ServedFetch>>,
    /// The latest heard of each peer's copy of each file, while decisions
    /// are recorded: the trace's memory, never the node's.
    evidence: Mutex<HashMap<(u64, u64), (i64, Heard)>>,
    evidence_dropped: AtomicU64,
    /// `Busy`'s counts, in its order, and its most.
    busy: [AtomicU64; 23],
    most_strangers: AtomicU64,
    /// `IntroductionsSent`'s, `CheckAllowance`'s and `Eligible`'s counts,
    /// each in its order.
    intros_sent: [AtomicU64; 11],
    allowance: [AtomicU64; 8],
    eligible: [AtomicU64; 9],
    scarcity: [AtomicU64; SCARCITY_COUNTS],
    /// `Distribution`'s counts, in its order.
    distribution: [AtomicU64; 19],
    /// `Fills`' counts, in its order.
    fills: [AtomicU64; 13],
    /// `Profiles`' counts, in its order.
    profiles: [AtomicU64; 12],
    /// `Hosting`'s counts, in `HostingCount`'s order.
    hosting: [AtomicU64; HOSTING_COUNTS],
    /// `Announcements`' counts, in `AnnounceCount`'s order.
    announce: Counters<ANNOUNCE_COUNTS>,
    /// `Assist`'s counts, in `AssistCount`'s order.
    assist: Counters<ASSIST_COUNTS>,
    /// `FetchRoute`'s counts, in `RouteCount`'s order, and its longest wait.
    route: Counters<ROUTE_COUNTS>,
    most_lease_wait_ms: AtomicU64,
    /// `Failures`' counts: its asks by cause and outcome, then in
    /// `FailureCount`'s order.
    part_f: Counters<FAILURE_COUNTS>,
}

/// Most whole files fetched kept until `osp-sim` takes them, as it does
/// every round.
const MAX_SERVED_KEPT: usize = 4096;

/// Kinds of `SourceKnown`.
const SOURCE_KINDS: usize = 5;
/// Most pairs of peer and file `Diag::evidence` keeps.
const MAX_EVIDENCE: usize = 1 << 16;
/// How recent a claim is "lately": the least time between two `have`s.
const LATELY_MS: i64 = crate::db::community_copies::HAVE_EVERY_MS;

/// What was last heard of a peer's copy of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Heard {
    Claimed,
    Confirmed,
    SaidNo,
    /// A piece check that couldn't reach it: what it holds is unknown.
    Unanswered,
}

/// What a fetching node knew of a source's copy when the fetch started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum SourceKnown {
    Confirmed = 0,
    ClaimedLately = 1,
    ClaimedEarlier = 2,
    SaidNo = 3,
    Unknown = 4,
}

fn key(peer: &EndpointId, blob: &BlobHash) -> (u64, u64) {
    let p = peer.as_bytes();
    let b = blob.as_bytes();
    (
        u64::from_le_bytes(p[..8].try_into().unwrap_or_default()),
        u64::from_le_bytes(b[..8].try_into().unwrap_or_default()),
    )
}

#[derive(Debug, Default)]
struct ByReferralCounters([AtomicU64; 6]);

impl ByReferral {
    /// This and `other` together.
    pub fn plus(&self, other: &Self) -> Self {
        self.combine(other, false)
    }

    fn add(&mut self, r: Referral) {
        let n = match r {
            Referral::Taken => &mut self.taken,
            Referral::Known => &mut self.known,
            Referral::Excluded => &mut self.excluded,
            Referral::TooMany => &mut self.too_many,
            Referral::Full => &mut self.full,
            Referral::NotSubscribed => &mut self.not_subscribed,
        };
        *n += 1;
    }
}

/// Most introducers whose introductions are kept apart until `osp-sim`
/// takes them; past that they're only counted together. The harness
/// takes them every round.
const MAX_INTRODUCERS: usize = 4096;

impl ByReferralCounters {
    fn add(&self, r: Referral) {
        let i = match r {
            Referral::Taken => 0,
            Referral::Known => 1,
            Referral::Excluded => 2,
            Referral::TooMany => 3,
            Referral::Full => 4,
            Referral::NotSubscribed => 5,
        };
        self.0[i].fetch_add(1, Relaxed);
    }

    fn now(&self) -> ByReferral {
        let v = load(&self.0);
        ByReferral {
            taken: v[0],
            known: v[1],
            excluded: v[2],
            too_many: v[3],
            full: v[4],
            not_subscribed: v[5],
        }
    }
}

#[derive(Debug, Default)]
struct ConnCounters([AtomicU64; 10]);

#[derive(Debug, Default)]
struct PhaseCounters {
    count: AtomicU64,
    micros: AtomicU64,
    max_micros: AtomicU64,
}

/// Where `why`'s three counts begin in `Diag::distribution`.
fn cause(why: Why) -> usize {
    match why {
        Why::New => 0,
        Why::Opened => 3,
        Why::Fill => 6,
    }
}

/// Where `why`'s four failed-ask counts begin in `Diag::part_f`.
fn asks_of(why: Why) -> usize {
    match why {
        Why::New => 0,
        Why::Opened => 4,
        Why::Fill => 8,
    }
}

fn load<const N: usize>(a: &[AtomicU64; N]) -> [u64; N] {
    std::array::from_fn(|i| a[i].load(Relaxed))
}

fn bump(a: &AtomicU64) {
    a.fetch_add(1, Relaxed);
}

/// A place's kind, for `Diag::place`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlaceKind {
    Partner = 0,
    Unworked = 1,
    Potential = 2,
    Fallback = 3,
}

/// What came of a pull at one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlaceOutcome {
    Attempt,
    Answered { records: usize },
    Failed,
}

/// What a connection was for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConnKind {
    Pull = 0,
    Have = 1,
    Referral = 2,
    Profile = 3,
    Hosting = 4,
    Announce = 5,
}

/// How a connection attempt ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Connected {
    Done(Duration),
    TimedOut,
    Errored,
}

/// A step of an ask for referrals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ask {
    /// Asked: a first ask (retry 0) or retry 1 to 6, and whether the
    /// community was subscribed less than a day before.
    Asked {
        retry: u8,
        new: bool,
    },
    /// Answered, with what came after unsuccessful asks: how long after
    /// the first.
    Answered {
        referrals: usize,
        retry: u8,
        waited_ms: Option<i64>,
    },
    Failed,
    /// Not asked: the peer's retries for the rolling day were spent.
    Spent,
    /// Not asked: the node's retries for the rolling day were spent.
    NoAllowance {
        new: bool,
    },
}

/// A step of a try of a potential peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Try {
    Attempted,
    NoneLeft,
    Served,
    Failed(TryFailure),
}

/// A step of a file fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fetch {
    Picked,
    AlreadyHeld,
    NoPeers,
    Started {
        sources: usize,
    },
    /// Done, with its attempts.
    Done(AttemptCounts),
    /// Failed, why, and its attempts.
    Failed(DownloadFailure, AttemptCounts),
    Stopped,
}

/// A phase of a round, for `Diag::phase`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PhaseKind {
    Expire = 0,
    FitRoom = 1,
    ForgetQuiet = 2,
    PullPlaces = 3,
    SurveyCopies = 4,
    Standing = 5,
    Owner = 6,
    FetchFiles = 7,
    Releases = 8,
    Round = 9,
    Workers = 10,
}

/// What became of community work, for `Diag::work`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkEvent {
    Asked = 0,
    Answered = 1,
    Failed = 2,
    Refused = 3,
    Kept = 4,
    Credited = 5,
    Conflict = 6,
    Declined = 7,
    Stopped = 8,
    Expired = 9,
    CutShort = 10,
}

impl Diag {
    /// An introduction from `from`, and what became of it.
    pub(crate) fn introduction(&self, from: &EndpointId, r: Referral) {
        self.introductions.add(r);
        let mut by = lock(&self.introduced_by);
        if by.len() < MAX_INTRODUCERS || by.contains_key(from) {
            by.entry(*from).or_default().add(r);
        }
    }

    pub(crate) fn take_introductions(&self) -> Vec<(EndpointId, ByReferral)> {
        lock(&self.introduced_by).drain().collect()
    }

    pub(crate) fn referral(&self, r: Referral) {
        self.referrals.add(r);
    }

    pub(crate) fn ask(&self, a: Ask) {
        match a {
            Ask::Asked { retry, new } => {
                bump(&self.asks[0]);
                if let Some(i) = (retry as usize).checked_sub(1) {
                    bump(&self.asks[5]);
                    let mut b = lock(&self.by_retry);
                    b.asked[i.min(5)] += 1;
                    b.retries_new += u64::from(new);
                }
            }
            Ask::Answered { referrals: 0, .. } => bump(&self.asks[2]),
            Ask::Answered {
                referrals,
                retry,
                waited_ms,
            } => {
                bump(&self.asks[1]);
                self.asks[4].fetch_add(referrals as u64, Relaxed);
                let mut b = lock(&self.by_retry);
                if let Some(i) = (retry as usize).checked_sub(1) {
                    bump(&self.asks[6]);
                    b.referred[i.min(5)] += 1;
                }
                if let Some(ms) = waited_ms {
                    const HOUR: i64 = 3_600_000;
                    let i = if ms <= HOUR {
                        0
                    } else if ms <= 2 * HOUR {
                        1
                    } else if ms <= 6 * HOUR {
                        2
                    } else {
                        3
                    };
                    b.waited[i] += 1;
                    b.waited_ms += ms.max(0) as u64;
                }
            }
            Ask::Failed => bump(&self.asks[3]),
            Ask::Spent => bump(&self.asks[7]),
            Ask::NoAllowance { new } => {
                bump(&self.asks[8]);
                lock(&self.by_retry).no_allowance_new += u64::from(new);
            }
        }
    }

    /// A try's step. A failure is remembered against `peer` until it's
    /// served or excluded (`Diag::excluded`).
    pub(crate) fn try_(&self, community: &CommunityId, peer: &EndpointId, t: Try) {
        let i = match t {
            Try::Attempted => 0,
            Try::NoneLeft => 1,
            Try::Served => {
                lock(&self.failures).remove(&(*community, *peer));
                2
            }
            Try::Failed(f) => {
                lock(&self.failures)
                    .entry((*community, *peer))
                    .or_default()
                    .push(f);
                match f {
                    TryFailure::ConnectTimeout => 3,
                    TryFailure::ConnectError => 4,
                    TryFailure::RequestFailed => 5,
                    TryFailure::Unserved => 6,
                    TryFailure::Busy => 8,
                }
            }
        };
        bump(&self.tries[i]);
    }

    /// `peer`'s last try failed and it was excluded.
    pub(crate) fn excluded(&self, community: &CommunityId, peer: &EndpointId, at_ms: i64) {
        bump(&self.tries[7]);
        let failures = lock(&self.failures)
            .remove(&(*community, *peer))
            .unwrap_or_default();
        lock(&self.exclusions).push(Exclusion {
            community: *community,
            peer: *peer,
            at_ms,
            failures,
        });
    }

    /// `peer`'s tries ran out with a busy one among them: dropped, not
    /// excluded (ADR 0047 §4.2, busy peers).
    pub(crate) fn dropped(&self, community: &CommunityId, peer: &EndpointId) {
        bump(&self.busy[18]);
        lock(&self.failures).remove(&(*community, *peer));
    }

    /// A busy answer to what `path` asked, and the wait it began.
    pub(crate) fn busy(&self, path: BusyPath, wait: crate::busy::Wait) {
        bump(&self.busy[path as usize]);
        match wait {
            crate::busy::Wait::First => bump(&self.busy[6]),
            crate::busy::Wait::Longer { most } => {
                bump(&self.busy[7]);
                if most {
                    bump(&self.busy[8]);
                }
            }
            crate::busy::Wait::During => bump(&self.busy[22]),
        }
    }

    /// A wait for a busy peer ended early by an answer that wasn't busy.
    pub(crate) fn busy_wait_ended(&self) {
        bump(&self.busy[9]);
    }

    /// An ask by `path` passed over as its peer was waited for.
    pub(crate) fn busy_skipped(&self, path: BusyPath) {
        bump(&self.busy[10 + path as usize]);
    }

    /// A file picked to fetch by ordinary distribution, for `why`.
    pub(crate) fn distribution_picked(&self, why: Why) {
        bump(&self.distribution[cause(why)]);
    }

    /// A file picked by ordinary distribution came from another node:
    /// `bytes` of it, for `why`.
    pub(crate) fn distribution_done(&self, why: Why, bytes: u64) {
        let i = cause(why);
        bump(&self.distribution[i + 1]);
        self.distribution[i + 2].fetch_add(bytes, Relaxed);
    }

    /// A first fill began.
    pub(crate) fn fill_begun(&self) {
        bump(&self.fills[0]);
    }

    /// A first fill's `have` about `files`, `held` of them said held if it
    /// was answered.
    pub(crate) fn fill_asked(&self, files: usize, held: Option<usize>) {
        bump(&self.fills[1]);
        self.fills[3].fetch_add(files as u64, Relaxed);
        if let Some(held) = held {
            bump(&self.fills[2]);
            self.fills[4].fetch_add(held as u64, Relaxed);
        }
    }

    /// A first fill ended, `why`, knowing `seen`, after `online_ms` of the
    /// node's online time.
    pub(crate) fn fill_ended(&self, why: FillEnd, seen: &Coverage, online_ms: i64) {
        bump(
            &self.fills[match why {
                FillEnd::Full => 5,
                FillEnd::Covered => 6,
                FillEnd::Deadline => 7,
            }],
        );
        for (i, n) in [
            (8, seen.known),
            (9, seen.held_by_none),
            (10, seen.held_by_one),
            (11, seen.unknown),
        ] {
            self.fills[i].fetch_add(n as u64, Relaxed);
        }
        self.fills[12].fetch_add(online_ms.max(0) as u64, Relaxed);
    }

    /// A `profiles` question asked about `authors`.
    pub(crate) fn profiles_asked(&self, authors: usize) {
        bump(&self.profiles[0]);
        self.profiles[3].fetch_add(authors as u64, Relaxed);
    }

    /// A `profiles` question answered with `received` profiles, or not.
    pub(crate) fn profiles_answered(&self, received: Option<usize>) {
        match received {
            Some(n) => {
                bump(&self.profiles[1]);
                self.profiles[4].fetch_add(n as u64, Relaxed);
            }
            None => bump(&self.profiles[2]),
        }
    }

    /// What became of one profile received.
    pub(crate) fn profile_taken(&self, t: ProfileTaken) {
        bump(
            &self.profiles[match t {
                ProfileTaken::Taken => 5,
                ProfileTaken::NotNewer => 6,
                ProfileTaken::Refused => 7,
            }],
        );
    }

    /// A `profiles` question answered with `given` profiles, or, if it
    /// didn't come from a bound community media endpoint, with none.
    pub(crate) fn profiles_served(&self, given: Option<usize>) {
        match given {
            Some(n) => {
                bump(&self.profiles[8]);
                self.profiles[9].fetch_add(n as u64, Relaxed);
            }
            None => bump(&self.profiles[10]),
        }
    }

    /// An author's node couldn't be reached where their profile said.
    pub(crate) fn author_stale(&self) {
        bump(&self.profiles[11]);
    }

    /// A copy of `bytes` let go at once for a wanted file's room.
    pub(crate) fn turned_over(&self, bytes: u64) {
        bump(&self.distribution[9]);
        self.distribution[10].fetch_add(bytes, Relaxed);
    }

    /// A wanted file passed over as no copy could go for it.
    pub(crate) fn no_room(&self) {
        bump(&self.distribution[11]);
    }

    /// `count` copies of `bytes` let go for a record's room.
    pub(crate) fn let_go_for_record(&self, count: u64, bytes: u64) {
        self.distribution[12].fetch_add(count, Relaxed);
        self.distribution[13].fetch_add(bytes, Relaxed);
    }

    /// An ordinary record passed over for room.
    pub(crate) fn record_passed_over(&self) {
        bump(&self.distribution[14]);
    }

    /// One of the owner's records refused for room.
    pub(crate) fn own_refused(&self) {
        bump(&self.distribution[15]);
    }

    /// A part a stopped fetch left, kept for the next try.
    pub(crate) fn part_kept(&self) {
        bump(&self.distribution[16]);
    }

    /// A part let go, of `bytes`.
    pub(crate) fn part_let_go(&self, bytes: u64) {
        bump(&self.distribution[17]);
        self.distribution[18].fetch_add(bytes, Relaxed);
    }

    /// A file not picked to fetch, as every peer that might send it was
    /// waited for.
    pub(crate) fn file_waiting(&self) {
        bump(&self.busy[16]);
    }

    /// A busy piece check of a copy confirmed then.
    pub(crate) fn confirmation_kept(&self) {
        bump(&self.busy[17]);
    }

    /// A stranger's connection closed as busy, all their places taken.
    pub(crate) fn refused_connection(&self) {
        bump(&self.busy[19]);
    }

    /// A community request answered busy.
    pub(crate) fn refused_request(&self) {
        bump(&self.busy[20]);
    }

    /// Strangers' connections held now, of `most` places: for the most at
    /// once, and the times all were taken.
    pub(crate) fn strangers_held(&self, n: usize, most: usize) {
        self.most_strangers.fetch_max(n as u64, Relaxed);
        if n >= most {
            bump(&self.busy[21]);
        }
    }

    pub(crate) fn place(&self, kind: PlaceKind, o: PlaceOutcome) {
        let p = &self.places[kind as usize];
        match o {
            PlaceOutcome::Attempt => bump(&p[0]),
            PlaceOutcome::Answered { records } => {
                bump(&p[1]);
                if records > 0 {
                    bump(&p[3]);
                    p[4].fetch_add(records as u64, Relaxed);
                }
            }
            PlaceOutcome::Failed => bump(&p[2]),
        }
    }

    pub(crate) fn fetch(&self, f: Fetch) {
        let i = match f {
            Fetch::Picked => 0,
            Fetch::AlreadyHeld => 1,
            Fetch::NoPeers => 2,
            Fetch::Started { sources } => {
                self.fetches[7].fetch_add(sources as u64, Relaxed);
                3
            }
            Fetch::Done(attempts) => {
                self.attempts(0, &attempts);
                4
            }
            Fetch::Failed(why, attempts) => {
                self.attempts(1, &attempts);
                bump(
                    &self.fetch_failures[match why {
                        DownloadFailure::Refused => 0,
                        DownloadFailure::NoSources => 1,
                        DownloadFailure::NoRoom => 2,
                        DownloadFailure::Busy => 3,
                        DownloadFailure::NoneSent => 4,
                        DownloadFailure::TimedOut => 5,
                        DownloadFailure::Oversized => 6,
                        DownloadFailure::Other => 7,
                    }],
                );
                5
            }
            Fetch::Stopped => 6,
        };
        bump(&self.fetches[i]);
    }

    fn attempts(&self, of: usize, attempts: &AttemptCounts) {
        for (counter, n) in self.fetch_attempts[of].iter().zip(attempts.0) {
            counter.fetch_add(n, Relaxed);
        }
    }

    /// A `have` ask of `peer` about `asked`, and its answer if it came.
    pub(crate) fn have<T: std::hash::Hash>(
        &self,
        peer: &EndpointId,
        asked: &[T],
        held: Option<&[T]>,
    ) {
        bump(&self.haves[0]);
        self.haves[3].fetch_add(asked.len() as u64, Relaxed);
        let Some(held) = held else {
            bump(&self.haves[2]);
            return;
        };
        bump(&self.haves[1]);
        self.haves[4].fetch_add(held.len() as u64, Relaxed);
        let hash = {
            use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
            BuildHasherDefault::<DefaultHasher>::default().hash_one((asked, held))
        };
        if lock(&self.last_have).insert(*peer, hash) == Some(hash) {
            bump(&self.haves[5]);
        }
    }

    /// Notes what was heard of `peer`'s copy of `blob` at `at_ms`.
    /// A claim keeps a confirmation still counted, as the node's table
    /// does; an unanswered check turns a confirmation back into a claim.
    pub(crate) fn heard(&self, peer: &EndpointId, blob: &BlobHash, what: Heard, at_ms: i64) {
        let confirmed_for = crate::db::community_copies::CONFIRMED_FOR_MS;
        let k = key(peer, blob);
        let mut e = lock(&self.evidence);
        let (at_ms, what) = match (e.get(&k), what) {
            (Some((t, Heard::Confirmed)), Heard::Claimed) if *t >= at_ms - confirmed_for => return,
            (Some((t, Heard::Confirmed)), Heard::Unanswered) => (*t, Heard::Claimed),
            (_, Heard::Unanswered) => return,
            _ => (at_ms, what),
        };
        if e.len() >= MAX_EVIDENCE && !e.contains_key(&k) {
            bump(&self.evidence_dropped);
            return;
        }
        e.insert(k, (at_ms, what));
    }

    /// What was known at `now` of `peer`'s copy of `blob`.
    pub(crate) fn known(&self, peer: &EndpointId, blob: &BlobHash, now: i64) -> SourceKnown {
        let confirmed_for = crate::db::community_copies::CONFIRMED_FOR_MS;
        match lock(&self.evidence).get(&key(peer, blob)) {
            None => SourceKnown::Unknown,
            Some((_, Heard::SaidNo)) => SourceKnown::SaidNo,
            Some((at, Heard::Confirmed)) if *at >= now - confirmed_for => SourceKnown::Confirmed,
            Some((at, Heard::Claimed)) if *at >= now - LATELY_MS => SourceKnown::ClaimedLately,
            Some(_) => SourceKnown::ClaimedEarlier,
        }
    }

    /// A fetch's attempts, each with what was known of its source, and
    /// the sources it was offered.
    pub(crate) fn fetch_sources(
        &self,
        done: bool,
        attempts: &[(SourceKnown, Outcome)],
        best: Option<SourceKnown>,
        offered: usize,
    ) {
        let of = usize::from(!done);
        for (k, o) in attempts {
            bump(&self.source_attempts[of][*k as usize][*o as usize]);
        }
        if done {
            return;
        }
        if let Some(best) = best {
            bump(&self.failed_best[best as usize]);
        }
        bump(
            &self.failed_by_sources[match offered {
                0 | 1 => 0,
                2..=3 => 1,
                4..=7 => 2,
                8..=15 => 3,
                _ => 4,
            }],
        );
    }

    /// A piece check of a community copy: `None` if it passed, otherwise
    /// what its failure says, and where it stopped.
    pub(crate) fn piece_check(
        &self,
        failure: Option<crate::store::PieceFailure>,
        at: Option<CheckFailedAt>,
    ) {
        use crate::store::PieceFailure as F;
        let i = match (failure, at) {
            (None, _) => 0,
            (Some(F::BadData), _) => 1,
            (Some(F::NotHeld), _) => 2,
            (Some(F::Busy), _) => 3,
            (
                Some(F::Unreachable),
                Some(CheckFailedAt {
                    stage,
                    timed_out: true,
                    ..
                }),
            ) => match stage {
                CheckStage::Connecting => 4,
                CheckStage::Asking => 5,
                CheckStage::Answering => 6,
            },
            (
                Some(F::Unreachable),
                Some(CheckFailedAt {
                    stage: CheckStage::Connecting,
                    ..
                }),
            ) => 7,
            (Some(F::Unreachable), _) => 8,
        };
        bump(&self.piece_checks[i]);
    }

    /// A file passed over when picking: no reachable peer ready may be a
    /// source of it.
    pub(crate) fn no_source(&self) {
        bump(&self.selection[0]);
    }

    /// `n` authors' nodes offered as a download's last sources.
    pub(crate) fn offered_authors(&self, n: usize) {
        self.selection[14].fetch_add(n as u64, Relaxed);
    }

    /// Named hosts offered as sources of a download (part E).
    pub(crate) fn offered_named(&self, n: usize) {
        self.selection[15].fetch_add(n as u64, Relaxed);
    }

    /// One more of `what` (part E's hosting notifications).
    pub(crate) fn hosting(&self, what: HostingCount, n: u64) {
        if n > 0 {
            self.hosting[what as usize].fetch_add(n, Relaxed);
        }
    }

    /// `n` more of `what` (holders' announcements).
    pub(crate) fn announce(&self, what: AnnounceCount, n: u64) {
        if n > 0 {
            self.announce[what as usize].fetch_add(n, Relaxed);
        }
    }

    /// `n` more of `what` (the author's help, part 5).
    pub(crate) fn assist(&self, what: AssistCount, n: u64) {
        if n > 0 {
            self.assist[what as usize].fetch_add(n, Relaxed);
        }
    }

    /// `n` more of `what` (the route community files are fetched by).
    pub(crate) fn route(&self, what: RouteCount, n: u64) {
        if n > 0 {
            self.route[what as usize].fetch_add(n, Relaxed);
        }
    }

    /// A lease for a community fetch that waited `waited` for a viewing
    /// endpoint to be free.
    pub(crate) fn lease_waited(&self, waited: Duration) {
        let ms = waited.as_millis() as u64;
        self.route(RouteCount::Waited, 1);
        self.route(RouteCount::WaitMs, ms);
        self.most_lease_wait_ms.fetch_max(ms, Relaxed);
    }

    /// `n` more of `what` (part F's failures).
    pub(crate) fn failures(&self, what: FailureCount, n: u64) {
        if n > 0 {
            self.part_f[what as usize].fetch_add(n, Relaxed);
        }
    }

    /// The asks of a fetch for `why` that didn't get the file, by how each
    /// ended (part F).
    pub(crate) fn failed_asks(&self, why: Why, outcomes: impl IntoIterator<Item = Outcome>) {
        let base = asks_of(why);
        for o in outcomes {
            let i = match o {
                Outcome::NotHosting => 0,
                Outcome::Unreachable => 1,
                Outcome::Busy => 2,
                Outcome::Failed => 3,
                _ => continue,
            };
            bump(&self.part_f[base + i]);
        }
    }

    /// A word against a source began a wait, the source's `strikes`th
    /// against the file, or came while it waited (`again`).
    pub(crate) fn wait_begun(&self, strikes: u32, again: bool) {
        use FailureCount as C;
        let what = match (again, strikes) {
            (true, _) => C::WaitsAgain,
            (false, 0 | 1) => C::WaitsFirst,
            (false, 2) => C::WaitsSecond,
            (false, _) => C::WaitsLongest,
        };
        bump(&self.part_f[what as usize]);
    }

    /// A failed file came at last, `waited_ms` after its first failure.
    pub(crate) fn recovered(&self, waited_ms: i64) {
        let ms = waited_ms.max(0) as u64;
        bump(&self.part_f[FailureCount::Recovered as usize]);
        self.part_f[FailureCount::RecoveredMs as usize].fetch_add(ms, Relaxed);
        self.part_f[FailureCount::RecoveredMostMs as usize].fetch_max(ms, Relaxed);
    }

    /// A download's sources, as ranked.
    pub(crate) fn selected(&self, r: &Ranked) {
        let n = |t: SourceTier| r.sources.iter().filter(|(_, x)| *x == t).count() as u64;
        let (confirmed, claimed, announced, explored) = (
            n(SourceTier::Confirmed),
            n(SourceTier::Claimed),
            n(SourceTier::Announced),
            n(SourceTier::Explored),
        );
        let known = confirmed + claimed + announced;
        bump(&self.selection[if known > 0 { 1 } else { 2 }]);
        self.selection[3].fetch_add(confirmed, Relaxed);
        self.selection[4].fetch_add(claimed, Relaxed);
        self.selection[5].fetch_add(explored, Relaxed);
        self.selection[6].fetch_add(r.avoided as u64, Relaxed);
        self.selection[7].fetch_add(r.unexplored as u64, Relaxed);
        self.selection[16].fetch_add(announced, Relaxed);
        bump(&self.eligible[known.min(3) as usize]);
        bump(
            &self.eligible[match r.sources.len() + r.unexplored {
                0..=1 => 4,
                2..=3 => 5,
                4..=7 => 6,
                8..=15 => 7,
                _ => 8,
            }],
        );
    }

    /// An introduction sent, and how it was answered.
    pub(crate) fn introduction_sent(&self, a: Answer) {
        bump(&self.intros_sent[0]);
        bump(
            &self.intros_sent[match a {
                Answer::Accepted => 1,
                Answer::Known => 2,
                Answer::Deferred => 3,
                Answer::Unanswered => 4,
                Answer::Unsaid => 5,
            }],
        );
    }

    /// An introduction not sent, and why.
    pub(crate) fn introduction_skipped(&self, due: Due) {
        match due {
            Due::Yes => {}
            Due::NotNeeded => bump(&self.intros_sent[6]),
            Due::Acknowledged => bump(&self.intros_sent[7]),
            Due::NotYet => bump(&self.intros_sent[8]),
        }
    }

    /// The node stopped introducing itself, or started again.
    pub(crate) fn introductions_changed(&self, c: Change) {
        bump(
            &self.intros_sent[match c {
                Change::Stopped => 9,
                Change::Resumed => 10,
            }],
        );
    }

    /// A round's look for claims to check: `files_due` files with a claim
    /// due a check, `at_two` of them with their 2 had today, and whether
    /// the node's 600 were spent, which leaves every one of them out.
    pub(crate) fn allowance_round(&self, files_due: u64, at_two: u64, node_spent: bool) {
        bump(&self.allowance[0]);
        self.allowance[2].fetch_add(files_due, Relaxed);
        if node_spent {
            bump(&self.allowance[1]);
            self.allowance[3].fetch_add(files_due, Relaxed);
        } else {
            self.allowance[4].fetch_add(at_two, Relaxed);
        }
    }

    /// A chosen check taken from the allowance, or refused as the node's
    /// or the file's was spent.
    pub(crate) fn allowance_take(&self, refused: Option<Spent>) {
        bump(
            &self.allowance[match refused {
                None => 5,
                Some(Spent::Node) => 6,
                Some(Spent::File) => 7,
            }],
        );
    }

    /// A download's attempts, each by the tier of its source.
    pub(crate) fn selection_attempts(&self, attempts: &[(SourceTier, Outcome)]) {
        for (t, o) in attempts {
            bump(&self.selection_attempts[*t as usize][*o as usize]);
        }
    }

    /// `n` words against copies, or their ends.
    /// `n` more of `what` (ADR 0051's variants).
    pub(crate) fn scarcity(&self, what: ScarcityCount, n: u64) {
        if n > 0 {
            self.scarcity[what as usize].fetch_add(n, Relaxed);
        }
    }

    pub(crate) fn noted(&self, what: Noted, n: u64) {
        if n > 0 {
            self.selection[8 + what as usize].fetch_add(n, Relaxed);
        }
    }

    /// A whole file fetched, and who sent it.
    pub(crate) fn served(&self, s: ServedFetch) {
        let mut v = lock(&self.served);
        if v.len() < MAX_SERVED_KEPT {
            v.push(s);
        }
    }

    pub(crate) fn take_served(&self) -> Vec<ServedFetch> {
        std::mem::take(&mut *lock(&self.served))
    }

    pub(crate) fn conn(&self, kind: ConnKind, c: Connected) {
        let a = &self.conns[kind as usize].0;
        bump(&a[0]);
        match c {
            Connected::Done(took) => {
                bump(&a[1]);
                let ms = took.as_millis() as u64;
                bump(
                    &a[match ms {
                        0..10 => 4,
                        10..100 => 5,
                        100..1000 => 6,
                        _ => 7,
                    }],
                );
                a[8].fetch_add(ms, Relaxed);
                a[9].fetch_max(ms, Relaxed);
            }
            Connected::TimedOut => bump(&a[2]),
            Connected::Errored => bump(&a[3]),
        }
    }

    pub(crate) fn work(&self, event: WorkEvent, n: u64) {
        self.work[event as usize].fetch_add(n, Relaxed);
    }

    pub(crate) fn phase(&self, kind: PhaseKind, took: Duration) {
        let p = &self.phases[kind as usize];
        let us = took.as_micros() as u64;
        bump(&p.count);
        p.micros.fetch_add(us, Relaxed);
        p.max_micros.fetch_max(us, Relaxed);
    }

    pub(crate) fn take_exclusions(&self) -> Vec<Exclusion> {
        std::mem::take(&mut *lock(&self.exclusions))
    }

    pub(crate) fn now(&self) -> CommunityDiag {
        let a = load(&self.asks);
        let t = load(&self.tries);
        let place = |k: usize| {
            let p = load(&self.places[k]);
            Place {
                attempts: p[0],
                answered: p[1],
                failed: p[2],
                served: p[3],
                records: p[4],
            }
        };
        let f = load(&self.fetches);
        let ff = load(&self.fetch_failures);
        let by_outcome = |of: usize| outcomes(&load(&self.fetch_attempts[of]));
        let h = load(&self.haves);
        let w = load(&self.work);
        let conn = |k: usize| {
            let c = load(&self.conns[k].0);
            Conns {
                attempts: c[0],
                done: c[1],
                timed_out: c[2],
                errored: c[3],
                under_10ms: c[4],
                under_100ms: c[5],
                under_1s: c[6],
                over_1s: c[7],
                connect_ms: c[8],
                max_connect_ms: c[9],
            }
        };
        let phase = |k: usize| {
            let p = &self.phases[k];
            Phase {
                count: p.count.load(Relaxed),
                micros: p.micros.load(Relaxed),
                max_micros: p.max_micros.load(Relaxed),
            }
        };
        CommunityDiag {
            introductions: self.introductions.now(),
            referrals: self.referrals.now(),
            asks: Asks {
                asked: a[0],
                answered: a[1],
                empty: a[2],
                failed: a[3],
                referrals: a[4],
                retries: a[5],
                retries_referred: a[6],
                spent: a[7],
                no_allowance: a[8],
                by_retry: *lock(&self.by_retry),
            },
            tries: Tries {
                attempted: t[0],
                none_left: t[1],
                served: t[2],
                connect_timeout: t[3],
                connect_error: t[4],
                request_failed: t[5],
                unserved: t[6],
                excluded: t[7],
                busy: t[8],
            },
            places: Places {
                partner: place(0),
                unworked: place(1),
                potential: place(2),
                fallback: place(3),
            },
            fetches: Fetches {
                picked: f[0],
                already_held: f[1],
                no_peers: f[2],
                started: f[3],
                done: f[4],
                failed: f[5],
                stopped: f[6],
                sources: f[7],
            },
            fetch_failures: FetchFailures {
                refused: ff[0],
                no_sources: ff[1],
                no_room: ff[2],
                busy: ff[3],
                none_sent: ff[4],
                timed_out: ff[5],
                oversized: ff[6],
                other: ff[7],
            },
            fetch_attempts: FetchAttempts {
                of_done: by_outcome(0),
                of_failed: by_outcome(1),
            },
            fetch_sources: {
                let by = |of: usize, k: usize| outcomes(&load(&self.source_attempts[of][k]));
                let by_source = |of: usize| BySource {
                    confirmed: by(of, 0),
                    claimed_lately: by(of, 1),
                    claimed_earlier: by(of, 2),
                    said_no: by(of, 3),
                    unknown: by(of, 4),
                };
                let b = load(&self.failed_best);
                let n = load(&self.failed_by_sources);
                FetchSources {
                    of_done: by_source(0),
                    of_failed: by_source(1),
                    failed_best: ByBest {
                        confirmed: b[0],
                        claimed_lately: b[1],
                        claimed_earlier: b[2],
                        said_no: b[3],
                        unknown: b[4],
                    },
                    failed_by_sources: BySources {
                        one: n[0],
                        two_or_three: n[1],
                        four_to_seven: n[2],
                        eight_to_fifteen: n[3],
                        more: n[4],
                    },
                    evidence_dropped: self.evidence_dropped.load(Relaxed),
                }
            },
            piece_checks: {
                let c = load(&self.piece_checks);
                PieceChecks {
                    passed: c[0],
                    bad_data: c[1],
                    not_held: c[2],
                    busy: c[3],
                    timed_out_connecting: c[4],
                    timed_out_asking: c[5],
                    timed_out_answering: c[6],
                    failed_connecting: c[7],
                    failed_later: c[8],
                }
            },
            selection: {
                let c = load(&self.selection);
                let by = |t: usize| outcomes(&load(&self.selection_attempts[t]));
                Selection {
                    no_source: c[0],
                    with_known: c[1],
                    exploring: c[2],
                    offered_confirmed: c[3],
                    offered_claimed: c[4],
                    offered_explored: c[5],
                    avoided: c[6],
                    unexplored: c[7],
                    confirmed: by(0),
                    claimed: by(1),
                    explored: by(2),
                    no_have: c[8],
                    no_check: c[9],
                    no_fetch: c[10],
                    unreachable_check: c[11],
                    unreachable_fetch: c[12],
                    superseded: c[13],
                    offered_author: c[14],
                    author: by(3),
                    offered_named: c[15],
                    named: by(4),
                    offered_announced: c[16],
                    announced: by(5),
                }
            },
            haves: Haves {
                asked: h[0],
                answered: h[1],
                failed: h[2],
                files_asked: h[3],
                files_held: h[4],
                repeats: h[5],
            },
            work: Work {
                asked: w[0],
                answered: w[1],
                failed: w[2],
                refused: w[3],
                kept: w[4],
                credited: w[5],
                conflicts: w[6],
                declined: w[7],
                stopped: w[8],
                expired: w[9],
                cut_short: w[10],
            },
            conns: ConnsByKind {
                pull: conn(0),
                have: conn(1),
                referral: conn(2),
                profile: conn(3),
                hosting: conn(4),
                announce: conn(5),
            },
            phases: Phases {
                expire: phase(0),
                fit_room: phase(1),
                forget_quiet: phase(2),
                pull_places: phase(3),
                survey_copies: phase(4),
                standing: phase(5),
                owner: phase(6),
                fetch_files: phase(7),
                releases: phase(8),
                round: phase(9),
                workers: phase(10),
            },
            busy: {
                let b = load(&self.busy);
                Busy {
                    pull: b[0],
                    tried: b[1],
                    have: b[2],
                    referral: b[3],
                    check: b[4],
                    fetch: b[5],
                    waits_first: b[6],
                    waits_longer: b[7],
                    waits_most: b[8],
                    waits_ended: b[9],
                    skipped_pull: b[10],
                    skipped_try: b[11],
                    skipped_have: b[12],
                    skipped_referral: b[13],
                    skipped_check: b[14],
                    skipped_source: b[15],
                    files_waiting: b[16],
                    confirmations_kept: b[17],
                    dropped: b[18],
                    refused_connections: b[19],
                    refused_requests: b[20],
                    times_full: b[21],
                    during_wait: b[22],
                    most_strangers: self.most_strangers.load(Relaxed),
                }
            },
            intros_sent: {
                let i = load(&self.intros_sent);
                IntroductionsSent {
                    sent: i[0],
                    accepted: i[1],
                    known: i[2],
                    deferred: i[3],
                    unanswered: i[4],
                    unsaid: i[5],
                    not_needed: i[6],
                    acknowledged: i[7],
                    not_yet: i[8],
                    stopped: i[9],
                    resumed: i[10],
                }
            },
            allowance: {
                let a = load(&self.allowance);
                CheckAllowance {
                    rounds: a[0],
                    rounds_node_spent: a[1],
                    files_due: a[2],
                    left_node: a[3],
                    left_file: a[4],
                    taken: a[5],
                    refused_node: a[6],
                    refused_file: a[7],
                }
            },
            eligible: {
                let e = load(&self.eligible);
                Eligible {
                    known_0: e[0],
                    known_1: e[1],
                    known_2: e[2],
                    known_3: e[3],
                    all_1: e[4],
                    all_2: e[5],
                    all_4: e[6],
                    all_8: e[7],
                    all_16: e[8],
                }
            },
            scarcity: {
                let c = load(&self.scarcity);
                ScarcityCounts {
                    enough: c[0],
                    investigate: c[1],
                    to_copy: c[2],
                    unknown: c[3],
                    eligible: c[4],
                    eligible_no_holder: c[5],
                    aged: c[6],
                    early: c[7],
                    deferrals_begun: c[8],
                    eligible_to_copy: c[9],
                    eligible_waited: c[10],
                    closed_confirmed: c[11],
                    closed_held: c[12],
                    closed_gone: c[13],
                    checks_investigate: c[14],
                    checks_expiring: c[15],
                    checks_other: c[16],
                    not_hosting: c[17],
                    not_hosting_fresh: c[18],
                    partial: c[19],
                    unreachable_kept: c[20],
                }
            },
            distribution: {
                let d = load(&self.distribution);
                Distribution {
                    new_picked: d[0],
                    new_done: d[1],
                    new_bytes: d[2],
                    opened_picked: d[3],
                    opened_done: d[4],
                    opened_bytes: d[5],
                    fill_picked: d[6],
                    fill_done: d[7],
                    fill_bytes: d[8],
                    turned_over: d[9],
                    turned_over_bytes: d[10],
                    no_room: d[11],
                    for_records: d[12],
                    for_records_bytes: d[13],
                    records_passed_over: d[14],
                    own_refused: d[15],
                    parts_kept: d[16],
                    parts_let_go: d[17],
                    parts_let_go_bytes: d[18],
                }
            },
            fills: {
                let f = load(&self.fills);
                Fills {
                    begun: f[0],
                    asked: f[1],
                    answered: f[2],
                    files_asked: f[3],
                    files_held: f[4],
                    ended_full: f[5],
                    ended_covered: f[6],
                    ended_deadline: f[7],
                    known: f[8],
                    held_by_none: f[9],
                    held_by_one: f[10],
                    unknown: f[11],
                    online_ms: f[12],
                }
            },
            profiles: {
                let p = load(&self.profiles);
                Profiles {
                    asked: p[0],
                    answered: p[1],
                    failed: p[2],
                    authors_asked: p[3],
                    received: p[4],
                    taken: p[5],
                    not_newer: p[6],
                    refused: p[7],
                    served_asks: p[8],
                    served: p[9],
                    unbound: p[10],
                    stale: p[11],
                }
            },
            failures: {
                let f = load(&self.part_f);
                let asks = |why: Why| {
                    let i = asks_of(why);
                    AskOutcomes {
                        not_held: f[i],
                        unreachable: f[i + 1],
                        busy: f[i + 2],
                        failed: f[i + 3],
                    }
                };
                let n = |c: FailureCount| f[c as usize];
                use FailureCount as C;
                Failures {
                    new: asks(Why::New),
                    opened: asks(Why::Opened),
                    fill: asks(Why::Fill),
                    waits_first: n(C::WaitsFirst),
                    waits_second: n(C::WaitsSecond),
                    waits_longest: n(C::WaitsLongest),
                    waits_again: n(C::WaitsAgain),
                    ended_claim: n(C::EndedClaim),
                    ended_confirmed: n(C::EndedConfirmed),
                    ended_named: n(C::EndedNamed),
                    ended_author_back: n(C::EndedAuthorBack),
                    files_failed: n(C::FilesFailed),
                    files_failed_again: n(C::FilesFailedAgain),
                    lifted_claim: n(C::LiftedClaim),
                    lifted_named: n(C::LiftedNamed),
                    recovered: n(C::Recovered),
                    recovered_ms: n(C::RecoveredMs),
                    recovered_most_ms: n(C::RecoveredMostMs),
                    rounds_waiting: n(C::RoundsWaiting),
                    guard_rounds: n(C::GuardRounds),
                    guard_picks: n(C::GuardPicks),
                    guard_none: n(C::GuardNone),
                    failed_picked: n(C::FailedPicked),
                    cycles_cut: n(C::CyclesCut),
                    file_waits_begun: n(C::FileWaitsBegun),
                    files_waiting: n(C::FilesWaiting),
                    evidence: n(C::Evidence),
                    file_waits_ended: n(C::FileWaitsEnded),
                    short_waits: n(C::ShortWaits),
                    waited_for_busy: n(C::WaitedForBusy),
                }
            },
            hosting: {
                let h = load(&self.hosting);
                let n = |c: HostingCount| h[c as usize];
                use HostingCount as C;
                Hosting {
                    queued: n(C::Queued),
                    queue_full: n(C::QueueFull),
                    sent: n(C::Sent),
                    answered: n(C::Answered),
                    kept: n(C::Kept),
                    retried: n(C::Retried),
                    not_held: n(C::NotHeld),
                    no_profile: n(C::NoProfile),
                    out_of_tries: n(C::OutOfTries),
                    profile_waits: n(C::ProfileWaits),
                    received: n(C::Received),
                    unbound: n(C::Unbound),
                    not_own: n(C::NotOwn),
                    announcers_new: n(C::AnnouncersNew),
                    announcers_renewed: n(C::AnnouncersRenewed),
                    checks_passed: n(C::ChecksPassed),
                    checks_failed: n(C::ChecksFailed),
                    checks_deferred: n(C::ChecksDeferred),
                    expired: n(C::Expired),
                    expired_unchecked: n(C::ExpiredUnchecked),
                    who_hosts_served: n(C::WhoHostsServed),
                    names_given: n(C::NamesGiven),
                    who_hosts_refused: n(C::WhoHostsRefused),
                    names_held_back: n(C::NamesHeldBack),
                    who_hosts_due: n(C::WhoHostsDue),
                    who_hosts_asked: n(C::WhoHostsAsked),
                    who_hosts_answered: n(C::WhoHostsAnswered),
                    who_hosts_failed: n(C::WhoHostsFailed),
                    names_received: n(C::NamesReceived),
                }
            },
            announcements: {
                let a = load(&self.announce);
                let n = |c: AnnounceCount| a[c as usize];
                use AnnounceCount as C;
                Announcements {
                    queued: n(C::Queued),
                    queued_author: n(C::QueuedAuthor),
                    queue_full: n(C::QueueFull),
                    files_announced: n(C::FilesAnnounced),
                    messages: n(C::Messages),
                    messages_failed: n(C::MessagesFailed),
                    files_named: n(C::FilesNamed),
                    no_peer: n(C::NoPeer),
                    received: n(C::Received),
                    files_received: n(C::FilesReceived),
                    unbound: n(C::Unbound),
                    not_subscribed: n(C::NotSubscribed),
                    unknown_sender: n(C::UnknownSender),
                    sender_limit: n(C::SenderLimit),
                    community_limit: n(C::CommunityLimit),
                    node_limit: n(C::NodeLimit),
                    taken: n(C::Taken),
                    renewed: n(C::Renewed),
                    already_held: n(C::AlreadyHeld),
                    sources_full: n(C::SourcesFull),
                    not_wanted: n(C::NotWanted),
                    unseen: n(C::Unseen),
                    unseen_full: n(C::UnseenFull),
                    unseen_matched: n(C::UnseenMatched),
                    unseen_expired: n(C::UnseenExpired),
                    pulls_forward: n(C::PullsForward),
                    pulls_forward_refused: n(C::PullsForwardRefused),
                    pulls_forward_answered: n(C::PullsForwardAnswered),
                    pulls_forward_failed: n(C::PullsForwardFailed),
                    busy_waits_ended: n(C::BusyWaitsEnded),
                    busy_wait_ends_spent: n(C::BusyWaitEndsSpent),
                    unheld_ended: n(C::UnheldEnded),
                    recovery_questions: n(C::RecoveryQuestions),
                    recovery_failed: n(C::RecoveryFailed),
                    recovery_files_asked: n(C::RecoveryFilesAsked),
                    recovery_held: n(C::RecoveryHeld),
                    recovery_not_held: n(C::RecoveryNotHeld),
                    recovery_unasked: n(C::RecoveryUnasked),
                    recovery_early: n(C::RecoveryEarly),
                    recovery_early_files: n(C::RecoveryEarlyFiles),
                    recovery_early_held: n(C::RecoveryEarlyHeld),
                    opened_questions: n(C::OpenedQuestions),
                    opened_failed: n(C::OpenedFailed),
                    opened_files_asked: n(C::OpenedFilesAsked),
                    opened_held: n(C::OpenedHeld),
                    opened_not_held: n(C::OpenedNotHeld),
                    opened_unasked: n(C::OpenedUnasked),
                    notes_kept: n(C::NotesKept),
                    notes_dropped: n(C::NotesDropped),
                    noted_first: n(C::NotedFirst),
                }
            },
            assist: {
                let a = load(&self.assist);
                let n = |c: AssistCount| a[c as usize];
                use AssistCount as C;
                Assist {
                    checks_first: n(C::ChecksFirst),
                    checks_more: n(C::ChecksMore),
                    checks_rest: n(C::ChecksRest),
                    served: n(C::Served),
                    none_checked: n(C::NoneChecked),
                    named: n(C::Named),
                    named_another: n(C::NamedAnother),
                    none_left: n(C::NoneLeft),
                    record_full: n(C::RecordFull),
                    asked: n(C::Asked),
                    answered: n(C::Answered),
                    answered_empty: n(C::AnsweredEmpty),
                    names_received: n(C::NamesReceived),
                    failed: n(C::Failed),
                    day_used: n(C::DayUsed),
                    same_round: n(C::SameRound),
                    round_full: n(C::RoundFull),
                    waits_recovery: n(C::WaitsRecovery),
                    prompt_notes: n(C::PromptNotes),
                }
            },
            route: {
                let a = load(&self.route);
                let n = |c: RouteCount| a[c as usize];
                use RouteCount as C;
                FetchRoute {
                    asked: n(C::Asked),
                    leased_automatic: n(C::LeasedAutomatic),
                    leased_opened: n(C::LeasedOpened),
                    failed: n(C::Failed),
                    waited: n(C::Waited),
                    wait_ms: n(C::WaitMs),
                    most_wait_ms: self.most_lease_wait_ms.load(Relaxed),
                    // The node fills it in (`Node::community_diag`).
                    endpoints_made: 0,
                }
            },
        }
    }
}

/// Counts in `Outcome`'s order, by name.
fn outcomes(a: &[u64; Outcome::COUNT]) -> AttemptsByOutcome {
    let n = |o: Outcome| a[o as usize];
    AttemptsByOutcome {
        completed: n(Outcome::Completed),
        busy: n(Outcome::Busy),
        not_hosting: n(Outcome::NotHosting),
        bad_data: n(Outcome::BadData),
        unreachable: n(Outcome::Unreachable),
        failed: n(Outcome::Failed),
        handed_on: n(Outcome::HandedOn),
        stopped: n(Outcome::Stopped),
        no_room: n(Outcome::NoRoom),
        not_tried: n(Outcome::NotTried),
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Sums, for adding nodes together, and differences, for what happened
/// between two copies. Maxima are kept as the larger of the two either
/// way: a node's max since it started.
pub trait Tally: Copy {
    fn combine(&self, other: &Self, sub: bool) -> Self;
}

macro_rules! tally {
    ($t:ty { $($f:ident),* } max { $($m:ident),* }) => {
        impl Tally for $t {
            fn combine(&self, o: &Self, sub: bool) -> Self {
                Self {
                    $($f: if sub { self.$f.saturating_sub(o.$f) } else { self.$f + o.$f },)*
                    $($m: self.$m.max(o.$m),)*
                }
            }
        }
    };
}

tally!(ByReferral { taken, known, excluded, too_many, full, not_subscribed } max {});
impl Tally for Asks {
    fn combine(&self, o: &Self, sub: bool) -> Self {
        let n = |a: u64, b: u64| if sub { a.saturating_sub(b) } else { a + b };
        let each = |a: [u64; 6], b: [u64; 6]| std::array::from_fn(|i| n(a[i], b[i]));
        let (r, q) = (&self.by_retry, &o.by_retry);
        Self {
            asked: n(self.asked, o.asked),
            answered: n(self.answered, o.answered),
            empty: n(self.empty, o.empty),
            failed: n(self.failed, o.failed),
            referrals: n(self.referrals, o.referrals),
            retries: n(self.retries, o.retries),
            retries_referred: n(self.retries_referred, o.retries_referred),
            spent: n(self.spent, o.spent),
            no_allowance: n(self.no_allowance, o.no_allowance),
            by_retry: ByRetry {
                asked: each(r.asked, q.asked),
                referred: each(r.referred, q.referred),
                waited: std::array::from_fn(|i| n(r.waited[i], q.waited[i])),
                waited_ms: n(r.waited_ms, q.waited_ms),
                retries_new: n(r.retries_new, q.retries_new),
                no_allowance_new: n(r.no_allowance_new, q.no_allowance_new),
            },
        }
    }
}
tally!(Tries { attempted, none_left, served, connect_timeout, connect_error, request_failed, unserved, excluded, busy } max {});
tally!(Busy { pull, tried, have, referral, check, fetch, waits_first, waits_longer, waits_most, waits_ended, during_wait, skipped_pull, skipped_try, skipped_have, skipped_referral, skipped_check, skipped_source, files_waiting, confirmations_kept, dropped, refused_connections, refused_requests, times_full } max { most_strangers });
tally!(Place { attempts, answered, failed, served, records } max {});
tally!(Fetches { picked, already_held, no_peers, started, done, failed, stopped, sources } max {});
tally!(FetchFailures { refused, no_sources, no_room, busy, none_sent, timed_out, oversized, other } max {});
tally!(AttemptsByOutcome { completed, busy, not_hosting, bad_data, unreachable, failed, handed_on, stopped, no_room, not_tried } max {});
tally!(Haves { asked, answered, failed, files_asked, files_held, repeats } max {});
tally!(Work { asked, answered, failed, refused, kept, credited, conflicts, declined, stopped, expired, cut_short } max {});
tally!(Conns { attempts, done, timed_out, errored, under_10ms, under_100ms, under_1s, over_1s, connect_ms } max { max_connect_ms });
tally!(Phase { count, micros } max { max_micros });
tally!(ByBest { confirmed, claimed_lately, claimed_earlier, said_no, unknown } max {});
tally!(BySources { one, two_or_three, four_to_seven, eight_to_fifteen, more } max {});
tally!(PieceChecks { passed, bad_data, not_held, busy, timed_out_connecting, timed_out_asking, timed_out_answering, failed_connecting, failed_later } max {});
tally!(IntroductionsSent { sent, accepted, known, deferred, unanswered, unsaid, not_needed, acknowledged, not_yet, stopped, resumed } max {});
tally!(CheckAllowance { rounds, rounds_node_spent, files_due, left_node, left_file, taken, refused_node, refused_file } max {});
tally!(Eligible { known_0, known_1, known_2, known_3, all_1, all_2, all_4, all_8, all_16 } max {});
tally!(Distribution { new_picked, new_done, new_bytes, opened_picked, opened_done, opened_bytes, fill_picked, fill_done, fill_bytes, turned_over, turned_over_bytes, no_room, for_records, for_records_bytes, records_passed_over, own_refused, parts_kept, parts_let_go, parts_let_go_bytes } max {});
tally!(Fills { begun, asked, answered, files_asked, files_held, ended_full, ended_covered, ended_deadline, known, held_by_none, held_by_one, unknown, online_ms } max {});
tally!(Profiles { asked, answered, failed, authors_asked, received, taken, not_newer, refused, served_asks, served, unbound, stale } max {});
tally!(Hosting { queued, queue_full, sent, answered, kept, retried, not_held, no_profile, out_of_tries, profile_waits, received, unbound, not_own, announcers_new, announcers_renewed, checks_passed, checks_failed, checks_deferred, expired, expired_unchecked, who_hosts_served, names_given, who_hosts_refused, names_held_back, who_hosts_due, who_hosts_asked, who_hosts_answered, who_hosts_failed, names_received } max {});
tally!(AskOutcomes { not_held, unreachable, busy, failed } max {});
tally!(Announcements { queued, queued_author, queue_full, files_announced, messages, messages_failed, files_named, no_peer, received, files_received, unbound, not_subscribed, unknown_sender, sender_limit, community_limit, node_limit, taken, renewed, already_held, sources_full, not_wanted, unseen, unseen_full, unseen_matched, unseen_expired, pulls_forward, pulls_forward_refused, pulls_forward_answered, pulls_forward_failed, busy_waits_ended, busy_wait_ends_spent, unheld_ended, recovery_questions, recovery_failed, recovery_files_asked, recovery_held, recovery_not_held, recovery_unasked, recovery_early, recovery_early_files, recovery_early_held, opened_questions, opened_failed, opened_files_asked, opened_held, opened_not_held, opened_unasked, notes_kept, notes_dropped, noted_first } max {});
tally!(FetchRoute { asked, leased_automatic, leased_opened, failed, waited, wait_ms, endpoints_made } max { most_wait_ms });
tally!(Assist { checks_first, checks_more, checks_rest, served, none_checked, named, named_another, none_left, record_full, asked, answered, answered_empty, names_received, failed, day_used, same_round, round_full, waits_recovery, prompt_notes } max {});
impl Tally for Failures {
    fn combine(&self, o: &Self, sub: bool) -> Self {
        let n = |a: u64, b: u64| if sub { a.saturating_sub(b) } else { a + b };
        Self {
            new: self.new.combine(&o.new, sub),
            opened: self.opened.combine(&o.opened, sub),
            fill: self.fill.combine(&o.fill, sub),
            waits_first: n(self.waits_first, o.waits_first),
            waits_second: n(self.waits_second, o.waits_second),
            waits_longest: n(self.waits_longest, o.waits_longest),
            waits_again: n(self.waits_again, o.waits_again),
            ended_claim: n(self.ended_claim, o.ended_claim),
            ended_confirmed: n(self.ended_confirmed, o.ended_confirmed),
            ended_named: n(self.ended_named, o.ended_named),
            ended_author_back: n(self.ended_author_back, o.ended_author_back),
            files_failed: n(self.files_failed, o.files_failed),
            files_failed_again: n(self.files_failed_again, o.files_failed_again),
            lifted_claim: n(self.lifted_claim, o.lifted_claim),
            lifted_named: n(self.lifted_named, o.lifted_named),
            recovered: n(self.recovered, o.recovered),
            recovered_ms: n(self.recovered_ms, o.recovered_ms),
            recovered_most_ms: self.recovered_most_ms.max(o.recovered_most_ms),
            rounds_waiting: n(self.rounds_waiting, o.rounds_waiting),
            guard_rounds: n(self.guard_rounds, o.guard_rounds),
            guard_picks: n(self.guard_picks, o.guard_picks),
            guard_none: n(self.guard_none, o.guard_none),
            failed_picked: n(self.failed_picked, o.failed_picked),
            cycles_cut: n(self.cycles_cut, o.cycles_cut),
            file_waits_begun: n(self.file_waits_begun, o.file_waits_begun),
            files_waiting: n(self.files_waiting, o.files_waiting),
            evidence: n(self.evidence, o.evidence),
            file_waits_ended: n(self.file_waits_ended, o.file_waits_ended),
            short_waits: n(self.short_waits, o.short_waits),
            waited_for_busy: n(self.waited_for_busy, o.waited_for_busy),
        }
    }
}
tally!(ScarcityCounts { enough, investigate, to_copy, unknown, eligible, eligible_no_holder, aged, early, deferrals_begun, eligible_to_copy, eligible_waited, closed_confirmed, closed_held, closed_gone, checks_investigate, checks_expiring, checks_other, not_hosting, not_hosting_fresh, partial, unreachable_kept } max {});

macro_rules! tally_of {
    ($t:ty { $($f:ident),* }) => {
        impl Tally for $t {
            fn combine(&self, o: &Self, sub: bool) -> Self {
                Self { $($f: self.$f.combine(&o.$f, sub),)* }
            }
        }
    };
}

tally_of!(Places {
    partner,
    unworked,
    potential,
    fallback
});
tally_of!(FetchAttempts { of_done, of_failed });
impl Tally for FetchSources {
    fn combine(&self, o: &Self, sub: bool) -> Self {
        Self {
            of_done: self.of_done.combine(&o.of_done, sub),
            of_failed: self.of_failed.combine(&o.of_failed, sub),
            failed_best: self.failed_best.combine(&o.failed_best, sub),
            failed_by_sources: self.failed_by_sources.combine(&o.failed_by_sources, sub),
            evidence_dropped: if sub {
                self.evidence_dropped.saturating_sub(o.evidence_dropped)
            } else {
                self.evidence_dropped + o.evidence_dropped
            },
        }
    }
}

tally_of!(BySource {
    confirmed,
    claimed_lately,
    claimed_earlier,
    said_no,
    unknown
});
tally_of!(ConnsByKind {
    pull,
    have,
    referral,
    profile,
    hosting,
    announce
});
tally_of!(Phases {
    expire,
    fit_room,
    forget_quiet,
    pull_places,
    survey_copies,
    standing,
    owner,
    fetch_files,
    releases,
    round,
    workers
});
impl Tally for Selection {
    fn combine(&self, o: &Self, sub: bool) -> Self {
        let n = |a: u64, b: u64| if sub { a.saturating_sub(b) } else { a + b };
        Self {
            no_source: n(self.no_source, o.no_source),
            with_known: n(self.with_known, o.with_known),
            exploring: n(self.exploring, o.exploring),
            offered_confirmed: n(self.offered_confirmed, o.offered_confirmed),
            offered_claimed: n(self.offered_claimed, o.offered_claimed),
            offered_explored: n(self.offered_explored, o.offered_explored),
            avoided: n(self.avoided, o.avoided),
            unexplored: n(self.unexplored, o.unexplored),
            confirmed: self.confirmed.combine(&o.confirmed, sub),
            claimed: self.claimed.combine(&o.claimed, sub),
            explored: self.explored.combine(&o.explored, sub),
            no_have: n(self.no_have, o.no_have),
            no_check: n(self.no_check, o.no_check),
            no_fetch: n(self.no_fetch, o.no_fetch),
            unreachable_check: n(self.unreachable_check, o.unreachable_check),
            unreachable_fetch: n(self.unreachable_fetch, o.unreachable_fetch),
            superseded: n(self.superseded, o.superseded),
            offered_author: n(self.offered_author, o.offered_author),
            author: self.author.combine(&o.author, sub),
            offered_named: n(self.offered_named, o.offered_named),
            named: self.named.combine(&o.named, sub),
            offered_announced: n(self.offered_announced, o.offered_announced),
            announced: self.announced.combine(&o.announced, sub),
        }
    }
}

tally_of!(CommunityDiag {
    introductions,
    referrals,
    asks,
    tries,
    places,
    fetches,
    fetch_failures,
    fetch_attempts,
    fetch_sources,
    piece_checks,
    selection,
    haves,
    work,
    conns,
    phases,
    busy,
    intros_sent,
    allowance,
    eligible,
    scarcity,
    distribution,
    fills,
    profiles,
    hosting,
    failures,
    announcements,
    assist,
    route
});

impl CommunityDiag {
    /// What happened between `earlier` and this. Maxima stay since start.
    pub fn since(&self, earlier: &Self) -> Self {
        self.combine(earlier, true)
    }

    /// This and `other` together, as of two nodes.
    pub fn plus(&self, other: &Self) -> Self {
        self.combine(other, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(n: u8) -> EndpointId {
        iroh::SecretKey::from_bytes(&[n; 32]).public()
    }

    fn blob(n: u8) -> BlobHash {
        BlobHash::from_bytes([n; 32])
    }

    #[test]
    fn a_source_is_known_by_the_latest_heard_of_its_copy() {
        let d = Diag::default();
        let (p, b) = (peer(1), blob(9));
        let hour = LATELY_MS;
        let week = crate::db::community_copies::CONFIRMED_FOR_MS;
        assert_eq!(d.known(&p, &b, 0), SourceKnown::Unknown);
        d.heard(&p, &b, Heard::Claimed, 10 * hour);
        assert_eq!(d.known(&p, &b, 10 * hour), SourceKnown::ClaimedLately);
        assert_eq!(d.known(&p, &b, 12 * hour), SourceKnown::ClaimedEarlier);
        d.heard(&p, &b, Heard::Confirmed, 12 * hour);
        // A claim keeps the confirmation, as the node's table does.
        d.heard(&p, &b, Heard::Claimed, 13 * hour);
        assert_eq!(d.known(&p, &b, 13 * hour), SourceKnown::Confirmed);
        assert_eq!(
            d.known(&p, &b, 12 * hour + week + 1),
            SourceKnown::ClaimedEarlier
        );
        // An unanswered check makes it a claim again; a no is a no.
        d.heard(&p, &b, Heard::Unanswered, 14 * hour);
        assert_eq!(d.known(&p, &b, 14 * hour), SourceKnown::ClaimedEarlier);
        d.heard(&p, &b, Heard::SaidNo, 15 * hour);
        assert_eq!(d.known(&p, &b, 15 * hour), SourceKnown::SaidNo);
        // Unanswered says nothing of a copy never heard of.
        d.heard(&peer(2), &b, Heard::Unanswered, 0);
        assert_eq!(d.known(&peer(2), &b, 0), SourceKnown::Unknown);
    }

    #[test]
    fn fetch_sources_and_piece_checks_are_counted() {
        use crate::store::PieceFailure as F;
        let d = Diag::default();
        d.fetch_sources(
            false,
            &[
                (SourceKnown::ClaimedEarlier, Outcome::NotHosting),
                (SourceKnown::Unknown, Outcome::NotHosting),
            ],
            Some(SourceKnown::ClaimedEarlier),
            2,
        );
        d.fetch_sources(
            true,
            &[(SourceKnown::Confirmed, Outcome::Completed)],
            Some(SourceKnown::Confirmed),
            9,
        );
        d.piece_check(None, None);
        d.piece_check(
            Some(F::Unreachable),
            Some(CheckFailedAt {
                stage: CheckStage::Asking,
                timed_out: true,
                closure: None,
            }),
        );
        d.piece_check(
            Some(F::Unreachable),
            Some(CheckFailedAt {
                stage: CheckStage::Connecting,
                timed_out: false,
                closure: None,
            }),
        );
        let now = d.now();
        let f = now.fetch_sources;
        assert_eq!(f.of_failed.claimed_earlier.not_hosting, 1);
        assert_eq!(f.of_failed.unknown.not_hosting, 1);
        assert_eq!(f.of_done.confirmed.completed, 1);
        assert_eq!(f.failed_best.claimed_earlier, 1);
        assert_eq!(f.failed_best.confirmed, 0);
        assert_eq!(f.failed_by_sources.two_or_three, 1);
        let c = now.piece_checks;
        assert_eq!(
            (c.passed, c.timed_out_asking, c.failed_connecting),
            (1, 1, 1)
        );
        assert_eq!(now.since(&now), CommunityDiag::default());
    }

    #[test]
    fn counts_and_an_exclusion_with_its_causes() {
        let d = Diag::default();
        let c = CommunityId::from_bytes([1; 32]);
        d.introduction(&peer(4), Referral::Taken);
        d.introduction(&peer(4), Referral::Full);
        d.introduction(&peer(5), Referral::TooMany);
        d.referral(Referral::Excluded);
        d.ask(Ask::Asked {
            retry: 0,
            new: true,
        });
        d.ask(Ask::Answered {
            referrals: 3,
            retry: 0,
            waited_ms: None,
        });
        d.ask(Ask::Asked {
            retry: 2,
            new: true,
        });
        d.ask(Ask::Answered {
            referrals: 1,
            retry: 2,
            waited_ms: Some(90 * 60 * 1000),
        });
        d.ask(Ask::Spent);
        d.ask(Ask::NoAllowance { new: false });
        d.try_(&c, &peer(2), Try::Failed(TryFailure::ConnectTimeout));
        d.try_(&c, &peer(2), Try::Failed(TryFailure::Unserved));
        d.excluded(&c, &peer(2), 7);
        d.place(PlaceKind::Potential, PlaceOutcome::Answered { records: 2 });
        d.conn(ConnKind::Pull, Connected::Done(Duration::from_millis(150)));
        d.phase(PhaseKind::Round, Duration::from_millis(3));
        d.have(&peer(3), &[1, 2], Some(&[1]));
        d.have(&peer(3), &[1, 2], Some(&[1]));
        let now = d.now();
        assert_eq!((now.introductions.taken, now.introductions.full), (1, 1));
        assert_eq!(now.referrals.excluded, 1);
        assert_eq!((now.asks.answered, now.asks.referrals), (2, 4));
        assert_eq!(
            (
                now.asks.retries,
                now.asks.retries_referred,
                now.asks.spent,
                now.asks.no_allowance
            ),
            (1, 1, 1, 1)
        );
        let b = now.asks.by_retry;
        assert_eq!((b.asked[1], b.referred[1], b.waited[1]), (1, 1, 1));
        assert_eq!((b.retries_new, b.no_allowance_new), (1, 0));
        assert_eq!(
            (
                now.tries.connect_timeout,
                now.tries.unserved,
                now.tries.excluded
            ),
            (1, 1, 1)
        );
        assert_eq!(now.places.potential.records, 2);
        assert_eq!(
            (now.conns.pull.under_1s, now.conns.pull.max_connect_ms),
            (1, 150)
        );
        assert_eq!(now.phases.round.micros, 3000);
        assert_eq!((now.haves.answered, now.haves.repeats), (2, 1));
        let ex = d.take_exclusions();
        assert_eq!(
            ex[0].failures,
            vec![TryFailure::ConnectTimeout, TryFailure::Unserved]
        );
        assert!(d.take_exclusions().is_empty());
        let mut by = d.take_introductions();
        by.sort_by_key(|(p, _)| *p);
        let mut want = vec![
            (
                peer(4),
                ByReferral {
                    taken: 1,
                    full: 1,
                    ..Default::default()
                },
            ),
            (
                peer(5),
                ByReferral {
                    too_many: 1,
                    ..Default::default()
                },
            ),
        ];
        want.sort_by_key(|(p, _)| *p);
        assert_eq!(by, want);
        assert!(d.take_introductions().is_empty());
        let both = now.plus(&now);
        assert_eq!(both.since(&now), now);
    }
}
