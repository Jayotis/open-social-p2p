//! Fetching a page of discussion: the replies a peer lists that this node
//! lacks, what those lack in turn, and how each is stored (ADR 0049, 6.0d
//! and 6.0f, amended 2026-12-30).
//!
//! A reply is held only with the one it's under and with its author's
//! declaration. One that comes before those are here lacks them, and the
//! node fetches them from the peer that listed it: the declaration, the
//! vouchers its basis names, and the path above it up to the first reply
//! that's held. What the node decides about a list's entries it doesn't
//! decide about these: a newcomer's reply it let go, or passes by in every
//! list, is fetched when another needs it above itself.
//!
//! **Where it is meanwhile** ([`Hand`]). With room that nothing uses it
//! waits in the store. With none it's kept in hand, in memory, while the
//! page is read, and takes nobody's place: what made way for it would have
//! gone for nothing if one of the things it lacks finds no room, and the
//! next list would bring that back. Whatever else came and isn't stored
//! stays in hand as well, so that nothing is fetched a second time for a
//! reply that turns out to need it.
//!
//! **How it's stored.** Once all of it has come, together: the reply, what
//! was missing above it and their authors' declarations, or none of them
//! (`db::community_line`, which says in whose room). If the peer doesn't
//! send all of that, none of it is stored either, and the reply is passed
//! by in this peer's list: a peer holds what's above the replies it lists.
//!
//! **What isn't decided waits in the store,** in room made for it as for a
//! newcomer's reply: one that names a voucher this node hasn't walked, and
//! one with such a reply above it. Until that's decided nothing of it can
//! be stored, and a round decides it. What it needs above itself is taken
//! as any reply's is. If one of that finds no room, it isn't let go for
//! it: it waits within its 20 minutes, and the path is asked for again
//! once all of it is decided.

use std::collections::{HashMap, HashSet, hash_map::Entry};

use anyhow::{Result, anyhow, bail, ensure};
use osp_proto::{
    CommunityBody, ObjectId, Payload, SignedObject,
    community::{CommunityRequest, CommunityResponse, HeldRecord, MAX_GET_IDS, MAX_THREAD_PAGE},
};
use tracing::debug;

use crate::{
    community::{Pull, Pulled, Received, Sent, Unsettled, as_listed, under},
    community_room_again::FullOf,
    db::{
        community_behind,
        community_line::{Above, LineCame, LineFor, StandsOn},
        now_ms,
    },
    standing_events::AskedAs,
};

/// Why what came with a line isn't held: it isn't of it by what was signed.
const NOT_OF_IT: &str = "no reply that's held with it names it";
/// Why what came for another reply isn't held: that one isn't.
const FOR_NOTHING: &str = "the reply it was fetched for isn't held";

/// A reply in hand.
struct InHand {
    sent: Sent,
    /// The one it's under, by what was signed.
    under: Option<ObjectId>,
    /// It was listed, and could be stored but for what it lacks.
    lacks: bool,
    /// The event log says it's in hand, and not yet what became of it.
    open: bool,
}

impl InHand {
    fn new(sent: Sent, lacks: bool) -> InHand {
        InHand {
            under: under(&sent.obj),
            sent,
            lacks,
            open: lacks,
        }
    }
}

/// What came while a page of a list is read and isn't stored, so that
/// nothing is fetched twice for the replies that need it.
#[derive(Default)]
pub(crate) struct Hand {
    /// Replies: those that lack something and have no room to wait in,
    /// those that wait in the store, and those that weren't taken.
    replies: HashMap<ObjectId, InHand>,
    /// Those that lack something, in the order they came, and how many of
    /// them what they lack was asked for.
    lacking: Vec<ObjectId>,
    looked: usize,
    /// Their authors' declarations.
    declarations: HashMap<ObjectId, Sent>,
    /// What was asked for as what one of them names, come or not.
    asked: HashSet<ObjectId>,
    /// Replies refused whatever is under them: by their own limits, or for
    /// want of a member's room.
    always: HashSet<ObjectId>,
    /// Replies refused above another in their own part, or under one that
    /// was. Above a member's answer they may come in yet.
    alone: HashSet<ObjectId>,
}

impl Hand {
    /// The reply `id`, if it's in hand.
    pub(crate) fn of(&self, id: &ObjectId) -> Option<&SignedObject> {
        self.replies.get(id).map(|held| &held.sent.obj)
    }

