//! One budget (ADR 0047 §4.5): a community's records take their room in
//! the community budget with its files, and what comes in is bounded until
//! stage 12 can trim records by age.
//!
//! Each round, after the owner's limits are met (`fit_community_room`),
//! every community gets its room for records: the share it would have if it
//! wanted more (its ceiling), with a fifth of that as its essential
//! reserve. Every record, the owner's own included, then comes in only if it
//! fits (`gate`), and the room is taken before it's checked, so two records
//! can't both count on the same bytes:
//!
//! - **An ordinary record** while the community's records and it fit the
//!   room, and the budget has it or the community's copies can make it:
//!   records come before copies (ADR 0047, amended 2026-12-11, room in
//!   order), so a full budget never shuts out what's posted. The copies go
//!   in the record's own transaction, and only once it has passed every
//!   check, so nothing goes for a record that fails one, or that would wait
//!   for one it depends on. Otherwise it's passed over, and the community
//!   is behind: once room comes, its cursors start again, so its pulls
//!   fetch, by the have/want comparison, what was passed over.
//! - **An essential record** (the founding record, a delete) the same way,
//!   or, if the reserve has room for it, by removing ordinary records to
//!   make it, the owner's last, the same way. Otherwise, once it has passed
//!   its checks, the community is out of date: it shows and serves nothing
//!   but its founding record until it has room and has caught up again.
//! - **The owner's own record** the same way, or by room from other
//!   communities (below), or by removing the community's other ordinary
//!   records, never hers. If what's left is hers or essential, it's
//!   refused and she's told: the community wants more room.
//! - **A community not yet given room**, as a subscription still checking,
//!   takes it from the budget left, or, if that's short, from what other
//!   communities hold past the shares they'd have with it among them, as a
//!   community short of its share does (§4.5, as built 2). Anything else
//!   without room gets none.
//! - **A peer an opened thread remembers having been read from** (ADR 0049,
//!   6.4) is counted as discussion's, and takes its 32 bytes the way a
//!   record of discussion does (`gate_talk`).
//!
//! A record waiting for one it depends on holds its room while it waits, and
//! keeps it when it's stored. Nothing goes over.

use std::{collections::HashMap, sync::atomic::Ordering};

use anyhow::{Result, ensure};
use osp_proto::{
    Payload, SignedObject,
    community::{CommunityBody, CommunityId},
    rpc::{
        CatchUp, CommunityBudgetInfo, CommunityMembership, CommunitySubscription, MemberRole,
        MembershipStatus, SubscriptionCondition, SubscriptionState,
    },
};
use tracing::{debug, info};

use crate::{
    community::Received,
    community_copies::{Budget, CommunityDecision, shares_of},
    db::{
        community_budget::Admission,
        community_discussion::{DiscussionRoom, tenth},
        membership_outbox::MembershipProblem,
        now_ms,
        subscriptions::Subscription,
    },
    node::Core,
};

/// A small record's size: less free room than this is no room for
/// ordinary records, and this much again is room to fetch what was passed
/// over. Each record is let in by its own size.
pub(crate) const SMALL_RECORD: u64 = 1024;

/// The largest community budget the owner may set, in megabytes: 64 TB.
const MAX_BUDGET_MB: u64 = 64 << 20;

/// How often, at most, the node resumes by itself one subscription it
/// paused for room: once a day.
pub(crate) const ROOM_RESUME_EVERY_MS: i64 = 24 * 60 * 60 * 1000;

/// Whether the room has returned for a subscription the node paused for
/// room (ADR 0047, amended 2026-12-17): `ceiling`, the share it could have
/// now, is at least a quarter more than `needed`, what its essential
/// records took when it was paused. The quarter keeps a community from
/// being resumed into the share that just failed it: if it's paused again,
/// what it needs is the larger figure, and the next resume asks for a
/// quarter more than that.
pub(crate) fn room_returned(needed: u64, ceiling: u64) -> bool {
    let needed = needed.max(1);
    ceiling >= needed.saturating_add(needed / 4)
}

/// A community's room for records in one round, in bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RecordRoom {
    /// What its records may take: its ceiling.
    pub room: u64,
    /// A fifth of it, which essential records may take back from ordinary
    /// ones.
    pub reserve: u64,
    pub records: u64,
    pub essential: u64,
    /// Bytes of its copies that may go for its records: all it holds but
    /// the owner's own files.
    pub copies: u64,
    /// Its room for media: its share less its records. The files the owner
    /// opened keep their place within their share of it (ADR 0047, amended
    /// 2026-12-12).
    pub media: u64,
    /// All it holds, and of that what its discussion holds: with `room`,
    /// what discussion's room is reckoned from (ADR 0049, 6.0d). `held`
    /// moves with the budget left, by every record and copy that comes or
    /// goes between two rounds: a copy that went for one reply leaves its
    /// room to the next.
    pub held: u64,
    pub discussion: u64,
    /// The files it would fetch and doesn't hold: room that isn't free
    /// for discussion past its half (ADR 0049, 6.0d).
    pub lacks: u64,
    /// Of `discussion`, what goes for no other record: the owner's own
    /// replies and the ones above them, the declarations held as
    /// evidence, the tombstones and deletes, and what waits inside the
    /// newcomers' tenth (`DiscussionBytes::stays`). No record counts on
    /// its room.
    pub talk_stays: u64,
}

impl RecordRoom {
    /// Discussion's side of the split with files: half of what the
    /// community may grow to, less its other records (ADR 0049, 6.0d).
    /// Its share this round is no more than it holds and would fetch.
    pub(crate) fn discussion_half(&self) -> u64 {
        self.room
            .saturating_sub(self.records.saturating_sub(self.discussion))
            / 2
    }

    /// The room discussion may take without anything giving way but
    /// what it may ask to (ADR 0049, 6.0d: "each side may hold more than
    /// half while the other doesn't want the room"). `free` is what
    /// nothing holds. Of it, discussion has what no file the community
    /// would fetch is waiting for. Its own side of the split is its own
    /// whatever files want, up to `own`: the free room, and where copies
    /// may go for it, theirs.
    ///
    /// So room that discussion's oldest replies were let go to make for a
    /// file isn't room for them to come back into, and past its half
    /// discussion doesn't count on a copy's place.
    pub(crate) fn free_for_talk(&self, free: u64, own: u64) -> u64 {
        let unused = free.saturating_sub(self.lacks);
        let side = self.discussion_half().saturating_sub(self.discussion);
        unused.max(side.min(own))
    }

    /// What discussion could give to another record: the replies it
    /// holds but the owner's own, which come before the community's other
    /// records in the order of room (ADR 0047, 2026-12-11; ADR 0049,
    /// 6.0d), and the ones above hers, which stay with them; and what
    /// waits past the newcomers' tenth. Never more than the store would
    /// give if asked (`Discussion::give`): a record admitted on room that
    /// isn't there is fetched, refused and marks its community behind,
    /// and a bound that says there's room again starts its lists over,
    /// every round.
    pub(crate) fn talk_gives(&self) -> u64 {
        self.discussion.saturating_sub(self.talk_stays)
    }
}

/// Every community's room for records, and the budget left.
#[derive(Debug, Default)]
pub(crate) struct RecordRooms {
    pub by: HashMap<CommunityId, RecordRoom>,
    pub left: u64,
}