    /// Keeps `sent`, a reply that was looked at and isn't stored. `lacks`:
    /// it's to be stored once what it lacks has come.
    pub(crate) fn keep(&mut self, sent: Sent, lacks: bool) {
        let id = sent.obj.id();
        if lacks {
            self.lacking.push(id);
        }
        let sent = Sent {
            again: true,
            ..sent
        };
        self.replies.insert(id, InHand::new(sent, lacks));
    }

    /// Keeps `sent`, a declaration that found no room.
    pub(crate) fn keep_declaration(&mut self, sent: Sent) {
        let sent = Sent {
            again: true,
            ..sent
        };
        self.declarations.insert(sent.obj.id(), sent);
    }

    /// Whether `id` is in hand and to be stored once what it lacks has
    /// come.
    fn lacks(&self, id: &ObjectId) -> bool {
        self.replies.get(id).is_some_and(|held| held.lacks)
    }

    /// The replies that lack something, in the order they came. If the
    /// reading ends here, the list has to offer them again.
    pub(crate) fn lacking(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.lacking.iter().copied().filter(|id| self.lacks(id))
    }

    /// Nothing more is to be done for the reply `id` by itself.
    fn settled(&mut self, id: &ObjectId) {
        if let Some(held) = self.replies.get_mut(id) {
            held.lacks = false;
        }
    }
}

/// The path above a reply, as far as this node lacks it.
#[derive(Default)]
struct Path {
    /// From the far end down.
    ids: Vec<ObjectId>,
    /// What the peer's list of it said of those it was asked for.
    entries: HashMap<ObjectId, HeldRecord>,
    /// The reply it was read up to, if that's one this page couldn't
    /// bring in.
    refused: Option<ObjectId>,
}

pub(crate) fn is_declaration(obj: &SignedObject) -> bool {
    matches!(
        obj.stored_payload(),
        Ok(Payload::Community(record)) if matches!(record.body, CommunityBody::Participation(_))
    )
}

fn json_bytes(obj: &SignedObject) -> Result<u64> {
    Ok(serde_json::to_string(obj)?.len() as u64)
}