impl RecordRooms {
    /// Takes room for a record of `size` in `community`, with the copies to
    /// let go if the budget is short, and the ordinary records to remove
    /// if it's essential and only the reserve has it. None if it has no
    /// room, or the community hasn't been given any.
    fn reserve(
        &mut self,
        community: &CommunityId,
        size: u64,
        essential: bool,
    ) -> Option<Admission> {
        let left = self.left;
        let Some(r) = self.by.get(community) else {
            if size > left {
                return None;
            }
            self.left -= size;
            return Some(Admission::default());
        };
        let short = size.saturating_sub(left);
        let over = (r.records + size).saturating_sub(r.room);
        // Records past the room go, and free that much of the budget too;
        // copies make the rest, then more records.
        let copies = short.saturating_sub(over).min(r.copies);
        let need = over.max(short - copies);
        // Discussion gives way to any other record (ADR 0049, 6.0d): what
        // the copies don't make may come from it. Only an essential record
        // inside the reserve takes ordinary records' room as well.
        let from_reserve = essential && r.essential + size <= r.reserve;
        if need > r.talk_gives() && !from_reserve {
            return None;
        }
        let removals = if need > 0 {
            vec![(*community, need)]
        } else {
            Vec::new()
        };
        let mut admission = self.admit(community, size, essential, copies, removals);
        admission.only_discussion = !from_reserve;
        Some(admission)
    }

    /// Takes room for the owner's own record of `size` in `community`: the
    /// copies to let go, then the community's other ordinary records to
    /// remove, never hers. None if the community hasn't been given room.
    fn reserve_own(&mut self, community: &CommunityId, size: u64) -> Option<Admission> {
        let r = self.by.get(community)?;
        let short = size.saturating_sub(self.left);
        let over = (r.records + size).saturating_sub(r.room);
        let copies = short.saturating_sub(over).min(r.copies);
        let need = over.max(short - copies);
        let removals = if need > 0 {
            vec![(*community, need)]
        } else {
            Vec::new()
        };
        let mut admission = self.admit(community, size, false, copies, removals);
        admission.own = true;
        Some(admission)
    }

    /// The room `community`'s store may use for a record of discussion
    /// that came now (ADR 0049, 6.0d). None if the community hasn't been
    /// given room.
    pub(crate) fn talk_room(&self, community: &CommunityId) -> Option<DiscussionRoom> {
        let r = *self.by.get(community)?;
        // Reckoned from what the community may grow to, as its other
        // records' room is: its share this round is no more than it holds
        // and would fetch.
        Some(DiscussionRoom {
            half: r.discussion_half(),
            // Less what its wanted files wait for: past its half a reply
            // takes the place of discussion's own oldest.
            free: {
                let free = self.left.min(r.room.saturating_sub(r.held));
                r.free_for_talk(free, free)
            },
            media_room: r.media,
            all: r.room,
            woken: false,
            looked_for: false,
            as_of: None,
        })
    }

    /// Takes room for `size` bytes of `community`'s discussion: the room
    /// its store may use for them (ADR 0049, 6.0d), and the bytes of them
    /// the budget didn't have. None if the community hasn't been given
    /// room. `as_of`: how many newcomers' replies had gone before this
    /// ([`DiscussionRoom::as_of`]).
    fn reserve_talk(
        &mut self,
        community: &CommunityId,
        size: u64,
        as_of: i64,
    ) -> Option<(DiscussionRoom, u64)> {
        let room = DiscussionRoom {
            as_of: Some(as_of),
            ..self.talk_room(community)?
        };
        let short = self.note(community, size, false);
        if let Some(r) = self.by.get_mut(community) {
            r.discussion += size;
        }
        Some((room, short))
    }

    /// Notes room taken for a record, `copies` bytes of it from the
    /// community's copies, which count as gone until the record settles.
    fn admit(
        &mut self,
        community: &CommunityId,
        size: u64,
        essential: bool,
        copies: u64,
        removals: Vec<(CommunityId, u64)>,
    ) -> Admission {
        if copies > 0
            && let Some(r) = self.by.get_mut(community)
        {
            r.copies -= copies;
            r.held = r.held.saturating_sub(copies);
            self.left += copies;
        }
        let media_room = self.by.get(community).map_or(0, |r| r.media);
        let halves = match self.by.get(community) {
            Some(r) if !removals.is_empty() => vec![(*community, r.discussion_half())],
            _ => Vec::new(),
        };
        let short = self.note(community, size, essential);
        Admission {
            removals,
            halves,
            media_room,
            short,
            copies: if copies > 0 {
                vec![(*community, copies)]
            } else {
                Vec::new()
            },
            ..Admission::default()
        }
    }

    /// Settles copies a record counted on: `promised` bytes of them, of
    /// which `gone` went. More may have gone, as copies go whole; none, if
    /// the record didn't come in.
    fn copies_settled(&mut self, community: &CommunityId, promised: u64, gone: u64) {
        let Some(r) = self.by.get_mut(community) else {
            return;
        };
        if gone >= promised {
            let more = gone - promised;
            r.copies = r.copies.saturating_sub(more);
            r.held = r.held.saturating_sub(more);
            self.left += more;
        } else {
            r.copies += promised - gone;
            r.held += promised - gone;
            self.left = self.left.saturating_sub(promised - gone);
        }
    }

    /// Counts a record of `size` as held. Returns the bytes of it the
    /// budget didn't have: what's removed for it makes them up, and
    /// `settled` takes them off what that frees.
    fn note(&mut self, community: &CommunityId, size: u64, essential: bool) -> u64 {
        if let Some(r) = self.by.get_mut(community) {
            r.records += size;
            r.held += size;
            if essential {
                r.essential += size;
            }
        }
        let short = size.saturating_sub(self.left);
        self.left = self.left.saturating_sub(size);
        short
    }

    /// A record's room is settled: the bytes the budget lacked when its
    /// room was taken (`note`) come off what was counted back since, kept
    /// or not.
    fn settled(&mut self, short: u64) {
        self.left = self.left.saturating_sub(short);
    }

    /// Gives back room taken for a record that didn't come in.
    fn unreserve(&mut self, community: &CommunityId, size: u64, essential: bool) {
        if let Some(r) = self.by.get_mut(community) {
            r.records = r.records.saturating_sub(size);
            r.held = r.held.saturating_sub(size);
            if essential {
                r.essential = r.essential.saturating_sub(size);
            }
        }
        self.left += size;
    }

    fn freed(&mut self, community: &CommunityId, bytes: u64) {
        if let Some(r) = self.by.get_mut(community) {
            r.records = r.records.saturating_sub(bytes);
            r.held = r.held.saturating_sub(bytes);
        }
        self.left += bytes;
    }

    /// Of what was freed, `bytes` were discussion's.
    fn talk_gave(&mut self, community: &CommunityId, bytes: u64) {
        if let Some(r) = self.by.get_mut(community) {
            r.discussion = r.discussion.saturating_sub(bytes);
        }
    }