impl Pull<'_> {
    /// Fetches the records of discussion that `entries` name, as listed or
    /// of a thread the owner opened (`asked_as`), and what those that come
    /// lack besides the replies they're under. Those that lack the one
    /// they're under are completed once the whole page has come
    /// ([`Pull::complete`]).
    ///
    /// A reply lacks its author's declaration, which a node asks for once
    /// the reply has named it (6.2). So that a page's replies by an author
    /// this node holds nothing from don't all wait at once, the oldest of
    /// each such author comes first, with what it lacks. The rest then
    /// find the declaration here.
    pub(crate) async fn fetch_talk(
        &self,
        asked_as: AskedAs,
        entries: &[&HeldRecord],
        hints: &HashMap<ObjectId, &HeldRecord>,
        pulled: &mut Pulled,
        left: &mut Unsettled,
    ) -> Result<()> {
        let mut heard = HashMap::new();
        let (mut first, mut rest) = (Vec::new(), Vec::new());
        for entry in entries.iter().copied() {
            let unheard = match entry.author.filter(|_| entry.kind == "reply") {
                Some(author) => match heard.entry(author) {
                    Entry::Occupied(_) => false,
                    Entry::Vacant(new) => {
                        !*new.insert(self.core.db.discussion_heard(self.community, &author)?)
                    }
                },
                None => false,
            };
            match unheard {
                true => first.push(entry),
                false => rest.push(entry),
            }
        }
        if let Err(e) = self
            .fetch_entries(asked_as, &first, hints, pulled, left)
            .await
        {
            left.held_back.extend(rest.iter().map(|entry| entry.id));
            return Err(e);
        }
        self.fetch_entries(asked_as, &rest, hints, pulled, left)
            .await
    }

    /// `entries` in that order, a request at a time. A page of a list can
    /// be a thousand of them, and what this node's store would take of
    /// newcomers' talk changes as they come: so of a list it's asked again
    /// before each request ([`Pull::past_level`]). What's asked for before
    /// an error ends it is settled, and the rest is held back.
    async fn fetch_entries(
        &self,
        asked_as: AskedAs,
        entries: &[&HeldRecord],
        hints: &HashMap<ObjectId, &HeldRecord>,
        pulled: &mut Pulled,
        left: &mut Unsettled,
    ) -> Result<()> {
        let mut rest = entries.iter();
        while rest.len() > 0 {
            let full = match asked_as {
                AskedAs::List => self.core.newcomers_full_in(self.community)?,
                _ => None,
            };
            let (mut asked, mut passed) = (Vec::new(), Vec::new());
            while asked.len() < MAX_GET_IDS
                && let Some(entry) = rest.next()
            {
                let why = match &full {
                    Some(of) => self.past_level(entry, of)?,
                    None => None,
                };
                match why {
                    Some(why) => passed.push((entry.id, why)),
                    None => asked.push(entry.id),
                }
            }
            if !passed.is_empty() {
                pulled.passed_by += passed.len();
                self.core.db.newcomers_passed_by(self.community)?;
                #[cfg(feature = "sim")]
                self.core.log_passed_by(self.community, self.peer, passed);
            }
            let fetched = match self.fetch(asked_as, &asked, hints, pulled, left).await {
                Ok(()) => self.fetch_evidence(pulled, left).await,
                Err(e) => Err(e),
            };
            if let Err(e) = fetched {
                left.held_back.extend(rest.map(|entry| entry.id));
                return Err(e);
            }
        }
        Ok(())
    }

    /// Whether the reply `entry` names is passed by in this peer's list
    /// while newcomers hold their tenth of the room, and why (6.0f, amended
    /// 2026-12-30): a newcomer's reply this node's store would refuse,
    /// held against what the node has of its author and of the others now.
    /// Or, with nothing free, one its entry gives no author or no date of,
    /// which the store can't be asked of. Fetched, the first would be
    /// refused, or take the place of one that the next list offers.
    pub(crate) fn past_level(
        &self,
        entry: &HeldRecord,
        full: &FullOf,
    ) -> Result<Option<&'static str>> {
        if entry.kind != "reply" {
            return Ok(None);
        }
        let (Some(author), Some(published_ms)) = (entry.author, entry.published_ms) else {
            return Ok(full.pressed.then_some("no_hint"));
        };
        let refused = self.core.db.discussion_would_refuse(
            self.community,
            &author,
            published_ms,
            &entry.id,
            &full.room,
            &self.core.signer.identity(),
            now_ms(),
        )?;
        Ok(refused.then_some("past_level"))
    }

    /// Fetches what the replies that came so far lack besides the ones
    /// they're under, from the peer that sent them (§2.3, step 3): their
    /// authors' declarations, and the vouchers their bases name. Then
    /// stores those in hand that lack nothing else.
    async fn fetch_evidence(&self, pulled: &mut Pulled, left: &mut Unsettled) -> Result<()> {
        let db = &self.core.db;
        let new: Vec<ObjectId> = left.hand.lacking[left.hand.looked..].to_vec();
        left.hand.looked = left.hand.lacking.len();
        let lacking: Vec<&InHand> = new
            .iter()
            .filter_map(|id| left.hand.replies.get(id))
            .collect();
        let under: HashSet<ObjectId> = lacking.iter().filter_map(|held| held.under).collect();
        let lacking: Vec<&SignedObject> = lacking.iter().map(|held| &held.sent.obj).collect();
        let named = db.lacked(&[], &lacking)?;
        let named = named.into_iter().filter(|id| !under.contains(id));
        let (mut wanted, mut here) = (Vec::new(), Vec::new());
        for id in std::mem::take(&mut left.missing) {
            // It came for one that was in hand, and another waits for it.
            match left.hand.declarations.remove(&id) {
                Some(sent) => here.push(sent),
                None => wanted.push(id),
            }
        }
        let none = HashMap::new();
        self.take_in(AskedAs::Needed, here, &none, pulled, left)?;
        let mut asked = Vec::new();
        for id in wanted.into_iter().chain(named) {
            if !left.hand.declarations.contains_key(&id)
                && !db.community_has(&id)?
                && left.hand.asked.insert(id)
            {
                asked.push(id);
            }
        }
        let came = self.get_all(AskedAs::Needed, &asked, pulled).await?;
        let mut taken = Vec::new();
        for sent in came {
            // A declaration is taken by itself only as the evidence of a
            // reply that waits in the store (change 8).
            match is_declaration(&sent.obj) && !db.community_awaited(&sent.obj.id())? {
                true => self.declaration_came(sent, &mut left.hand),
                false => taken.push(sent),
            }
        }
        self.take_in(AskedAs::Needed, taken, &none, pulled, left)?;
        // What those that came wait for in turn is for the next round.
        left.missing.clear();
        for id in new {
            let Some(InHand { sent, .. }) = left.hand.replies.get(&id) else {
                continue;
            };
            let lacks = db.lacked(&[], &[&sent.obj])?;
            if lacks
                .iter()
                .all(|id| left.hand.declarations.contains_key(id))
            {
                let stands = self.in_hand_stands_on(sent)?;
                let came = self.store_line(id, line_for(stands), &[id], pulled, left)?;
                if let LineCame::Refused(_, why) = came {
                    self.refused(&id, why, pulled, left)?;
                }
            }
        }
        Ok(())
    }

    /// The declaration `sent`, which a reply in hand names, has come: it's
    /// kept until that reply is stored. Its signature is checked now, as
    /// any record's is when it comes. If it's bad the reply lacks it, and
    /// what came in the same answer is no work of this peer's.
    fn declaration_came(&self, sent: Sent, hand: &mut Hand) {
        if let Err(e) = self.core.verify_received(&sent.obj) {
            sent.answer.had_a_bad_record();
            self.log_sent(&sent, &sent.obj, &Err(e));
            return;
        }
        hand.declarations.insert(sent.obj.id(), sent);
    }

    /// The replies of the page `listed` that aren't stored since the one
    /// they're under isn't here: the path above each is read and what's
    /// lacked of it fetched, in place of asking for one missing parent a
    /// round (ADR 0049, 6.0f). `again`: whether a record was here before
    /// this peer listed it now. One that still waits from an earlier round
    /// is tried again, while the pull has `pages` of `path` left.
    ///
    /// What's in hand after that and lacks something is passed by in this
    /// list, and offered again once there's room.
    pub(crate) async fn complete(
        &self,
        listed: &[HeldRecord],
        again: impl Fn(&ObjectId) -> bool,
        pages: &mut usize,
        pulled: &mut Pulled,
        left: &mut Unsettled,
    ) -> Result<()> {
        let db = &self.core.db;
        for entry in listed {
            if left.hand.lacks(&entry.id) || db.community_waits_under(&entry.id)?.is_some() {
                self.fetch_path(entry, again(&entry.id), pages, pulled, left)
                    .await?;
            }
        }
        self.fetch_evidence(pulled, left).await?;
        let mut newcomers = false;
        for id in left.hand.lacking() {
            newcomers |= self.in_hand_stands_on(&left.hand.replies[&id].sent)? != StandsOn::Member;
            pulled.passed_by += 1;
        }
        if newcomers {
            self.core.newcomers_left_out(self.community)?;
        }
        self.log_ends(left, Received::NoRoom { essential: false });
        Ok(())
    }

    /// Logs what became of the replies that are in hand as a page ends:
    /// of those that were to be stored once what they lack had come,
    /// `became`. The others came for a reply that isn't held either.
    pub(crate) fn log_ends(&self, left: &mut Unsettled, became: Received) {
        for held in left.hand.replies.values_mut().filter(|held| held.open) {
            let became = match held.lacks {
                true => became.clone(),
                false => Received::NotHeld { why: FOR_NOTHING },
            };
            self.log_sent(&held.sent, &held.sent.obj, &Ok(became));
            held.open = false;
        }
    }

    /// What the reply `sent`, which is in hand, stands on. One that came
    /// with its author's delete lends nothing to those above it.
    fn in_hand_stands_on(&self, sent: &Sent) -> Result<StandsOn> {
        match &sent.delete {
            Some(_) => Ok(StandsOn::Other),
            None => self
                .core
                .db
                .sent_stands_on(&sent.obj, sent.beside.is_some()),
        }
    }

    /// Reads the path above the listed reply `entry`, which lacks the one
    /// it's under, and stores it with what this node lacks of that, all of
    /// it or nothing (the module's rules). The entries' hints pass nothing
    /// by: context is taken whatever its date.
    ///
    /// A path not read to a held reply or its end within the pull's
    /// `pages` isn't fetched. One whose path came whole and was refused
    /// doesn't wait on: it can't be completed from this list, so it goes at
    /// once, as a reply with no room for itself does. Left waiting, it held
    /// the list for its 20 minutes, and its path was fetched again every
    /// round.
    async fn fetch_path(
        &self,
        entry: &HeldRecord,
        again: bool,
        pages: &mut usize,
        pulled: &mut Pulled,
        left: &mut Unsettled,
    ) -> Result<()> {
        let db = &self.core.db;
        let record = entry.id;
        let in_hand = left.hand.lacks(&record);
        let stands = match in_hand {
            true => Some(self.in_hand_stands_on(&left.hand.replies[&record].sent)?),
            false => db.stands_on(&record)?,
        };
        let Some(stands) = stands else {
            return Ok(());
        };
        // It can't be stored before that's decided, with or without the
        // path above it.
        if again && stands == StandsOn::Undecided {
            return Ok(());
        }
        // The store is asked of it once more, as before it was fetched:
        // what came since may have settled that it has no place.
        if in_hand
            && stands == StandsOn::Other
            && let Some(mut full) = self.core.newcomers_full_in(self.community)?
        {
            full.room.looked_for = self.looks;
            if self.past_level(entry, &full)?.is_some() {
                return Ok(());
            }
        }
        let Some(path) = self.read_path(record, stands, pages, pulled, left).await? else {
            // A member's waits for the next pull's pages. A newcomer's is
            // owed no room to wait in.
            if in_hand && stands == StandsOn::Member {
                self.wait_here(&record, pulled, left)?;
            }
            return Ok(());
        };
        let which = match path.refused {
            Some(refused) => refused,
            None => match self.fetch_line(record, stands, &path, pulled, left).await? {
                LineCame::Stored { .. } => return Ok(()),
                // The peer doesn't send all of it: it can't be completed
                // from this list, now or later.
                LineCame::Lacks => {
                    if stands != StandsOn::Undecided
                        && self.core.let_waiting_go(self.community, &record)?
                    {
                        pulled.passed_by += 1;
                    }
                    return Ok(());
                }
                LineCame::Undecided => {
                    self.take_apart(&path, pulled, left)?;
                    if left.hand.lacks(&record) {
                        self.wait_here(&record, pulled, left)?;
                    }
                    return Ok(());
                }
                LineCame::Refused(which, why) => {
                    self.refused(&which, why, pulled, left)?;
                    which
                }
            },
        };
        // It would be refused above any other reply too, and with it what's
        // below it. What's above it wasn't. The reply itself may be needed
        // above another yet, if it was refused by its own date.
        let below = match path.ids.iter().position(|id| *id == which) {
            Some(at) => &path.ids[at..],
            None if path.refused.is_some() => &path.ids[..],
            None => &[],
        };
        let hand = &mut left.hand;
        let known = match stands {
            StandsOn::Member => &mut hand.always,
            _ => &mut hand.alone,
        };
        known.extend(below);
        if stands == StandsOn::Member || (stands == StandsOn::Other && which != record) {
            known.insert(record);
        }
        // Not yet if it may turn out to be a member's answer, which lends
        // the path its room. Unless even that wouldn't do.
        if stands == StandsOn::Undecided && !hand.always.contains(&which) {
            return Ok(());
        }
        for id in below.iter().chain([&record]) {
            if self.core.let_waiting_go(self.community, id)? {
                pulled.passed_by += 1;
            }
        }
        Ok(())
    }

    /// The path above `record`, nearest first, until a reply this node
    /// holds, one that's known not to come in, or the path's end. Read by
    /// what the replies that are here signed, in hand or waiting, and from
    /// there on from this peer, a page at a time. None if that takes more
    /// than the pull's `pages`.
    async fn read_path(
        &self,
        record: ObjectId,
        stands: StandsOn,
        pages: &mut usize,
        pulled: &mut Pulled,
        left: &Unsettled,
    ) -> Result<Option<Path>> {
        let db = &self.core.db;
        let hand = &left.hand;
        let known = |id: &ObjectId| {
            hand.always.contains(id) || (stands != StandsOn::Member && hand.alone.contains(id))
        };
        // What the reply `id` is under, if that isn't stored. None too if
        // `id` isn't here.
        let above = |id: &ObjectId| -> Result<Option<ObjectId>> {
            let Some(held) = hand.replies.get(id) else {
                return db.community_waits_under(id);
            };
            match held.under {
                Some(parent) if !db.community_stored(&parent)? => Ok(Some(parent)),
                _ => Ok(None),
            }
        };
        let mut path = Path::default();
        let mut from = record;
        // Whether `from` is here, so that what it signed says what's next.
        let mut here = true;
        while here {
            let Some(id) = above(&from)? else {
                path.ids.reverse();
                return Ok(Some(path));
            };
            if known(&id) {
                path.refused = Some(id);
                path.ids.reverse();
                return Ok(Some(path));
            }
            here = hand.replies.contains_key(&id) || db.community_pending(&id)?;
            if here {
                path.ids.push(id);
                from = id;
            }
        }
        loop {
            if *pages == 0 {
                return Ok(None);
            }
            *pages -= 1;
            pulled.path_pages += 1;
            let req = CommunityRequest::Path {
                community: *self.community,
                record: from,
            };
            let CommunityResponse::Ids { records, more, .. } = self.ask(&req).await? else {
                bail!("it answered `path` with something else");
            };
            ensure!(
                records.len() <= MAX_THREAD_PAGE,
                "it listed more of a path than a page holds"
            );
            pulled.listed += records.len();
            let mut met = records.is_empty();
            for r in records {
                if db.community_stored(&r.id)? {
                    met = true;
                    break;
                }
                // An ID is the hash of bytes that hold its parent's, so
                // an honest path names no record twice.
                ensure!(
                    r.id != record && !path.ids.contains(&r.id),
                    "it listed a record twice in one path"
                );
                // The page fetched the path from here up already, and a
                // record of it was refused: it isn't read or fetched again.
                if known(&r.id) {
                    path.refused = Some(r.id);
                    met = true;
                    break;
                }
                from = r.id;
                path.ids.push(r.id);
                path.entries.insert(r.id, r);
            }
            if met || !more {
                break;
            }
        }
        path.ids.reverse();
        Ok(Some(path))
    }

    /// Fetches what isn't here of `path`, with the declarations its
    /// replies' authors stand on, and has the store take it with `record`
    /// under it, which stands on `stands`: together, or none of it.
    async fn fetch_line(
        &self,
        record: ObjectId,
        stands: StandsOn,
        path: &Path,
        pulled: &mut Pulled,
        left: &mut Unsettled,
    ) -> Result<LineCame> {
        let db = &self.core.db;
        let mut ids = Vec::new();
        for id in &path.ids {
            if !left.hand.replies.contains_key(id) && !db.community_pending(id)? {
                ids.push(*id);
            }
        }
        for sent in self.get_all(AskedAs::Path, &ids, pulled).await? {
            let id = sent.obj.id();
            let as_said = |entry| as_listed(entry, &sent.obj);
            if path.entries.get(&id).is_none_or(as_said) {
                pulled.fetched += usize::from(sent.delete.is_some());
                left.hand.replies.insert(id, InHand::new(sent, false));
            } else {
                self.not_as_listed(&sent, pulled);
            }
        }
        // One that isn't decided can't be stored with it.
        let mut line = path.ids.clone();
        if stands != StandsOn::Undecided {
            line.push(record);
        }
        let (waiting, here) = self.of_line(&line, left)?;
        let mut lacks = Vec::new();
        for id in db.lacked(&waiting, &here)? {
            if !line.contains(&id)
                && !left.hand.declarations.contains_key(&id)
                && left.hand.asked.insert(id)
            {
                lacks.push(id);
            }
        }
        // A voucher is taken by itself, and is walked in the next round.
        let mut vouchers = Vec::new();
        for sent in self.get_all(AskedAs::Needed, &lacks, pulled).await? {
            match is_declaration(&sent.obj) {
                true => self.declaration_came(sent, &mut left.hand),
                false => vouchers.push(sent),
            }
        }
        self.take_in(AskedAs::Needed, vouchers, &HashMap::new(), pulled, left)?;
        let Some(lowest) = line.last().copied() else {
            return Ok(LineCame::Lacks);
        };
        self.store_line(lowest, line_for(stands), &line, pulled, left)
    }

    /// Of the replies `line`, those that wait in the store, and the others
    /// that are in hand.
    fn of_line<'h>(
        &self,
        line: &[ObjectId],
        left: &'h Unsettled,
    ) -> Result<(Vec<ObjectId>, Vec<&'h SignedObject>)> {
        let (mut waiting, mut here) = (Vec::new(), Vec::new());
        for id in line {
            if self.core.db.community_pending(id)? {
                waiting.push(*id);
            } else if let Some(held) = left.hand.replies.get(id) {
                here.push(&held.sent.obj);
            }
        }
        Ok((waiting, here))
    }

    /// Asks for `ids` until each has come or been passed by, and takes
    /// nothing in.
    async fn get_all(
        &self,
        asked_as: AskedAs,
        ids: &[ObjectId],
        pulled: &mut Pulled,
    ) -> Result<Vec<Sent>> {
        let mut all = Vec::new();
        let mut rest = ids;
        while !rest.is_empty() {
            let (came, settled) = self.get(asked_as, rest, pulled).await?;
            all.extend(came);
            rest = &rest[settled..];
        }
        Ok(all)
    }

    /// Has the store take the replies `line`, from the top down to
    /// `lowest`, with the declarations in hand that they name: all of it
    /// or nothing, in the room the budget has for what's in hand. Those
    /// that wait there already are found by it.
    ///
    /// What's stored is logged and out of hand. The rest stays in hand,
    /// and what came only now is logged as that; the caller says what
    /// became of the one that was refused ([`Pull::refused`]).
    fn store_line(
        &self,
        lowest: ObjectId,
        line_for: LineFor,
        line: &[ObjectId],
        pulled: &mut Pulled,
        left: &mut Unsettled,
    ) -> Result<LineCame> {
        let db = &self.core.db;
        let (waiting, here) = self.of_line(line, left)?;
        let named = db.lacked(&waiting, &here)?;
        let came: Vec<ObjectId> = here.iter().map(|obj| obj.id()).collect();
        let mut size = 0;
        let mut sent = HashMap::new();
        for id in &came {
            let of = &left.hand.replies[id].sent;
            size += json_bytes(&of.obj)?;
            if let Some(beside) = &of.beside {
                size += beside.bytes()?;
            }
            if let Some(delete) = &of.delete {
                size += json_bytes(delete)?;
            }
            let above = Above {
                obj: of.obj.clone(),
                beside: of.beside.clone(),
                delete: of.delete.clone(),
            };
            sent.insert(*id, above);
        }
        let mut evidence = Vec::new();
        for id in &named {
            if let Some(declaration) = left.hand.declarations.get(id) {
                size += json_bytes(&declaration.obj)?;
                evidence.push(declaration.obj.clone());
            }
        }
        let end = self.receive_line(&lowest, line_for, sent, &evidence, size)?;
        let hand = &mut left.hand;
        if let LineCame::Stored { woke } = end {
            pulled.stored += woke;
            let replies = came
                .iter()
                .filter_map(|id| hand.replies.remove(id))
                .map(|held| held.sent);
            self.line_stored(replies.collect(), pulled)?;
            let declarations = named.iter().filter_map(|id| hand.declarations.remove(id));
            self.line_stored(declarations.collect(), pulled)?;
            return Ok(end);
        }
        let refused = match &end {
            LineCame::Refused(id, _) => Some(*id),
            _ => None,
        };
        let replies = came
            .iter()
            .filter(|id| refused != Some(**id))
            .filter_map(|id| Some((*id, &hand.replies.get(id)?.sent)));
        let declarations = named
            .iter()
            .filter_map(|id| Some((*id, hand.declarations.get(id)?)));
        let mut fresh = Vec::new();
        for (id, sent) in replies.chain(declarations) {
            if !sent.again {
                let missing = Vec::new();
                self.log_sent(sent, &sent.obj, &Ok(Received::NoRoomToWait { missing }));
                fresh.push(id);
            }
        }
        for id in fresh {
            if let Some(held) = hand.replies.get_mut(&id) {
                held.sent.again = true;
                held.open = true;
            } else if let Some(declaration) = hand.declarations.get_mut(&id) {
                declaration.again = true;
            }
        }
        Ok(end)
    }

    /// Puts `sent` and `evidence`, `size` bytes, through the store as the
    /// line up from `lowest`. A community that hasn't been given room has
    /// none that the store could make by discussion's rules: then each is
    /// taken by itself, as if something of it weren't decided.
    fn receive_line(
        &self,
        lowest: &ObjectId,
        line_for: LineFor,
        sent: HashMap<ObjectId, Above>,
        evidence: &[SignedObject],
        size: u64,
    ) -> Result<LineCame> {
        let Some(gate) = self.core.gate_talk(self.community, size, false) else {
            return Ok(LineCame::Undecided);
        };
        let Some(mut admission) = gate.admission() else {
            return Ok(LineCame::Undecided);
        };
        if let Some(room) = &mut admission.discussion {
            room.looked_for = self.looks;
        }
        let taken = self.core.db.receive_line(
            self.community,
            lowest,
            line_for,
            sent,
            evidence,
            size,
            self.peer,
            now_ms(),
            |o| self.core.verify_received(o),
            &admission,
        );
        let (end, admitted) = match taken {
            Ok((end, admitted)) => (Ok(end), Ok(admitted)),
            Err(e) => (Err(e), Err(anyhow!("the line wasn't stored"))),
        };
        self.core.settle(&gate, &admitted, true)?;
        end
    }

    /// Counts and logs `came`, of a line that's stored.
    fn line_stored(&self, came: Vec<Sent>, pulled: &mut Pulled) -> Result<()> {
        for sent in came {
            let itself = (&sent.obj, sent.beside.as_ref());
            let delete = sent.delete.as_ref().map(|delete| (delete, None));
            for (obj, beside) in [itself].into_iter().chain(delete) {
                // One that isn't here isn't of the line by what was
                // signed.
                let held = self.core.db.community_stored(&obj.id())?;
                let became = match held {
                    true => Received::Stored { woke: 0 },
                    false => Received::NotHeld { why: NOT_OF_IT },
                };
                self.log_sent(&sent, obj, &Ok(became));
                if !held {
                    pulled.passed_by += 1;
                    continue;
                }
                pulled.stored += 1;
                self.carried(obj, beside, &sent.answer)?;
                self.core.author_heard(obj, self.peer, self.looks)?;
            }
        }
        self.core.db.credit_answers(now_ms())
    }

    /// The reply `id`, of a line that isn't stored, was refused for the
    /// reason `why`: nothing more is done for it by itself. If it's bad,
    /// nothing of the answer it came in counts, that of an earlier pull if
    /// it waited here since.
    fn refused(
        &self,
        id: &ObjectId,
        why: Result<Received>,
        pulled: &mut Pulled,
        left: &mut Unsettled,
    ) -> Result<()> {
        pulled.passed_by += usize::from(matches!(why, Ok(Received::NotHeld { .. })));
        debug!(
            id = %id.fmt_short(),
            ?why,
            "a reply that others may need, or its declaration, isn't taken"
        );
        left.hand.settled(id);
        if let Some(held) = left.hand.replies.get_mut(id) {
            if why.is_err() {
                held.sent.answer.had_a_bad_record();
            }
            self.log_sent(&held.sent, &held.sent.obj, &why);
            held.sent.again = true;
            held.open = false;
        } else if let Err(why) = &why {
            self.core.db.refused_while_waiting(id, why, now_ms())?;
        }
        Ok(())
    }

    /// Takes the replies of `path` that are in hand each by itself, as the
    /// context of the one under them, with the declarations they name: a
    /// round has to decide one of them before they can be stored together.
    /// From the far end down, so that each finds the one above it here or
    /// waiting.
    fn take_apart(&self, path: &Path, pulled: &mut Pulled, left: &mut Unsettled) -> Result<()> {
        let (waiting, here) = self.of_line(&path.ids, left)?;
        let named = self.core.db.lacked(&waiting, &here)?;
        let ids: Vec<ObjectId> = here.iter().map(|obj| obj.id()).collect();
        let replies = ids
            .iter()
            .filter_map(|id| left.hand.replies.remove(id))
            .map(|held| held.sent)
            .collect();
        let none = HashMap::new();
        self.take_in(AskedAs::Path, replies, &none, pulled, left)?;
        let declarations = named
            .iter()
            .filter_map(|id| left.hand.declarations.remove(id))
            .collect();
        self.take_in(AskedAs::Needed, declarations, &none, pulled, left)
    }

    /// Has the reply `id`, which is in hand, wait in the store all the
    /// same, in room made for it as for a newcomer's: what it lacks isn't
    /// decided yet, or takes more of this peer's pages than the pull has
    /// left.
    fn wait_here(&self, id: &ObjectId, pulled: &mut Pulled, left: &mut Unsettled) -> Result<()> {
        let Some(held) = left.hand.replies.remove(id) else {
            return Ok(());
        };
        let known = community_behind::known(&held.sent.obj);
        let received = self.core.db.look_for(&held.sent.answer, *id, known, || {
            self.core.receive_community_unlogged(
                &held.sent.obj,
                held.sent.beside.as_ref(),
                Some(self.peer),
                crate::db::community_budget::Needed::No,
                false,
                self.looks,
            )
        });
        self.log_sent(&held.sent, &held.sent.obj, &received);
        match received {
            Ok(Received::Stored { woke }) => pulled.stored += 1 + woke,
            // Its declaration may be in hand: the end of the page gives it
            // that.
            Ok(Received::Waiting { missing }) => {
                let missing = missing.into_iter().filter(|id| Some(*id) != held.under);
                left.missing.extend(missing);
            }
            Ok(Received::Dropped) => _ = left.held_back.insert(*id),
            _ => {}
        }
        left.hand.keep(held.sent, false);
        Ok(())
    }
}

/// What the line up from a reply that stands on `stands` is stored for.
fn line_for(stands: StandsOn) -> LineFor {
    match stands {
        StandsOn::Member => LineFor::Member,
        StandsOn::Other => LineFor::Itself,
        StandsOn::Undecided => LineFor::Another,
    }
}