    /// Whether `community` has less room than a small record takes, its
    /// copies and what its discussion could give counted, which give way
    /// to it, so its ordinary records aren't fetched. Each that is
    /// fetched is still let in only if it fits.
    pub(crate) fn ordinary_full(&self, community: &CommunityId) -> bool {
        self.by.get(community).is_some_and(|r| {
            r.records.saturating_sub(r.talk_gives()) + SMALL_RECORD > r.room
                || SMALL_RECORD > self.left + r.copies + r.talk_gives()
        })
    }

    /// Whether a record of discussion couldn't come in now, so discussion
    /// isn't fetched: no room is free for a small record, and discussion
    /// has nothing of its own to give (ADR 0049, 6.0d). It has when it
    /// holds its half or more, or its `newcomers`, what waits counted
    /// with them, more than their tenth of it; and never when all the
    /// replies it holds are the owner's own, which don't go: `could_go`
    /// is the bytes of the others. Each that is fetched still finds room
    /// only by discussion's rules.
    ///
    /// Its copies count as free room only while it holds less than its
    /// half: past that a reply doesn't take a copy's place.
    pub(crate) fn discussion_full(
        &self,
        community: &CommunityId,
        newcomers: u64,
        could_go: u64,
    ) -> bool {
        self.by.get(community).is_some_and(|r| {
            let half = r.discussion_half();
            let copies = match r.discussion < half {
                true => r.copies,
                false => 0,
            };
            (r.records + SMALL_RECORD > r.room || SMALL_RECORD > self.left + copies)
                && ((r.discussion < half && newcomers <= half / 10) || could_go < SMALL_RECORD)
        })
    }
}

/// What the gate decided for a record, before it's checked.
#[derive(Debug)]
pub(crate) enum Gate {
    /// Nothing to count: already here, or not a community record.
    Open,
    /// Room taken for it, and what to remove first.
    Reserved {
        community: CommunityId,
        size: u64,
        essential: bool,
        admission: Box<Admission>,
    },
    /// No room: it's only checked.
    Full {
        community: CommunityId,
        essential: bool,
        /// The owner's own.
        own: bool,
    },
}

impl Gate {
    pub(crate) fn admission(&self) -> Option<Admission> {
        match self {
            Gate::Open => None,
            Gate::Reserved { admission, .. } => Some(Admission::clone(admission)),
            Gate::Full { .. } => Some(Admission {
                check_only: true,
                ..Admission::default()
            }),
        }
    }
}

/// What the owner is told of a community whose oldest membership vouchers
/// went for room (ADR 0048, "Keeping the chain").
const PARTIAL_HISTORY: &str = "keeps only recent membership history: \
     raise the budget to keep all of it";

/// What the owner of a founder's or moderator's node is told once the
/// community's discussion no longer fits (ADR 0049, 6.0h): not a fault,
/// and not "behind".
const DISCUSSION_NO_LONGER_FITS: &str =
    "this node keeps the community's discussion for others, and it no longer fits";

/// Whether a listed record of `kind` is essential on arrival: a delete, or
/// the community's founding record. Records others depend on come as what
/// a waiting record needs, and are let in as essential too.
pub(crate) fn essential_on_arrival(
    community: &CommunityId,
    id: &osp_proto::ObjectId,
    kind: &str,
) -> bool {
    kind == "delete" || *id == community.founding()
}

impl Core {
    /// Each community's room for records from `budget`. A community behind
    /// with room again starts its cursors over.
    pub(crate) fn refresh_record_rooms(&self, budget: &Budget) -> Result<()> {
        let mut by = HashMap::new();
        for (c, s) in &budget.shares {
            let mut room = RecordRoom {
                room: s.ceiling,
                reserve: s.ceiling / 5,
                records: s.records.all,
                essential: s.records.essential,
                // Parts aren't copies: no record takes their room.
                copies: s.held.saturating_sub(s.records.all + s.parts),
                media: s.share.saturating_sub(s.records.all),
                held: s.held,
                discussion: s.discussion,
                lacks: s.lacks,
                talk_stays: 0,
            };
            room.talk_stays = s.talk.stays(tenth(room.discussion_half()));
            // Discussion's upkeep for the round: its tombstones inside
            // their tenth, and its horizon back where lack of room pushed
            // it from, once the community has room again (6.0c).
            self.db.discussion_round(c, s.discussion_room())?;
            // Its copies count: they go for its records.
            let free = room
                .room
                .saturating_sub(room.records)
                .min(budget.left + room.copies);
            // For discussion, not room a wanted file waits for, nor a
            // copy's place once it holds its half: the replies that went
            // would come back before the file is fetched, or come back
            // and go again one by one, every round.
            //
            // And it has to hold what went: the bytes let go for age
            // since the horizon was pushed, and what was refused or
            // passed by for room. A free tenth alone, on a small room, is
            // what one reply's leaving frees: the node fetched everything
            // it had let go and let it go again, every round.
            let unheld = budget.left.min(room.room.saturating_sub(room.held));
            if let Some(pushed) = self.db.discussion_pushed(c)?
                && room.free_for_talk(unheld, free) >= SMALL_RECORD.max(room.room / 10).max(pushed)
                && self.db.discussion_room_given(c, now_ms())?
            {
                self.lists_start_over(c)?;
                debug!(community = %c.fmt_short(), "room again: discussion is listed from further back");
            }
            // For the records passed over, the room discussion could
            // give counts: it gives way to them.
            let for_records = room
                .room
                .saturating_sub(room.records.saturating_sub(room.talk_gives()))
                .min(budget.left + room.copies + room.talk_gives());
            let wants = SMALL_RECORD.max(room.room / 10);
            let mut tried = self
                .community_room
                .tried_room
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            // The room its lists were last started over with, or the
            // least there has been since. A record that still found none
            // then is one larger than all that could go for it, or one
            // that has to wait for what it names, which waits only in
            // room that's free. Started over with the same room, the
            // same record is fetched and refused again. A tenth more is
            // room that wasn't tried.
            //
            // Kept whether or not the community is behind now: the round
            // that starts its lists over leaves it not behind until the
            // record is met again, which can be rounds later, from a
            // peer that wasn't pulled from. Forgotten then, the lists
            // started over at every meeting.
            let mut least = tried.get(c).copied();
            if least.is_some_and(|least| for_records < least) {
                tried.insert(*c, for_records);
                least = Some(for_records);
            }
            if self.db.behind(c)?
                && for_records >= least.map_or(wants, |least| least.saturating_add(wants))
            {
                self.db.catch_up_passed_over(c)?;
                tried.insert(*c, for_records);
                debug!(community = %c.fmt_short(), "room again: what was passed over is fetched");
            }
            drop(tried);
            by.insert(*c, room);
        }
        self.community_room
            .tried_room
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|c, _| by.contains_key(c));
        self.community_room
            .turns
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|c, _| by.contains_key(c));
        *self
            .community_room
            .records
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = RecordRooms {
            by,
            left: budget.left,
        };
        #[cfg(feature = "sim")]
        for c in budget.shares.keys() {
            self.log_newcomers_room(c);
        }
        Ok(())
    }

    /// Logs how what newcomers hold of `community`'s discussion stands
    /// to their room, if that's news (`StandingEvent::NewcomersRoom`):
    /// looked at each round and before each record of discussion is taken
    /// in.
    #[cfg(feature = "sim")]
    fn log_newcomers_room(&self, community: &CommunityId) {
        use crate::standing_events::StandingEvent;
        /// More room than any reply takes: how much more isn't news.
        const ANY_REPLY: u64 = 64 * 1024;
        let log = self.db.standing_log();
        if !log.on() {
            return;
        }
        let (room, all) = {
            let rooms = self
                .community_room
                .records
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            (
                rooms.talk_room(community),
                rooms.by.get(community).map(|r| r.room),
            )
        };
        let (Some(room), Some(all), Ok(newcomers)) =
            (room, all, self.db.newcomers_hold(&community.to_string()))
        else {
            return;
        };
        let sure = tenth(room.half);
        let now = crate::community_copies::NewcomersStood {
            pressed: room.newcomers_pressed(newcomers),
            most: room.free.max(sure.saturating_sub(newcomers)),
            gone: self.db.gone_so_far(),
        };
        let mut stood = self
            .community_room
            .newcomers_stood
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let news = match stood.get(community) {
            None => true,
            Some(before) if before.pressed != now.pressed => true,
            Some(_) if now.pressed => false,
            Some(before) => {
                before.gone != now.gone || (now.most > before.most && before.most < ANY_REPLY)
            }
        };
        if news {
            stood.insert(*community, now);
            log.push(|| StandingEvent::NewcomersRoom {
                community: *community,
                pressed: now.pressed,
                newcomers,
                tenth: sure,
                free: room.free,
                room: all,
                at_ms: now_ms(),
            });
        }
    }

    /// Each community's room for records now, as after a change to the
    /// subscriptions.
    pub(crate) fn refresh_rooms_now(&self) -> Result<()> {
        let budget = self.community_budget(now_ms())?;
        self.refresh_record_rooms(&budget)
    }

    /// Takes room for `obj`, and for the `beside` bytes that came with it,
    /// before it's checked (module docs), the owner's own if `own`. Room from other communities at once is only for an
    /// essential record or the owner's: an ordinary one waits for the
    /// round's fit to give its community its share.
    pub(crate) fn gate(&self, obj: &SignedObject, beside: u64, own: bool) -> Result<Gate> {
        let Ok(Payload::Community(record)) = obj.stored_payload() else {
            return Ok(Gate::Open);
        };
        let id = obj.id();
        if self.db.community_has(&id)? {
            return Ok(Gate::Open);
        }
        let community = record.community_of(id);
        let essential = record.deletes().is_some() || record.body.is_founding();
        // With what came beside it: a placement's post is counted with it
        // (ADR 0049, 6.0b).
        let size = serde_json::to_string(obj)?.len() as u64 + beside;
        // A record of discussion is given its community's room for
        // discussion, and the store makes the room by discussion's own
        // rules once the record has passed its checks (ADR 0049, 6.0d):
        // which part a reply is in is read from its basis, and that's
        // checked there. A community not given room yet goes on below.
        let talk = match &record.body {
            CommunityBody::Reply(_) => true,
            CommunityBody::Participation(_) => !own,
            CommunityBody::Delete(d) => self.db.community_is_reply(&d.object)?,
            _ => false,
        };
        if talk && let Some(gate) = self.gate_talk(&community, size, own) {
            return Ok(gate);
        }
        let (given, from_others) = {
            let mut rooms = self
                .community_room
                .records
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            match rooms.reserve(&community, size, essential) {
                Some(admission) => (Some(admission), false),
                // Within its room, only the budget left is short: others
                // hold past their shares.
                None => (
                    None,
                    match rooms.by.get(&community) {
                        Some(r) => r.records + size <= r.room && (essential || own),
                        None => true,
                    },
                ),
            }
        };
        let mut admission = match given {
            Some(admission) => Some(admission),
            None if from_others => {
                let subscribed = self.db.subscription(&community)?.is_some();
                self.room_from_others(&community, size, essential, subscribed)?
            }
            None => None,
        };
        // The owner's own comes before the community's other records.
        if admission.is_none() && own {
            admission = self
                .community_room
                .records
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reserve_own(&community, size);
        }
        Ok(match admission {
            Some(mut admission) => {
                admission.owner = Some(self.signer.identity().to_string());
                admission.own = own;
                Gate::Reserved {
                    community,
                    size,
                    essential,
                    admission: Box::new(admission),
                }
            }
            None => Gate::Full {
                community,
                essential,
                own,
            },
        })
    }

    /// Takes room for `size` bytes of `community`'s discussion, before
    /// they're checked: a record's, the owner's own if `own`, or what a
    /// thread she opened remembers of the peers it was read from. The
    /// store makes the room by discussion's own rules. None if the
    /// community hasn't been given room yet.
    pub(crate) fn gate_talk(&self, community: &CommunityId, size: u64, own: bool) -> Option<Gate> {
        #[cfg(feature = "sim")]
        self.log_newcomers_room(community);
        // Before it's measured: what goes between here and the store is seen
        // there. If it can't be read it's taken for no count there ever is.
        let as_of = self.db.newcomers_gone().unwrap_or(-1);
        let (room, short) = self
            .community_room
            .records
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reserve_talk(community, size, as_of)?;
        Some(Gate::Reserved {
            community: *community,
            size,
            essential: false,
            admission: Box::new(Admission {
                short,
                discussion: Some(room),
                owner: Some(self.signer.identity().to_string()),
                own,
                ..Admission::default()
            }),
        })
    }

    /// Room for `size` bytes of `community` that the budget left doesn't
    /// have: from former subscriptions' remains, the oldest first, as they
    /// give way to anything else; then, for a subscription, from the
    /// ordinary records other communities hold past the shares they'd have
    /// with it wanting this too (as built 2: a community short of its
    /// share). Taken if there's enough; what's to go goes only once the
    /// record has passed its checks.
    fn room_from_others(
        &self,
        community: &CommunityId,
        size: u64,
        essential: bool,
        subscribed: bool,
    ) -> Result<Option<Admission>> {
        let budget = self.community_budget(now_ms())?;
        let former = self.db.former_subscriptions()?;
        let held = budget.shares.get(community).map_or(0, |s| s.held);
        let shares = subscribed.then(|| {
            let mut wants: Vec<(CommunityId, u64)> = budget
                .shares
                .iter()
                .map(|(c, s)| (*c, s.want.max(s.held)))
                .collect();
            match wants.iter_mut().find(|(c, _)| c == community) {
                Some((_, w)) => *w = held + size,
                None => wants.push((*community, size)),
            }
            let quota = budget.quota + former.iter().map(|(_, b)| b).sum::<u64>();
            shares_of(&wants, quota)
        });
        if let Some(shares) = &shares
            && shares.get(community).copied().unwrap_or(0) < held + size
        {
            return Ok(None);
        }
        let mut rooms = self
            .community_room
            .records
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut room = rooms.left;
        let mut admission = Admission::default();
        for (c, bytes) in &former {
            if room >= size {
                break;
            }
            if c != community {
                admission.former.push(*c);
                room += bytes;
            }
        }
        if let Some(shares) = &shares {
            for (c, s) in &budget.shares {
                if room >= size {
                    break;
                }
                if c == community {
                    continue;
                }
                let over = s
                    .records
                    .all
                    .saturating_sub(shares.get(c).copied().unwrap_or(0))
                    .min(size - room);
                if over > 0 {
                    admission.removals.push((*c, over));
                    admission.halves.push((*c, s.discussion_room()));
                    room += over;
                }
            }
        }
        if room < size {
            return Ok(None);
        }
        admission.short = rooms.note(community, size, essential);
        Ok(Some(admission))
    }

    /// Settles the room `gate` took once the record went through the
    /// checking path: kept if it was stored or waits, given back otherwise;
    /// what was removed for it is counted, and the files no live record
    /// uses now go. A checked essential record with no room makes its
    /// community out of date; an ordinary one passed over makes it behind,
    /// unless it's one of `discussion`'s: history a node doesn't keep isn't
    /// a community that's out of date (ADR 0049, 6.0f and 6.0h).
    pub(crate) fn settle(
        &self,
        gate: &Gate,
        admitted: &Result<crate::db::community_budget::Admitted>,
        discussion: bool,
    ) -> Result<()> {
        let received = admitted.as_ref().ok().map(|a| &a.received);
        match gate {
            Gate::Open => {}
            Gate::Reserved {
                community,
                size,
                essential,
                admission,
            } => {
                let kept = matches!(
                    received,
                    Some(Received::Stored { .. } | Received::Waiting { .. })
                );
                let mut files = Vec::new();
                let copies = admitted
                    .as_ref()
                    .map(|a| a.copies.as_slice())
                    .unwrap_or(&[]);
                {
                    let mut rooms = self
                        .community_room
                        .records
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    if !kept {
                        rooms.unreserve(community, *size, *essential);
                    }
                    // Discussion's own: what the store let go for it was
                    // promised nowhere, and its bytes are counted as
                    // discussion's until the round reads them again.
                    if admission.discussion.is_some() {
                        for gone in copies {
                            rooms.copies_settled(&gone.community, 0, gone.bytes);
                        }
                        let freed: u64 = admitted
                            .as_ref()
                            .map_or(0, |a| a.freed.iter().map(|(_, b)| b).sum());
                        rooms.talk_gave(community, if kept { freed } else { freed + size });
                    }
                    for (c, promised) in &admission.copies {
                        let gone = copies
                            .iter()
                            .filter(|g| g.community == *c)
                            .map(|g| g.bytes)
                            .sum();
                        rooms.copies_settled(c, *promised, gone);
                    }
                    if let Ok(a) = admitted {
                        for (c, bytes) in &a.freed {
                            rooms.freed(c, *bytes);
                        }
                        for (c, bytes) in &a.talk {
                            rooms.talk_gave(c, *bytes);
                        }
                    }
                    rooms.settled(admission.short);
                }
                for gone in copies {
                    self.community_diag
                        .let_go_for_record(gone.count, gone.bytes);
                    for (blob, used_ms) in &gone.released {
                        self.record(|| {
                            Ok(CommunityDecision::TurnedOver {
                                community: gone.community,
                                blob: *blob,
                                used_ms: *used_ms,
                                for_record: true,
                                wanted: None,
                                at_ms: now_ms(),
                            })
                        });
                    }
                    debug!(
                        community = %gone.community.fmt_short(),
                        copies = gone.count,
                        bytes = gone.bytes,
                        "copies let go for a checked record: records come before copies"
                    );
                    files.extend(gone.files.iter().copied());
                }
                if let Ok(a) = admitted {
                    for (c, bytes) in &a.freed {
                        debug!(
                            community = %c.fmt_short(),
                            bytes,
                            "ordinary records removed to make room for a checked record"
                        );
                        files.extend(self.db.release_unused_community_files(c)?);
                    }
                }
                if kept && admission.own {
                    // Her own record fits again: room was found for it.
                    self.community_room
                        .own_refused
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(community);
                }
                if kept && admission.own && admitted.as_ref().is_ok_and(|a| !a.freed.is_empty()) {
                    info!(
                        community = %community.fmt_short(),
                        "others' records removed to make room for your own"
                    );
                }
                self.letting_go
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .extend(files);
                if !kept && let Some(Received::NoRoom { essential: false }) = received {
                    self.passed_over(community, admission.own, discussion)?;
                }
            }
            Gate::Full {
                community,
                essential,
                own,
            } => match received {
                Some(Received::NoRoom { essential: true }) if *essential => {
                    self.db.mark_out_of_date(community)?;
                    info!(
                        community = %community.fmt_short(),
                        "an essential record found no room: out of date until it has more"
                    );
                }
                Some(Received::NoRoom { essential: false }) => {
                    self.passed_over(community, *own, discussion)?;
                }
                _ => {}
            },
        }
        Ok(())
    }

    /// An ordinary record found no room: its community is behind, or, for
    /// the owner's own, she's told her community wants more room. One of
    /// `discussion`'s is counted and marks nothing.
    fn passed_over(&self, community: &CommunityId, own: bool, discussion: bool) -> Result<()> {
        if own {
            self.community_diag.own_refused();
            self.community_room
                .own_refused
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(*community);
            info!(
                community = %community.fmt_short(),
                "no room for your own record: what this community holds is yours or \
                 essential; it wants more room"
            );
        } else {
            self.community_diag.record_passed_over();
            if !discussion {
                self.db.set_behind(community, true)?;
            }
        }
        Ok(())
    }

    /// Lets go of the record of discussion `id`, which waits for a record
    /// that was fetched and refused: its room is free again. True if it
    /// was waiting.
    pub(crate) fn let_waiting_go(
        &self,
        community: &CommunityId,
        id: &osp_proto::ObjectId,
    ) -> Result<bool> {
        let Some(bytes) = self.db.discussion_let_waiting_go(id)? else {
            return Ok(false);
        };
        let mut rooms = self
            .community_room
            .records
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        rooms.freed(community, bytes);
        rooms.talk_gave(community, bytes);
        Ok(true)
    }

    /// Whether an ordinary record of `community` couldn't come in now.
    pub(crate) fn ordinary_full(&self, community: &CommunityId) -> bool {
        self.community_room
            .records
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .ordinary_full(community)
    }

    /// Whether a record of `community`'s discussion couldn't come in now
    /// (`RecordRooms::discussion_full`).
    pub(crate) fn discussion_full(&self, community: &CommunityId) -> Result<bool> {
        let d = self.db.discussion_bytes(community)?;
        Ok(self
            .community_room
            .records
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .discussion_full(community, d.newcomers_hold(), d.could_go()))
    }

    /// The owner's cap on `community`, in megabytes, or none; what's over
    /// it goes at once.
    pub(crate) async fn set_community_limit(
        &self,
        community: &CommunityId,
        mb: Option<u64>,
    ) -> Result<()> {
        let _one = self.pulling_communities.lock().await;
        ensure!(
            self.db.set_community_limit(community, mb)?,
            "not subscribed to that community"
        );
        self.community_room
            .own_refused
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(community);
        self.fit_community_room().await
    }

    /// A subscription as the owner's requests show it, with its place in
    /// `budget` (ADR 0047 §4.7).
    pub(crate) fn show_subscription(
        &self,
        sub: Subscription,
        budget: &Budget,
    ) -> Result<CommunitySubscription> {
        let c = sub.community;
        let share = budget.shares.get(&c).copied().unwrap_or_default();
        let files = self.db.community_files_held(&c)?;
        let catch_up = match self.db.catching_up(&c)? {
            false => None,
            true if sub.out_of_date => Some(CatchUp::OutOfDate),
            true if self
                .community_room
                .unanswered
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains(&c) =>
            {
                Some(CatchUp::Unavailable)
            }
            true => Some(CatchUp::Synchronizing),
        };
        let mut problems = Vec::new();
        let mut conditions = Vec::new();
        if sub.room_paused {
            problems.push("paused: its records need more room than its share".to_string());
            conditions.push(SubscriptionCondition::RecordsNeedRoom);
        }
        if sub.out_of_date {
            problems
                .push("out of date: needs more room than its share to stay up to date".to_string());
            conditions.push(SubscriptionCondition::OutOfDate);
        }
        if self.community_room.is_short(&c) {
            problems.push("wants more room than its share".to_string());
            conditions.push(SubscriptionCondition::WantsRoom);
        }
        if sub.history_from_ms.is_some() {
            problems.push(PARTIAL_HISTORY.to_string());
            conditions.push(SubscriptionCondition::RecentHistoryOnly);
        }
        if self
            .community_room
            .own_refused
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&c)
        {
            problems.push(
                "no room for your own record: what this community holds is yours or essential"
                    .to_string(),
            );
            conditions.push(SubscriptionCondition::OwnPostNoRoom);
        }
        if self.community_room.under_floor() {
            problems.push(
                "the disk is nearly full: copies kept for communities are let go".to_string(),
            );
            conditions.push(SubscriptionCondition::DiskNearlyFull);
        }
        if let Some(problem) = self.db.membership_problem(&c)? {
            conditions.push(match problem {
                MembershipProblem::EarlierLeavingUnsettled => {
                    SubscriptionCondition::EarlierLeavingUnsettled
                }
                MembershipProblem::RecordsNotBack => {
                    SubscriptionCondition::MembershipRecordsNotBack
                }
            });
            problems.push(problem.to_string());
        }
        // Being checked: what each contact did so far. After a pause for
        // room, with nobody left to ask, only a contact its owner adds can
        // bring it back (ADR 0047, amended 2026-12-22, part 3).
        let mut check = None;
        if sub.state == SubscriptionState::Checking {
            check = self.checks.open(&c);
            if let Some(tried) = self.nobody_to_ask(&c)? {
                problems.push(crate::community_leads::no_node(tried));
                conditions.push(SubscriptionCondition::NoNodeToAsk);
            }
        }
        // Active, and its node found too few nodes to pull it from: what
        // the node saw, and nothing about any other node (part 5). In a
        // field of its own and not a condition, so an app from before can
        // still read the list (`CommunitySubscription::short_of_nodes`).
        let mut short_of_nodes = None;
        if sub.state == SubscriptionState::Active
            && let Some((words, seen)) = self.short_of_nodes(&c)?
        {
            problems.push(words);
            short_of_nodes = Some(seen);
        }
        // What it keeps of the discussion (ADR 0049, 6.0h): never
        // "behind", and a fault only for a node that kept all of it for
        // others, whose owner may want to give it room.
        let discussion = self.discussion_kept(&c)?;
        if discussion.as_ref().is_some_and(|d| d.no_longer_fits) {
            problems.push(DISCUSSION_NO_LONGER_FITS.to_string());
        }
        Ok(CommunitySubscription {
            community: c,
            state: sub.state,
            since_ms: sub.since_ms,
            catch_up,
            held_bytes: share.held.saturating_sub(share.records.all),
            records_bytes: share.records.all,
            share_bytes: share.share,
            limit_mb: sub.limit_mb,
            files,
            problems,
            conditions,
            name: self.community_name(&c)?,
            // Read only for the owner's answers: `for_owner`.
            recognized_member: false,
            check,
            contacts: self.db.contacts(&c)?,
            short_of_nodes,
            discussion,
            // Read only for the owner's answers too.
            membership: None,
        })
    }

    /// `sub` as the owner's answers give it: with whether unsubscribing
    /// would sign a public withdrawal, and where the owner's membership
    /// stands (ADR 0048 §5.7). That brings the standing it's read from up to
    /// date first, so it isn't read on every round.
    pub(crate) fn for_owner(
        &self,
        mut sub: CommunitySubscription,
    ) -> Result<CommunitySubscription> {
        let c = sub.community;
        let view = self.db.owner_view(&c, &self.signer.identity(), now_ms())?;
        sub.recognized_member = view.leaving_public;
        // Ended since it was read: nothing to say of a membership.
        let Some(kept) = self.db.subscription(&c)? else {
            return Ok(sub);
        };
        // Until its records are here, and the owner's own among them, what
        // they'd say isn't known: "never a member" may only be a voucher
        // not come yet.
        let known = sub.state != SubscriptionState::Checking
            && sub.catch_up.is_none()
            && self.db.membership_settled(&c)?;
        let status = match view.status {
            _ if !known => MembershipStatus::Pending,
            // Paused, its node signs no reactivation: there's no hour to
            // give.
            MembershipStatus::Withdrawn { since_ms, .. }
                if sub.state != SubscriptionState::Active =>
            {
                MembershipStatus::Withdrawn {
                    since_ms,
                    again_ms: None,
                }
            }
            status => status,
        };
        // Nothing in one for someone who's a Writer or above now, as in
        // their Activity (`Db::writer_offer_told`).
        let more_than_a_reader = status == MembershipStatus::Member
            && view.role.is_some_and(|role| role != MemberRole::Reader);
        sub.membership = Some(CommunityMembership {
            status,
            role: view.role.filter(|_| known),
            vouching: kept.vouching,
            offers: if known && !more_than_a_reader {
                self.writer_offers(&c)?
            } else {
                Vec::new()
            },
        });
        Ok(sub)
    }

    /// `community`'s name, from its founding record if this node holds it, as
    /// `plain` text: whoever founded it wrote it. Only fixtures found
    /// communities so far: a release build names none.
    #[cfg(not(feature = "community-fixtures"))]
    pub(crate) fn community_name(&self, _community: &CommunityId) -> Result<Option<String>> {
        Ok(None)
    }

    #[cfg(feature = "community-fixtures")]
    pub(crate) fn community_name(&self, community: &CommunityId) -> Result<Option<String>> {
        let Some(founding) = self.db.community_record(&community.founding())? else {
            return Ok(None);
        };
        Ok(match founding.stored_payload() {
            Ok(Payload::Community(record)) => match record.body {
                osp_proto::CommunityBody::FixtureFounding(f) => {
                    Some(crate::trust::plain(&f.name)).filter(|name| !name.is_empty())
                }
                _ => None,
            },
            _ => None,
        })
    }

    /// The community budget and what's counted against it (Doc 44, R3):
    /// every subscription's records and files held, and former
    /// subscriptions' remains, as the budget charges them.
    pub(crate) fn community_budget_info(&self) -> Result<CommunityBudgetInfo> {
        let budget = self.community_budget(now_ms())?;
        let former: u64 = self
            .db
            .former_subscriptions()?
            .iter()
            .map(|(_, bytes)| bytes)
            .sum();
        let held: u64 = budget.shares.values().map(|s| s.held).sum();
        Ok(CommunityBudgetInfo {
            budget_mb: self.community_room.quota() >> 20,
            counted_bytes: former + held,
            under_floor: self.community_room.under_floor(),
        })
    }

    /// Sets the community budget as the owner does (Doc 44, R3): kept in
    /// config.toml, then applied at once, letting go of what's over.
    pub(crate) async fn set_community_budget(&self, mb: u64) -> Result<CommunityBudgetInfo> {
        ensure!(
            (1..=MAX_BUDGET_MB).contains(&mb),
            "the community budget goes from 1 MB to {} TB; to hold nothing for a community, unsubscribe",
            MAX_BUDGET_MB >> 20
        );
        let mut config = self.saved_config()?;
        config.storage.community_quota_mb = mb;
        config.save(&self.home.config())?;
        self.set_community_quota(mb << 20).await?;
        info!(mb, "the owner set the community budget");
        self.community_budget_info()
    }

    /// Every subscription as the owner's requests show it, none in the
    /// middle of a change: one being checked comes with its check, right
    /// after a restart too.
    pub(crate) fn community_subscriptions(&self) -> Result<Vec<CommunitySubscription>> {
        let held = self.subscribing();
        self.open_checks(&held)?;
        let budget = self.community_budget(now_ms())?;
        self.db
            .subscriptions()?
            .into_iter()
            .map(|sub| self.show_subscription(sub, &budget))
            .collect()
    }

    /// What the owner should know about communities, for the node's status.
    pub(crate) fn community_problems(&self) -> Result<Vec<String>> {
        let mut problems = self.community_room.problems();
        for sub in self.db.subscriptions()? {
            if sub.room_paused && sub.state == SubscriptionState::Paused {
                problems.push(format!(
                    "community {} is paused: its records need more room than its share",
                    sub.community.fmt_short()
                ));
            }
            if sub.out_of_date {
                problems.push(format!(
                    "community {} is out of date: it needs more room than its share to stay up to date",
                    sub.community.fmt_short()
                ));
            }
            if sub.history_from_ms.is_some() {
                problems.push(format!(
                    "community {}: this node {PARTIAL_HISTORY}",
                    sub.community.fmt_short()
                ));
            }
        }
        Ok(problems)
    }

    /// The most community files fetched at once since the node started.
    pub(crate) fn most_community_fetches(&self) -> usize {
        self.community_room.most_fetching.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A subscription paused for room comes back at a quarter more than it
    /// needed, not at what it needed, and never into no room at all.
    #[test]
    fn room_has_returned_at_a_quarter_more_than_was_needed() {
        assert!(!room_returned(4000, 3999));
        assert!(!room_returned(4000, 4000));
        assert!(!room_returned(4000, 4999));
        assert!(room_returned(4000, 5000));
        assert!(room_returned(4000, u64::MAX));
        // Paused before the need was kept: the first room will do.
        assert!(!room_returned(1, 0));
        assert!(!room_returned(0, 0));
        assert!(room_returned(1, 1));
        assert!(!room_returned(u64::MAX, u64::MAX - 1));
    }

    /// 6.0d, "each side may hold more than half while the other doesn't
    /// want the room": what discussion may take of the free room. A
    /// community with room for 1,000 after 100 of other records, so 450
    /// a side.
    #[test]
    fn discussion_takes_free_room_no_wanted_file_waits_for() {
        let room = |discussion: u64, lacks: u64| RecordRoom {
            room: 1000,
            records: 100 + discussion,
            discussion,
            lacks,
            ..RecordRoom::default()
        };
        // No file is wanted: all that's free, past its half too.
        assert_eq!(room(600, 0).free_for_talk(300, 300), 300);
        // Past its half, with a file of 250 wanted: what the file leaves.
        assert_eq!(room(600, 250).free_for_talk(300, 300), 50);
        assert_eq!(room(600, 300).free_for_talk(300, 300), 0);
        assert_eq!(room(600, 900).free_for_talk(300, 300), 0);
        // Under its half, its side is its own whatever files want: up to
        // half, and no more than is free.
        assert_eq!(room(400, 900).free_for_talk(300, 300), 50);
        assert_eq!(room(100, 900).free_for_talk(300, 300), 300);
        assert_eq!(room(100, 900).free_for_talk(40, 40), 40);
        // Where copies may go for it, as when its horizon may go back,
        // their room counts under its half and not past it.
        assert_eq!(room(100, 0).free_for_talk(0, 300), 300);
        assert_eq!(room(400, 0).free_for_talk(0, 300), 50);
        assert_eq!(room(600, 0).free_for_talk(0, 300), 0);
    }

    fn rooms(room: u64, records: u64, essential: u64, left: u64) -> (CommunityId, RecordRooms) {
        let c = CommunityId::from_bytes([1; 32]);
        let r = RecordRoom {
            room,
            reserve: room / 5,
            records,
            essential,
            copies: 0,
            media: 0,
            ..RecordRoom::default()
        };
        (
            c,
            RecordRooms {
                by: [(c, r)].into(),
                left,
            },
        )
    }

    /// "Room, clarified": a record counts on the room of discussion that
    /// could go, and on none of what stays, the owner's replies and the
    /// ones above them among it. With nothing that could go the
    /// community is full for ordinary records, and none is fetched.
    #[test]
    fn no_record_counts_on_the_room_of_talk_that_stays() {
        // 10,000 of room, full: 4,000 of other records and 6,000 of
        // discussion, 5,500 of which stay.
        let (c, mut r) = rooms(10_000, 10_000, 0, 0);
        {
            let room = r.by.get_mut(&c).unwrap();
            room.discussion = 6_000;
            room.held = 10_000;
            room.talk_stays = 5_500;
            assert_eq!(room.talk_gives(), 500);
        }
        assert!(r.ordinary_full(&c), "less than a small record could go");
        assert!(take(&mut r, &c, 501, false).is_none());
        assert_eq!(take(&mut r, &c, 500, false), Some(500));
        // The same with budget to spare, as when other communities leave
        // some: its own room is what's full.
        let (c, mut r) = rooms(10_000, 10_000, 0, 5_000);
        {
            let room = r.by.get_mut(&c).unwrap();
            room.discussion = 6_000;
            room.held = 10_000;
            room.talk_stays = 5_500;
        }
        assert!(r.ordinary_full(&c), "its room is full of what stays");
        assert!(take(&mut r, &c, 501, false).is_none());

        // With 2,000 that could go, a small record is fetched, and one
        // of 2,001 bytes is refused before anything goes for it.
        let (c, mut r) = rooms(10_000, 10_000, 0, 0);
        {
            let room = r.by.get_mut(&c).unwrap();
            room.discussion = 6_000;
            room.held = 10_000;
            room.talk_stays = 4_000;
        }
        assert!(!r.ordinary_full(&c));
        assert!(take(&mut r, &c, 2_001, false).is_none());
        assert_eq!(take(&mut r, &c, 2_000, false), Some(2_000));
    }

    /// `rooms`, with `copies` bytes of copies that may go for records.
    fn with_copies(
        room: u64,
        records: u64,
        essential: u64,
        left: u64,
        copies: u64,
    ) -> (CommunityId, RecordRooms) {
        let (c, mut r) = rooms(room, records, essential, left);
        r.by.get_mut(&c).unwrap().copies = copies;
        (c, r)
    }

    /// What `reserve` gives: none, or the bytes to remove first.
    fn take(r: &mut RecordRooms, c: &CommunityId, size: u64, essential: bool) -> Option<u64> {
        r.reserve(c, size, essential)
            .map(|a| a.removals.iter().map(|(_, n)| n).sum())
    }

    /// The reserve is a fifth of the room, inside it: ordinary records use
    /// all of the room, and an essential one takes back from them only up
    /// to the reserve. A room of 0 has no reserve. Room taken is counted at
    /// once, and given back if the record doesn't come in.
    #[test]
    fn the_reserve_is_a_fifth_of_the_room_and_inside_it() {
        let (c, mut r) = rooms(1_000, 900, 0, 100);
        assert_eq!(take(&mut r, &c, 101, false), None);
        assert_eq!(take(&mut r, &c, 100, false), Some(0));
        assert_eq!(take(&mut r, &c, 1, false), None, "the same room twice");
        r.unreserve(&c, 100, false);
        assert_eq!(take(&mut r, &c, 100, false), Some(0));
        // Full of ordinary records: an essential one makes room.
        let (c, mut r) = rooms(1_000, 1_000, 100, 0);
        assert_eq!(take(&mut r, &c, 101, true), None);
        assert_eq!(take(&mut r, &c, 100, true), Some(100));
        // The reserve all essential: nothing more.
        let (c, mut r) = rooms(1_000, 1_000, 200, 0);
        assert_eq!(take(&mut r, &c, 1, true), None);
        // A room of 0: nothing at all.
        let (c, mut r) = rooms(0, 0, 0, 1_000);
        assert_eq!(take(&mut r, &c, 1, true), None);
        assert_eq!(take(&mut r, &c, 1, false), None);
        // The budget left counts too, though the room has it.
        let (c, mut r) = rooms(1_000, 0, 0, 50);
        assert_eq!(take(&mut r, &c, 60, false), None);
        assert_eq!(take(&mut r, &c, 60, true), Some(10));
        // A community given no room takes only from what's left.
        let (_, mut r) = rooms(1_000, 0, 0, 50);
        let other = CommunityId::from_bytes([2; 32]);
        assert_eq!(take(&mut r, &other, 51, true), None);
        assert_eq!(take(&mut r, &other, 50, true), Some(0));
        assert_eq!(r.left, 0);
    }

    /// What a copy leaves is room for what comes next, in the same round.
    /// A community has 100,000 bytes and holds as many: 10,000 of records,
    /// half of them talk, and the rest copies. A reply comes and a copy of
    /// 30,000 goes for it. The next replies fit in what that left, and an
    /// ordinary record too; then one that didn't come in gives its room
    /// back, and talk that goes leaves its own.
    ///
    /// Before this the copy's bytes stayed in `held`, so nothing was free
    /// for talk until the next round, and a copy went for every reply of a
    /// pull.
    #[test]
    fn what_a_copy_leaves_is_free_for_the_talk_that_comes_next() {
        let (c, mut r) = with_copies(100_000, 10_000, 0, 0, 90_000);
        {
            let room = r.by.get_mut(&c).unwrap();
            room.held = 100_000;
            room.discussion = 5_000;
        }
        let whole = |r: &RecordRooms| assert_eq!(r.by[&c].held + r.left, 100_000);
        let (room, short) = r.reserve_talk(&c, 500, 7).unwrap();
        assert_eq!((room.free, short, room.as_of), (0, 500, Some(7)));
        r.copies_settled(&c, 0, 30_000);
        r.settled(short);
        whole(&r);
        assert_eq!((r.left, r.by[&c].copies), (29_500, 60_000));

        let (room, short) = r.reserve_talk(&c, 500, 8).unwrap();
        assert_eq!((room.free, short, room.as_of), (29_500, 0, Some(8)));
        whole(&r);
        // An ordinary record takes from the same room, and one that needs
        // more than there is counts on a copy, which goes whole.
        assert!(r.reserve(&c, 9_000, false).unwrap().copies.is_empty());
        whole(&r);
        let a = r.reserve(&c, 25_000, false).unwrap();
        assert_eq!(a.copies, vec![(c, 5_000)]);
        whole(&r);
        r.copies_settled(&c, 5_000, 20_000);
        r.settled(a.short);
        whole(&r);
        assert_eq!(r.reserve_talk(&c, 100, 9).unwrap().0.free, 15_000);
        // The last didn't come in, and 400 bytes of talk went.
        r.unreserve(&c, 100, false);
        r.talk_gave(&c, 100);
        r.freed(&c, 400);
        r.talk_gave(&c, 400);
        whole(&r);
        assert_eq!((r.left, r.by[&c].discussion), (15_400, 5_600));
    }

    /// Records come before copies (ADR 0047, amended 2026-12-11): with
    /// the budget short, a record that fits its room takes what it lacks
    /// from the community's copies. They count as gone until it settles,
    /// so two records can't count on the same bytes; what went past what
    /// was promised is free again, as copies go whole; and the copies a
    /// record that didn't come in counted on come back.
    #[test]
    fn records_take_room_from_copies() {
        let (c, mut r) = with_copies(1_000, 100, 0, 0, 300);
        let a = r.reserve(&c, 50, false).unwrap();
        assert_eq!(a.copies, vec![(c, 50)]);
        assert!(a.removals.is_empty());
        assert_eq!((r.by[&c].copies, r.left), (250, 0));
        // A whole copy of 200 went for it: 150 more is free.
        r.copies_settled(&c, 50, 200);
        assert_eq!((r.by[&c].copies, r.left), (100, 150));
        let a = r.reserve(&c, 100, false).unwrap();
        assert!(a.copies.is_empty(), "free room first");
        assert_eq!(r.left, 50);
        // Past the budget left and the copies: passed over.
        assert!(r.reserve(&c, 151, false).is_none());
        // One that didn't come in gives back the copies it counted on.
        let a = r.reserve(&c, 150, false).unwrap();
        assert_eq!(a.copies, vec![(c, 100)]);
        r.unreserve(&c, 150, false);
        r.copies_settled(&c, 100, 0);
        assert_eq!((r.by[&c].copies, r.left), (100, 50));

        // Records past their room: copies don't make room for an ordinary
        // one; an essential one removes records, which free the budget
        // too, and copies make the rest.
        let (c, mut r) = with_copies(1_000, 990, 0, 0, 500);
        assert!(r.reserve(&c, 20, false).is_none());
        let a = r.reserve(&c, 30, true).unwrap();
        assert_eq!((a.copies, a.removals), (vec![(c, 10)], vec![(c, 20)]));

        // The owner's own: copies, then others' records, without the
        // reserve.
        let (c, mut r) = with_copies(1_000, 500, 0, 0, 30);
        assert!(r.reserve(&c, 50, false).is_none());
        let a = r.reserve_own(&c, 50).unwrap();
        assert_eq!((a.copies, a.removals), (vec![(c, 30)], vec![(c, 20)]));
        assert!(a.own);
        let (c, mut r) = with_copies(1_000, 1_000, 200, 0, 30);
        let a = r.reserve_own(&c, 50).unwrap();
        assert!(a.copies.is_empty());
        assert_eq!(a.removals, vec![(c, 50)]);
    }
}
