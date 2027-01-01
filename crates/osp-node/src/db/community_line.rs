//! Replies that are stored together or not at all (ADR 0049, 6.0d,
//! amended 2026-12-30).
//!
//! A reply is held only with the one it's under (6.0c) and with its
//! author's declaration (6.2). One that comes before those are here has
//! to wait for them, and what waits takes room. Taken from replies that
//! are stored, that room was given for nothing whenever what the reply
//! waited for found none: the reply went again, and the next list brought
//! back what had made way for it. So a reply that could be stored but for
//! what it needs takes nobody's place to wait. What it needs is fetched
//! first, and then all of it takes its room at once ([`Db::receive_line`]):
//! the replies above it that aren't here, from the top down, their
//! authors' declarations, and the reply itself. That's its line. If one of
//! them isn't taken, as when its author's day is full or there's no room
//! for all of it, none is, and nothing went for any.
//!
//! **In whose room** ([`LineFor`]). Above most replies each takes room in
//! its own part. It's needed whatever its date, so no newer reply of its
//! author's is held against it. The lowest is held against its author's
//! newer ones like any reply a list offers.
//!
//! **Above a member's answer** all of the line has room as the answer
//! does. When Kim, a member, answers Ned, a newcomer, and this node let
//! Ned's reply go or never took it, his may find no room as a newcomer's
//! while newcomers hold their tenth and more, and Kim's, which has room as
//! a member's, would go with it. So Ned's takes room as hers does, and
//! counts with the members' as long as her answer is held. That room is
//! lent on nobody's word:
//!
//! - **The answer is here, and checked.** Its signature is verified, and
//!   its own basis shows its author a recognized member at its date
//!   ([`StandsOn`]). While a voucher it names isn't decided yet, or one
//!   named by a reply that waits above it, it lends nothing. Nor does an
//!   answer its author took back.
//! - **To its own line only.** Each reply names the one it's under in what
//!   was signed. The line goes from the answer up to the first reply held
//!   here, or to the post, and what else a peer sent isn't of it.
//! - **Stored with it or not at all,** so no newcomer's reply is in the
//!   members' room without the member's reply under it.
//!
//! It's room and nothing else: each reply keeps its own basis, takes its
//! place of its author's day, and is no work to carry (6.0i).

use std::collections::{HashMap, HashSet, VecDeque};

use anyhow::{Context, Result, anyhow};
use iroh::EndpointId;
use osp_proto::{
    CommunityBody, ObjectId, Payload, SignedObject,
    community::CommunityId,
    reply::{ReplyFacts, Shown},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::{
    Db,
    community::{Came, Outcome, Ready, TakenUp, has_record, take_pending},
    community_budget::{Admission, Admitted, Freed, LetGo, Needed, TOMBSTONE_BYTES},
    community_discussion::{self, DiscussionRoom, Part, Wants, held},
    community_level, community_reading, community_replies, community_walk,
};
use crate::community::Received;

/// What a reply stands on, by its own basis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StandsOn {
    /// Its author was a recognized member at its date.
    Member,
    /// A newcomer's, one whose basis doesn't hold, one its author took
    /// back, or no reply.
    Other,
    /// A voucher it names isn't here, or its walk isn't done. Or, of a
    /// reply that waits here, that's so of one that waits above it.
    Undecided,
}

/// What a line is stored for, which says how it takes its room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineFor {
    /// Its lowest is a member's answer, checked: all of it takes room as
    /// that answer does.
    Member,
    /// Its lowest, anyone's.
    Itself,
    /// A reply that waits under its lowest and can't be stored yet.
    Another,
}

/// A reply of a line, as a peer sent it.
pub(crate) struct Above {
    pub obj: SignedObject,
    /// Its text.
    pub beside: Option<Came>,
    /// Its author's delete of it.
    pub delete: Option<SignedObject>,
}

/// What became of a line.
#[derive(Debug)]
pub(crate) enum LineCame {
    /// All of it is stored, and so are `woke` records that waited here:
    /// those of the line that did, and what waited for one of it.
    Stored { woke: usize },
    /// Nothing is: one of them isn't here.
    Lacks,
    /// Nothing is: one of them isn't decided yet.
    Undecided,
    /// Nothing is: this reply of the line isn't taken, for the reason
    /// beside it, which may be its declaration's or its delete's.
    Refused(ObjectId, Result<Received>),
}

/// A line that isn't stored: [`LineCame`] as what ends the taking in.
type Ends = std::result::Result<(), LineCame>;

/// One reply of the line on its way in.
struct Link {
    facts: ReplyFacts,
    obj: SignedObject,
    beside: Option<Came>,
    delete: Option<SignedObject>,
    from: Option<EndpointId>,
    arrived_ms: i64,
    /// It waited here, and wasn't sent now.
    waited: Option<Ready>,
}

impl Link {
    /// What it takes of a node's room, its text with it.
    fn bytes(&self) -> Result<u64> {
        let beside = self.beside.as_ref().map(Came::bytes).transpose()?;
        Ok(json_bytes(&self.obj)? + beside.unwrap_or(0))
    }
}

fn json_bytes(obj: &SignedObject) -> Result<u64> {
    Ok(serde_json::to_string(obj)?.len() as u64)
}

fn facts(obj: &SignedObject) -> Result<Option<ReplyFacts>> {
    Ok(match obj.stored_payload()? {
        Payload::Community(record) => ReplyFacts::of(obj.id(), &record),
        _ => None,
    })
}

/// What the reply `obj` stands on. `text`: it's here with its text.
pub(super) fn stands_on(tx: &Transaction, obj: &SignedObject, text: bool) -> Result<StandsOn> {
    let Some(r) = facts(obj)? else {
        return Ok(StandsOn::Other);
    };
    let Some(basis) = &r.basis else {
        return Ok(StandsOn::Other);
    };
    if !text || community_replies::taken_back(tx, &r)? {
        return Ok(StandsOn::Other);
    }
    let evidence = community_walk::evidence(tx, &r.community, basis)?;
    Ok(match r.standing(&evidence) {
        Shown::As(standing) if standing.member() => StandsOn::Member,
        Shown::As(_) | Shown::Fails(_) => StandsOn::Other,
        Shown::Unknown { .. } => StandsOn::Undecided,
    })
}

/// The record `id` as it waits here, and whether its text does with it.
fn waits_here(conn: &Connection, id: &ObjectId) -> Result<Option<(SignedObject, bool)>> {
    let row: Option<(String, bool)> = conn
        .prepare_cached("SELECT signed, beside IS NOT NULL FROM community_pending WHERE id = ?1")?
        .query_row(params![id.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    row.map(|(signed, text)| {
        let obj = serde_json::from_str(&signed).context("corrupt pending record")?;
        Ok((obj, text))
    })
    .transpose()
}

/// The delete by `r`'s author that waits here for it. Not one that carries
/// a proof, as only the delete of a placement does: that one is refused by
/// itself once `r` is here, and `r` isn't for its sake.
fn delete_here(conn: &Connection, r: &ReplyFacts) -> Result<Option<SignedObject>> {
    let waiting: Vec<String> = conn
        .prepare_cached(
            "SELECT p.signed FROM community_waits w
             JOIN community_pending p ON p.id = w.waiting WHERE w.missing = ?1",
        )?
        .query_map(params![r.id.to_string()], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for signed in waiting {
        let record = community_replies::parsed(&signed)?;
        let of_it = matches!(
            &record.body,
            CommunityBody::Delete(d) if d.object == r.id && d.proof.is_none()
        );
        if of_it && record.actor == r.author {
            return Ok(Some(
                serde_json::from_str(&signed).context("corrupt pending record")?,
            ));
        }
    }
    Ok(None)
}

/// Those of the line up from `lowest` that wait here, and the deletes of
/// any of the line that do.
fn line_here(
    conn: &Connection,
    lowest: &ObjectId,
    sent: &HashMap<ObjectId, Above>,
) -> Result<Vec<SignedObject>> {
    let mut here = Vec::new();
    let mut next = Some(*lowest);
    while let Some(id) = next {
        let r = match sent.get(&id) {
            Some(sent) => facts(&sent.obj)?,
            None => {
                let Some((obj, _)) = waits_here(conn, &id)? else {
                    break;
                };
                let r = facts(&obj)?;
                here.push(obj);
                r
            }
        };
        let Some(r) = r else { break };
        here.extend(delete_here(conn, &r)?);
        next = r.parent;
    }
    Ok(here)
}

/// Takes `id` out of the pending table with what it waited for, to be
/// stored with the line.
fn take_waiting(tx: &Transaction, id: &ObjectId) -> Result<Option<Ready>> {
    let id = id.to_string();
    tx.prepare_cached("DELETE FROM community_waits WHERE waiting = ?1")?
        .execute(params![id])?;
    take_pending(tx, &id)
}

/// Takes the delete by `r`'s author that waits here for it out of the
/// pending table. Left there, it could go for the line's room, and `r`
/// would be held without its text and with nothing to say why.
fn take_delete(tx: &Transaction, r: &ReplyFacts) -> Result<Option<SignedObject>> {
    let Some(delete) = delete_here(tx, r)? else {
        return Ok(None);
    };
    Ok(take_waiting(tx, &delete.id())?.map(|ready| ready.obj))
}

/// A line being stored, in one transaction.
struct Taking<'a> {
    db: &'a Db,
    tx: &'a Transaction<'a>,
    community: &'a CommunityId,
    line_for: LineFor,
    from: EndpointId,
    now: i64,
    /// What each record of the line says, or why its signature doesn't
    /// check. Checked before the transaction: that reads the database.
    said: HashMap<ObjectId, Result<Payload>>,
    admission: &'a Admission,
    room: DiscussionRoom,
    /// What discussion held before anything was taken out or in.
    before: u64,
    /// The copies that went for the line.
    copies: Vec<LetGo>,
    /// What a tombstone takes until the delete it stands for is stored.
    marked: u64,
    /// What's stored of it so far, in that order.
    stored: Vec<SignedObject>,
}

impl Taking<'_> {
    fn held(&self) -> Result<u64> {
        Ok(held(self.tx, &self.community.to_string())?.all())
    }

    /// The room nothing uses now: what was free, with what was taken out
    /// or went since, less what came in.
    fn free(&self) -> Result<u64> {
        let copies: u64 = self.copies.iter().map(|gone| gone.bytes).sum();
        let had = self.room.free + copies + self.before + self.marked;
        Ok(had.saturating_sub(self.held()?))
    }

    /// The reply `lowest` first and what's above it after, each by what
    /// the one before it signed, up to the first reply that's held. Or
    /// what's to say if that can't be stored: one of them isn't here.
    fn line(
        &self,
        lowest: &ObjectId,
        mut sent: HashMap<ObjectId, Above>,
    ) -> Result<std::result::Result<Vec<Link>, LineCame>> {
        let mut line: Vec<Link> = Vec::new();
        let mut next = Some(*lowest);
        while let Some(id) = next {
            if has_record(self.tx, &id)? {
                break;
            }
            // One that waits here too is taken out, sent now or not.
            let waited = take_waiting(self.tx, &id)?;
            let (obj, beside, delete, from, arrived_ms, waited) = match (sent.remove(&id), waited) {
                (
                    Some(Above {
                        obj,
                        beside,
                        delete,
                    }),
                    _,
                ) => (obj, beside, delete, Some(self.from), self.now, None),
                (None, Some(ready)) => (
                    ready.obj.clone(),
                    ready.beside.clone(),
                    None,
                    ready.from,
                    ready.arrived_ms,
                    Some(ready),
                ),
                (None, None) => return Ok(Err(LineCame::Lacks)),
            };
            let Some(facts) = facts(&obj)? else {
                // The tests' remarks sit under each other as replies do.
                // They're taken one by one.
                #[cfg(feature = "community-fixtures")]
                if community_replies::parsed(&serde_json::to_string(&obj)?)?
                    .place()
                    .is_some()
                {
                    return Ok(Err(LineCame::Undecided));
                }
                return Ok(Err(LineCame::Lacks));
            };
            next = facts.parent;
            line.push(Link {
                delete: take_delete(self.tx, &facts)?.or(delete),
                facts,
                obj,
                beside,
                from,
                arrived_ms,
                waited,
            });
        }
        Ok(Ok(line))
    }

    /// Makes the room for `link`, `bytes` of it, and for the `beside` bytes
    /// that come with it. False if there's none.
    ///
    /// The two are counted together as what a newcomer would hold more,
    /// though they're stored one after the other: a reply that finds room
    /// and whose declaration then finds none isn't held. The reply it's
    /// under doesn't go for it. Nor does a newer one of its author's, but
    /// for what's needed above another.
    fn make_room(
        &mut self,
        link: &Link,
        part: Part,
        lowest: bool,
        bytes: u64,
        beside: u64,
    ) -> Result<bool> {
        let r = &link.facts;
        #[cfg(feature = "sim")]
        let _in = super::discussion_gone::taking_in(&r.id);
        let (id, author) = (r.id.to_string(), r.author.to_string());
        let under = r.parent.map(|id| id.to_string());
        let older = community_reading::opened_in(self.tx, r)?;
        let wants = Wants {
            dated: (self.line_for == LineFor::Itself && lowest)
                .then(|| (r.published_ms.min(self.now), id.as_str())),
            older: older.as_deref(),
            under: under.as_deref(),
            beside,
            ..Wants::of(part, &author, bytes + beside)
        };
        let room = DiscussionRoom {
            free: self.free()?,
            ..self.room
        };
        let made = community_discussion::make_room(
            self.tx,
            self.community,
            &wants,
            &room,
            self.admission.owner.as_deref(),
            self.now,
        )?;
        let fits = made.is_some();
        self.copies
            .extend(made.into_iter().flat_map(|gone| gone.copies));
        Ok(fits)
    }

    /// The part `link` takes its room in.
    fn part_of(&self, link: &Link) -> Result<Part> {
        let members = self.line_for == LineFor::Member
            || stands_on(self.tx, &link.obj, link.beside.is_some())? == StandsOn::Member;
        Ok(match members {
            true => Part::Members,
            false => Part::Newcomers,
        })
    }

    /// Puts one record of the line through the checking path, in the room
    /// that was made for it: the reply `r`, its author's declaration or its
    /// delete.
    fn one(
        &mut self,
        r: &ReplyFacts,
        obj: &SignedObject,
        beside: Option<&Came>,
        from: Option<EndpointId>,
        arrived_ms: i64,
    ) -> Result<Ends> {
        let admission = Admission {
            discussion: Some(DiscussionRoom {
                free: self.free()?,
                ..self.room
            }),
            needed: Needed::Line {
                members: self.line_for == LineFor::Member,
            },
            in_hand: false,
            ..self.admission.clone()
        };
        // One that has come to wait here since they were checked.
        let Some(said) = self.said.remove(&obj.id()) else {
            return Ok(Err(LineCame::Undecided));
        };
        let took = said.and_then(|payload| {
            self.db.check_and_store_in(
                self.tx,
                obj,
                payload,
                beside,
                from,
                arrived_ms,
                self.now,
                Some(&admission),
            )
        });
        let refused = |why| Ok(Err(LineCame::Refused(r.id, why)));
        match took {
            Ok(Outcome::Kept(Received::Stored { .. }, _)) => {
                self.stored.push(obj.clone());
                Ok(Ok(()))
            }
            Ok(Outcome::Undone(Received::Had)) => Ok(Ok(())),
            Ok(Outcome::Kept(Received::Waiting { .. } | Received::Dropped, _))
            | Ok(Outcome::Undone(Received::Waiting { .. } | Received::Dropped)) => {
                Ok(Err(LineCame::Lacks))
            }
            Ok(Outcome::Kept(received, _) | Outcome::Undone(received)) => refused(Ok(received)),
            Ok(Outcome::Refused(why)) | Err(why) => refused(Err(why)),
        }
    }

    /// Stores the replies of `line` from the top down, each after its
    /// author's declaration if that's among `evidence`, and with its
    /// author's delete of it if there's one.
    fn store(&mut self, line: &[Link], evidence: &[SignedObject]) -> Result<Ends> {
        let peer = Some(self.from);
        let mut evidence: HashMap<ObjectId, &SignedObject> =
            evidence.iter().map(|e| (e.id(), e)).collect();
        for (at, link) in line.iter().enumerate().rev() {
            let r = &link.facts;
            let declaration = match has_record(self.tx, &r.declaration)? {
                true => None,
                false => evidence.remove(&r.declaration),
            };
            let with_it = declaration.into_iter().chain(&link.delete);
            let beside = with_it.map(json_bytes).sum::<Result<u64>>()?;
            let part = self.part_of(link)?;
            if !self.make_room(link, part, at == 0, link.bytes()?, beside)? {
                let no_room = Received::NoRoom { essential: false };
                return Ok(Err(LineCame::Refused(r.id, Ok(no_room))));
            }
            if let Some(declaration) = declaration
                && let Err(ends) = self.one(r, declaration, None, peer, self.now)?
            {
                return Ok(Err(ends));
            }
            // Taken back: known before the reply is looked at, so that
            // its text isn't kept, and held with it.
            if let Some(delete) = &link.delete {
                let its_own = matches!(
                    self.said.get(&delete.id()),
                    Some(Ok(Payload::Community(d)))
                        if d.deletes() == Some(r.id) && d.actor == r.author
                );
                if !its_own {
                    let why = anyhow!("beside a reply came what isn't its author's delete");
                    return Ok(Err(LineCame::Refused(r.id, Err(why))));
                }
                let c = self.community.to_string();
                let (reply, author) = (r.id.to_string(), r.author.to_string());
                if !community_discussion::entombed(self.tx, &reply, &author)? {
                    community_discussion::entomb(self.tx, &c, &reply, &author, true, self.now)?;
                    self.marked = TOMBSTONE_BYTES;
                }
            }
            let text = link.beside.as_ref();
            if let Err(ends) = self.one(r, &link.obj, text, link.from, link.arrived_ms)? {
                let undecided = matches!(ends, LineCame::Lacks)
                    && stands_on(self.tx, &link.obj, text.is_some())? == StandsOn::Undecided;
                return Ok(Err(match undecided {
                    true => LineCame::Undecided,
                    false => ends,
                }));
            }
            if let Some(delete) = &link.delete
                && let Err(ends) = self.one(r, delete, None, peer, self.now)?
            {
                return Ok(Err(ends));
            }
            self.marked = 0;
        }
        Ok(Ok(()))
    }
}

/// `line`, or a reply of it, was refused for room: noted, so that the
/// lists are read again once there is. It's called once what was tried is
/// undone, with what had to have room: `whole`, all of it, and `waited`,
/// what of it waited here and goes with it.
fn note_refused(
    conn: &Connection,
    taking: (&CommunityId, LineFor, EndpointId, &DiscussionRoom),
    refused: (&Link, StandsOn),
    whole: u64,
    waited: u64,
) -> Result<()> {
    let (community, line_for, from, room) = taking;
    let (link, stands) = refused;
    // Talk of a member's that this node would keep, and can't: what has
    // to be free before it lists again.
    let bytes = match (line_for, stands) {
        (LineFor::Member, _) => whole,
        (_, StandsOn::Member) => link.bytes()?,
        _ => return community_discussion::newcomers_refused(conn, community, room, waited),
    };
    community_discussion::note_short(conn, &community.to_string(), Some(&from), bytes)
}

impl Db {
    /// What the reply `id`, which waits here, stands on. None if it
    /// doesn't wait.
    pub(crate) fn stands_on(&self, id: &ObjectId) -> Result<Option<StandsOn>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let Some((answer, text)) = waits_here(&tx, id)? else {
            return Ok(None);
        };
        let stands = stands_on(&tx, &answer, text)?;
        // The line can't be stored before all of it is decided.
        let mut above = facts(&answer)?.and_then(|r| r.parent);
        while stands != StandsOn::Undecided
            && let Some(id) = above
            && let Some((obj, text)) = waits_here(&tx, &id)?
        {
            if stands_on(&tx, &obj, text)? == StandsOn::Undecided {
                return Ok(Some(StandsOn::Undecided));
            }
            above = facts(&obj)?.and_then(|r| r.parent);
        }
        Ok(Some(stands))
    }

    /// What the reply `obj`, which a peer sent and which doesn't wait here,
    /// stands on by itself. `text`: its text came with it.
    pub(crate) fn sent_stands_on(&self, obj: &SignedObject, text: bool) -> Result<StandsOn> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        stands_on(&tx, obj, text)
    }

    /// What the replies `sent`, which a peer sent, and those of `waiting`,
    /// which wait here, need besides each other and this node doesn't
    /// have: the replies they're under, their authors' declarations, and
    /// the vouchers their bases name.
    pub(crate) fn lacked(
        &self,
        waiting: &[ObjectId],
        sent: &[&SignedObject],
    ) -> Result<Vec<ObjectId>> {
        let conn = self.conn();
        let mut needs = Vec::new();
        for id in waiting {
            let missing: Vec<String> = conn
                .prepare_cached("SELECT missing FROM community_waits WHERE waiting = ?1")?
                .query_map(params![id.to_string()], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for id in missing {
                needs.push(id.parse()?);
            }
        }
        for obj in sent {
            if let Payload::Community(record) = obj.stored_payload()? {
                needs.extend(record.dependencies());
                needs.extend(record.kept_with());
            }
        }
        let mut seen: HashSet<ObjectId> = waiting.iter().copied().collect();
        seen.extend(sent.iter().map(|obj| obj.id()));
        let mut lacks = Vec::new();
        for id in needs {
            if seen.insert(id) && !has_record(&conn, &id)? && !community_walk::known(&conn, &id)? {
                lacks.push(id);
            }
        }
        Ok(lacks)
    }

    /// Stores the reply `lowest` of `community` with those above it that
    /// aren't stored: the ones in `sent`, as `from` sent them, and any that
    /// wait here themselves; and with the declarations among `evidence`
    /// that they stand on. All of them in one transaction, or nothing (the
    /// module's rules).
    ///
    /// `admission` is the room the budget gave the `size` bytes of what was
    /// sent. What's said to be freed is what of those wasn't needed, with
    /// what went for the line.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn receive_line(
        &self,
        community: &CommunityId,
        lowest: &ObjectId,
        line_for: LineFor,
        sent: HashMap<ObjectId, Above>,
        evidence: &[SignedObject],
        size: u64,
        from: EndpointId,
        now: i64,
        verify: impl Fn(&SignedObject) -> Result<Payload>,
        admission: &Admission,
    ) -> Result<(LineCame, Admitted)> {
        let not_held = |received: Received| Admitted {
            received,
            freed: Vec::new(),
            talk: Vec::new(),
            copies: Vec::new(),
        };
        let nothing = |came: LineCame| Ok((came, not_held(Received::Dropped)));
        let Some(room) = admission.discussion else {
            return nothing(LineCame::Undecided);
        };
        self.expire_community_pending(now)?;
        let here = line_here(&self.conn(), lowest, &sent)?;
        let came = sent
            .values()
            .flat_map(|sent| [Some(&sent.obj), sent.delete.as_ref()])
            .flatten();
        let said: HashMap<ObjectId, Result<Payload>> = came
            .chain(evidence)
            .chain(&here)
            .map(|obj| (obj.id(), verify(obj)))
            .collect();
        let c = community.to_string();
        let (line, copies, stored, grew) = {
            let conn = self.conn();
            community_level::add_up_ahead(&conn, community, &room, now)?;
            // Dropped before it's committed, it undoes all of it, and what
            // waited waits as before.
            let tx = conn.unchecked_transaction()?;
            let mut taking = Taking {
                db: self,
                tx: &tx,
                community,
                line_for,
                from,
                now,
                said,
                admission,
                room,
                before: held(&tx, &c)?.all(),
                copies: Vec::new(),
                marked: 0,
                stored: Vec::new(),
            };
            let line = match taking.line(lowest, sent)? {
                Ok(line) => line,
                Err(ends) => return nothing(ends),
            };
            // Here already, by another peer's list.
            let Some(first) = line.first() else {
                return nothing(LineCame::Stored { woke: 0 });
            };
            if first.facts.community != *community {
                return nothing(LineCame::Lacks);
            }
            if line_for == LineFor::Member
                && (first.delete.is_some()
                    || stands_on(&tx, &first.obj, first.beside.is_some())? != StandsOn::Member)
            {
                return nothing(LineCame::Undecided);
            }
            let waited = taking.before.saturating_sub(taking.held()?);
            if let Err(ends) = taking.store(&line, evidence)? {
                let received = match &ends {
                    LineCame::Refused(_, Ok(why)) => why.clone(),
                    _ => Received::Dropped,
                };
                let short = match (&ends, &received) {
                    (LineCame::Refused(which, _), Received::NoRoom { .. }) => {
                        line.iter().find(|link| link.facts.id == *which)
                    }
                    _ => None,
                };
                let short = short
                    .map(|link| -> Result<_> {
                        Ok((link, stands_on(&tx, &link.obj, link.beside.is_some())?))
                    })
                    .transpose()?;
                drop(taking);
                drop(tx);
                if let Some(refused) = short {
                    let taking = (community, line_for, from, &room);
                    note_refused(&conn, taking, refused, size + waited, waited)?;
                }
                return Ok((ends, not_held(received)));
            }
            let grew = i128::from(taking.held()?) - i128::from(taking.before);
            let Taking { copies, stored, .. } = taking;
            tx.commit()?;
            (line, copies, stored, grew)
        };
        let mut woke = 0;
        for ready in line.iter().filter_map(|link| link.waited.as_ref()) {
            woke += 1;
            let taken = Ok((Received::Stored { woke: 0 }, Freed::default()));
            self.taken_up(ready, &taken, now, TakenUp::Woken);
        }
        #[cfg(feature = "sim")]
        for obj in &stored {
            self.note_stored(&obj.id(), obj);
        }
        let stored: VecDeque<ObjectId> = stored.iter().map(SignedObject::id).collect();
        woke += self.wake(stored, now, &verify)?;
        let freed = u64::try_from(i128::from(size) - grew).unwrap_or(0);
        Ok((
            LineCame::Stored { woke },
            Admitted {
                received: Received::Stored { woke },
                freed: vec![(*community, freed)],
                talk: Vec::new(),
                copies,
            },
        ))
    }
}

#[cfg(test)]
pub(in crate::db) mod tests {
    use osp_proto::{
        community::CommunityDelete,
        standing::{IssuerBasis, WALK_BATCH},
        types::Delete,
    };
    use tempfile::TempDir;

    use super::*;
    use crate::db::community_discussion::tests::{
        ENTRY, admit, founding, frees, part, room, size, taken, waits,
    };
    use crate::db::community_level::tests::holdings;
    use crate::db::community_placements::tests::{at, held, take};
    use crate::db::community_replies::tests::{
        Said, Talk, declare, from_peer, hear, hear_with, key_of_peer, listening, say, take_back,
        talk,
    };
    use crate::db::community_walk::tests::{key, sign_at, voucher};
    use crate::standing_events::{CameAs, StandingEvent};

    const NOW: i64 = 9;

    /// Jo's node, whose room for Gardeners is full. Alice, a member, has
    /// said ten things. Newcomers hold their tenth: a reaction of Ned's
    /// and Nora's under it, the newest of all. Ned's first reply isn't
    /// here. He'd hold the most of any newcomer with it, and has none that
    /// could go for it, so there's no room for it by itself.
    struct Full {
        t: Talk,
        _dir: TempDir,
        db: Db,
        room: DiscussionRoom,
        alices: Vec<Said>,
        noras: Said,
        neds: Said,
        ned_s: SignedObject,
    }

    impl Full {
        fn new() -> Full {
            let t = talk();
            let (alice, ned, nora) = (&t.w.alice, key(50), key(51));
            let [alice_s, ned_s, nora_s] = [alice, &ned, &nora].map(|k| declare(k, &t, at(1)));
            let neds = say(&ned, &t, None, &ned_s, None, &"🌱".repeat(30), at(2));
            let liked = say(&ned, &t, None, &ned_s, None, "🌱", at(7));
            let noras = say(&nora, &t, Some(&liked), &nora_s, None, "🍅", at(8));
            let alices: Vec<Said> = (0..10)
                .map(|n| {
                    let text = format!("Row {n}");
                    say(alice, &t, None, &alice_s, founding(), &text, at(3) + n)
                })
                .collect();
            let (dir, db) = listening(&t);
            hear_with(&db, &alices[0], &alice_s, at(NOW)).unwrap();
            for said in &alices[1..] {
                hear(&db, said, at(NOW)).unwrap();
            }
            hear_with(&db, &liked, &ned_s, at(NOW)).unwrap();
            hear_with(&db, &noras, &nora_s, at(NOW)).unwrap();
            let room = room(10 * (size(&liked) + size(&noras) + 100), ENTRY);
            Full {
                t,
                _dir: dir,
                db,
                room,
                alices,
                noras,
                neds,
                ned_s,
            }
        }

        /// The same node with these replies of newcomers' instead, each
        /// with its author's declaration: their tenth is just as large, and
        /// nothing is free. Alice has said her ten things.
        fn with(t: Talk, said: &[(&Said, &SignedObject)]) -> Full {
            let (dir, db) = listening(&t);
            let f = Full::new();
            let alice_s = declare(&t.w.alice, &t, at(1));
            hear_with(&db, &f.alices[0], &alice_s, at(NOW)).unwrap();
            for said in &f.alices[1..] {
                hear(&db, said, at(NOW)).unwrap();
            }
            for (said, declaration) in said {
                match held(&db, declaration) {
                    true => _ = hear(&db, said, at(NOW)).unwrap(),
                    false => _ = hear_with(&db, said, declaration, at(NOW)).unwrap(),
                }
            }
            let bytes: u64 = said.iter().map(|(said, _)| size(said)).sum();
            Full {
                t,
                _dir: dir,
                db,
                room: room(10 * bytes, 0),
                ..f
            }
        }

        /// A list offers `said`, and whoever asked has it in hand.
        fn offered(&self, said: &Said) -> Received {
            let admission = Admission {
                discussion: Some(self.room),
                in_hand: true,
                ..Admission::default()
            };
            let beside = Came::Text(said.1.clone());
            self.db
                .receive_admitted_with(
                    &said.0,
                    Some(&beside),
                    Some(key_of_peer()),
                    at(NOW),
                    |o| o.verify(),
                    Some(&admission),
                )
                .unwrap()
                .received
        }

        /// Kim's answer to `to`, on `basis`, from the list of a peer.
        fn kims(&self, to: &Said, basis: Option<IssuerBasis>) -> Said {
            let kim = &self.t.w.kim;
            let declared = declare(kim, &self.t, at(1));
            let answer = say(kim, &self.t, Some(to), &declared, basis, "Lovely", at(4));
            self.waits_with(&answer, &declared);
            answer
        }

        /// `said` comes, and its declaration as what it waits for: it
        /// waits on for the reply above it.
        fn waits_with(&self, said: &Said, declaration: &SignedObject) {
            admit(&self.db, said, wide(), at(NOW));
            if !held(&self.db, declaration) {
                from_peer(&self.db, declaration, at(NOW)).unwrap();
            }
            assert!(waits(&self.db, said) && held(&self.db, declaration));
        }

        /// The peer sends `above`, with their authors' declarations, for
        /// the member's answer that waits here.
        fn line(&self, answer: &Said, above: &[&Said], evidence: &[&SignedObject]) -> LineCame {
            self.line_in(answer, above, evidence, self.room)
        }

        fn line_in(
            &self,
            answer: &Said,
            above: &[&Said],
            evidence: &[&SignedObject],
            room: DiscussionRoom,
        ) -> LineCame {
            let came = self.line_for(LineFor::Member, answer, above, evidence, room);
            self.db.discussion_bytes(&self.t.w.c).unwrap();
            came
        }

        fn line_for(
            &self,
            line_for: LineFor,
            lowest: &Said,
            above: &[&Said],
            evidence: &[&SignedObject],
            room: DiscussionRoom,
        ) -> LineCame {
            let above: Vec<_> = above.iter().map(|said| (*said, None)).collect();
            self.line_with(line_for, lowest, &above, evidence, room)
        }

        /// The same, where some of the replies come with their author's
        /// delete, and so without their words.
        fn line_with(
            &self,
            line_for: LineFor,
            lowest: &Said,
            above: &[(&Said, Option<&SignedObject>)],
            evidence: &[&SignedObject],
            room: DiscussionRoom,
        ) -> LineCame {
            let evidence: Vec<SignedObject> = evidence.iter().map(|e| (*e).clone()).collect();
            let of_evidence = |e: &SignedObject| serde_json::to_string(e).unwrap().len() as u64;
            let bytes = above.iter().map(|(said, _)| size(said)).sum::<u64>()
                + evidence.iter().map(of_evidence).sum::<u64>();
            let above = above
                .iter()
                .map(|((obj, text), delete)| {
                    let above = Above {
                        obj: obj.clone(),
                        beside: delete.is_none().then(|| Came::Text(text.clone())),
                        delete: delete.cloned(),
                    };
                    (obj.id(), above)
                })
                .collect();
            let admission = Admission {
                discussion: Some(room),
                ..Admission::default()
            };
            // A node's check of a signature reads its database.
            let verify = |o: &SignedObject| {
                self.db.community_stored(&o.id())?;
                o.verify()
            };
            let (came, _) = self
                .db
                .receive_line(
                    &self.t.w.c,
                    &lowest.0.id(),
                    line_for,
                    above,
                    &evidence,
                    bytes,
                    key_of_peer(),
                    at(NOW),
                    verify,
                    &admission,
                )
                .unwrap();
            came
        }

        /// `said` comes as what another reply needs above it.
        fn context(&self, said: &Said) -> Received {
            let admission = Admission {
                discussion: Some(self.room),
                needed: Needed::Context,
                ..Admission::default()
            };
            let beside = Came::Text(said.1.clone());
            self.db
                .receive_admitted_with(
                    &said.0,
                    Some(&beside),
                    Some(key_of_peer()),
                    at(NOW),
                    |o| o.verify(),
                    Some(&admission),
                )
                .unwrap()
                .received
        }

        fn stands_on(&self, said: &Said) -> Option<StandsOn> {
            self.db.stands_on(&said.0.id()).unwrap()
        }

        fn holds(&self, said: &Said) -> bool {
            held(&self.db, &said.0)
        }
    }

    const NO_ROOM: Received = Received::NoRoom { essential: false };

    /// Room for whatever comes.
    fn wide() -> DiscussionRoom {
        room(1 << 30, 1 << 30)
    }

    /// Ned's reply finds no room by itself, and nor would Zoe's under it.
    /// Kim, a member, answered her: for that answer both come, in the
    /// place of what Alice said first, as two of the members'. They're
    /// shown as newcomers' all the same.
    ///
    /// Above Nora's answer it comes by the newcomers' own room, which
    /// Ned's others have to leave him: the one he said before all of them
    /// comes in the place of the next, where a list's would be refused.
    #[test]
    fn a_newcomers_reply_above_a_members_answer_comes_whatever_the_level() {
        let f = Full::new();
        assert_eq!(f.context(&f.neds), NO_ROOM, "not by itself");
        let zoe = key(52);
        let zoe_s = declare(&zoe, &f.t, at(1));
        let zoes = say(&zoe, &f.t, Some(&f.neds), &zoe_s, None, "🔥", at(2));
        let answer = f.kims(&zoes, founding());
        assert_eq!(f.stands_on(&answer), Some(StandsOn::Member));
        let came = f.line(&answer, &[&f.neds, &zoes], &[&zoe_s]);
        assert!(matches!(came, LineCame::Stored { woke: 1 }), "{came:?}");
        let carried = |s: &Said| f.db.community_work_to_carry(&s.0.id()).unwrap();
        for said in [&f.neds, &zoes] {
            assert!(f.holds(said) && !carried(said));
            assert_eq!(part(&f.db, said), "members");
        }
        assert!(f.holds(&answer) && carried(&answer) && f.holds(&f.noras));
        assert!(!f.holds(&f.alices[0]) && f.holds(&f.alices[9]));

        let t = talk();
        let (_dir, db) = listening(&t);
        let (ned, nora) = (key(50), key(51));
        let [ned_s, nora_s] = [&ned, &nora].map(|k| declare(k, &t, at(1)));
        let neds: Vec<Said> = (0..4)
            .map(|n| say(&ned, &t, None, &ned_s, None, "🌱", at(3) + n))
            .collect();
        hear_with(&db, &neds[1], &ned_s, at(NOW)).unwrap();
        for said in &neds[2..] {
            hear(&db, said, at(NOW)).unwrap();
        }
        let answer = say(&nora, &t, Some(&neds[0]), &nora_s, None, "🍅", at(5));
        let f = Full {
            room: room(10 * (3 * size(&neds[0]) + 100), ENTRY),
            t,
            _dir,
            db,
            ..f
        };
        f.waits_with(&answer, &nora_s);
        assert_eq!(f.stands_on(&answer), Some(StandsOn::Other));
        let listed = admit(&f.db, &neds[0], f.room, at(NOW)).received;
        assert_eq!(listed, NO_ROOM, "from a list");
        assert_eq!(f.context(&neds[0]), Received::Stored { woke: 1 });
        assert!(f.holds(&neds[0]) && f.holds(&answer));
        assert!(!f.holds(&neds[1]) && f.holds(&neds[3]));
        f.db.discussion_bytes(&f.t.w.c).unwrap();
    }

    /// 6.0d, amended 2026-12-30: a newcomer's reply takes a member's room
    /// only above a member's answer that's here and checked, and only as
    /// long as that answer is held.
    #[test]
    fn a_parent_takes_a_members_room_only_with_a_checked_members_answer_stored_with_it() {
        // (ii) Jimmy is a member by two vouchers this node hasn't got. His
        // answer lends nothing before they're here and walked.
        let f = Full::new();
        let (c, jimmy) = (f.t.w.c, key(60));
        let by = [&f.t.w.alice, &f.t.w.bob].map(|k| voucher(k, c, &jimmy, &[], 1));
        let vouched = Some(IssuerBasis::Vouchers {
            vouchers: by.iter().map(|v| v.id()).collect(),
        });
        let jimmy_s = declare(&jimmy, &f.t, at(2));
        let his = say(
            &jimmy,
            &f.t,
            Some(&f.neds),
            &jimmy_s,
            vouched.clone(),
            "Lovely",
            at(4),
        );
        f.waits_with(&his, &jimmy_s);
        // Nor does Kim's, which stands on nothing undecided itself, while
        // one that waits above it does.
        let kims = f.kims(&his, founding());
        let before = holdings(&f.db);
        for answer in [&his, &kims] {
            assert_eq!(f.stands_on(answer), Some(StandsOn::Undecided));
            let came = f.line(answer, &[&f.neds], &[&f.ned_s]);
            assert!(matches!(came, LineCame::Undecided), "{came:?}");
            assert_eq!(holdings(&f.db), before, "nothing of it is stored");
        }
        assert_eq!(f.context(&f.neds), NO_ROOM, "by its own part");
        assert_eq!(holdings(&f.db), before, "and both wait on");
        let g = Full::new();
        let kims = g.kims(&his, founding());
        let before = holdings(&g.db);
        assert_eq!(g.stands_on(&kims), Some(StandsOn::Member));
        let came = g.line(&kims, &[&g.neds, &his], &[&g.ned_s, &jimmy_s]);
        assert!(matches!(came, LineCame::Undecided), "{came:?}");
        assert_eq!(holdings(&g.db), before);
        for v in &by {
            take(&f.db, v, at(NOW)).unwrap();
        }
        f.db.walk_vouchers(&c, WALK_BATCH, at(NOW)).unwrap();
        for answer in [&his, &kims] {
            assert_eq!(f.stands_on(answer), Some(StandsOn::Member));
        }
        // Kim's brings all of its line, what waits here of it too.
        let came = f.line(&kims, &[&f.neds], &[&f.ned_s]);
        assert!(matches!(came, LineCame::Stored { woke: 2 }), "{came:?}");
        for said in [&f.neds, &his, &kims] {
            assert!(f.holds(said));
            assert_eq!(part(&f.db, said), "members");
        }

        // (iii) Kim's answer waits when the hundred she may say in a day
        // are here: it isn't held, and nor is anything above it.
        let f = Full::new();
        let zoe = key(52);
        let zoe_s = declare(&zoe, &f.t, at(1));
        let zoes = say(&zoe, &f.t, Some(&f.neds), &zoe_s, None, "🔥", at(3));
        let answer = f.kims(&zoes, founding());
        let kim_s = declare(&f.t.w.kim, &f.t, at(1));
        for n in 0..100 {
            let text = format!("Bed {n}");
            let said = say(&f.t.w.kim, &f.t, None, &kim_s, founding(), &text, at(4) + n);
            assert!(taken(&f.db, &said, wide(), at(NOW)));
        }
        let before = holdings(&f.db);
        match f.line(&answer, &[&f.neds, &zoes], &[&zoe_s]) {
            LineCame::Refused(id, Ok(Received::NotHeld { .. })) => assert_eq!(id, answer.0.id()),
            came => panic!("{came:?}"),
        }
        assert_eq!(holdings(&f.db), before);
        assert!(!held(&f.db, &zoe_s), "nor what Zoe's stands on");

        // (iv) A list may say that Kim signed what Nora did: what was
        // signed counts, and it's no member's.
        let f = Full::new();
        let nora = key(51);
        let nora_s = declare(&nora, &f.t, at(1));
        let hers = say(&nora, &f.t, Some(&f.neds), &nora_s, None, "🍅", at(4));
        f.waits_with(&hers, &nora_s);
        let before = holdings(&f.db);
        assert_eq!(f.stands_on(&hers), Some(StandsOn::Other));
        let came = f.line(&hers, &[&f.neds], &[&f.ned_s]);
        assert!(matches!(came, LineCame::Undecided), "{came:?}");
        assert_eq!(holdings(&f.db), before);

        // (i) and (v). Kim's answer brings Ned's reply, and she takes it
        // back: his is a newcomer's again. Once her empty record has gone,
        // it's the first to go for another newcomer's.
        let f = Full::new();
        let answer = f.kims(&f.neds, founding());
        let came = f.line(&answer, &[&f.neds], &[&f.ned_s]);
        assert!(matches!(came, LineCame::Stored { woke: 1 }), "{came:?}");
        assert_eq!(part(&f.db, &f.neds), "members");
        let newcomers = || f.db.discussion_bytes(&c).unwrap().newcomers;
        let before = newcomers();
        let gone = take_back(&f.t.w.kim, &f.t, &answer, at(5));
        from_peer(&f.db, &gone, at(NOW)).unwrap();
        assert_eq!(part(&f.db, &f.neds), "newcomers");
        assert_eq!(newcomers(), before + size(&f.neds));
        // What Alice said first went for the line, so her empty answer is
        // the oldest that can go after the rest of Alice's.
        while f.holds(&answer) {
            let talk = community_discussion::Discussion {
                owner: None,
                half: u64::MAX,
                now: at(NOW),
            };
            let gave = f.db.ask_for_room(&talk, &c, 1, false).unwrap().unwrap();
            assert!(gave.removed > 0 && f.holds(&f.neds));
        }
        let hers = say(&zoe, &f.t, None, &zoe_s, None, "🔥", at(6));
        admit(&f.db, &hers, wide(), at(NOW));
        from_peer(&f.db, &zoe_s, at(NOW)).unwrap();
        assert!(f.holds(&hers) && f.holds(&f.neds));
        let next = say(&zoe, &f.t, None, &zoe_s, None, "🌻", at(7));
        assert!(size(&next) - f.room.free < frees(&f.neds));
        assert!(taken(&f.db, &next, f.room, at(NOW)));
        assert!(!f.holds(&f.neds) && f.holds(&f.noras) && f.holds(&hers));
        f.db.discussion_bytes(&c).unwrap();
    }

    /// A reply that could be stored but for what it lacks takes nobody's
    /// place to wait for it. Ned's second reply stands under his first,
    /// and holds the third off: he'd hold the most with one more, and the
    /// only one of his that could go is the one the third is under. His
    /// fourth, under the third, came with a list. Left to wait for the
    /// third, it put his own second out, and went when the third was
    /// refused; the next list then brought the second back.
    #[test]
    fn a_reply_takes_nobodys_place_to_wait_for_what_it_lacks() {
        let t = talk();
        let ned = key(50);
        let ned_s = declare(&ned, &t, at(1));
        let mut neds: Vec<Said> = Vec::new();
        for n in 0..4 {
            let next = say(&ned, &t, neds.last(), &ned_s, None, "🌱", at(3) + n);
            neds.push(next);
        }
        let f = Full::with(t, &[(&neds[0], &ned_s), (&neds[1], &ned_s)]);
        let before = holdings(&f.db);
        assert_eq!(f.offered(&neds[2]), NO_ROOM);
        let lacks = Received::NoRoomToWait {
            missing: vec![neds[2].0.id()],
        };
        assert_eq!(f.offered(&neds[3]), lacks);
        assert_eq!(holdings(&f.db), before);
        let line = |room| f.line_for(LineFor::Itself, &neds[3], &[&neds[2], &neds[3]], &[], room);
        match line(f.room) {
            LineCame::Refused(id, Ok(NO_ROOM)) => assert_eq!(id, neds[2].0.id()),
            came => panic!("{came:?}"),
        }
        assert_eq!(holdings(&f.db), before);
        // With room for both, both come.
        let came = line(DiscussionRoom {
            free: 2 * size(&neds[3]),
            ..f.room
        });
        assert!(matches!(came, LineCame::Stored { woke: 0 }), "{came:?}");
        assert!(neds.iter().all(|said| f.holds(said)));
        f.db.discussion_bytes(&f.t.w.c).unwrap();
    }

    /// The first reply of someone new is counted with the declaration it
    /// brings, whichever is stored first. Nora reacts for the first time.
    /// Hers takes less than Olga's only reply or Paul's, and with her
    /// declaration more than either. So it finds no room at all, and
    /// nothing is fetched for it: not in the place of both of theirs. It
    /// used to put Olga's out, and to go when the declaration came and
    /// found none.
    ///
    /// Nor does it come in the place of something else she said. Two more
    /// of hers have waited for the declaration since there was room, and
    /// with this one she'd hold more than Ned does. Once there's room, the
    /// declaration that comes with the one is there for the others.
    #[test]
    fn a_first_reply_is_held_with_its_declaration_or_takes_nothing() {
        let (ned, nora, olga, paul) = (key(50), key(51), key(52), key(53));
        let t = talk();
        let [ned_s, nora_s, olga_s, paul_s] =
            [&ned, &nora, &olga, &paul].map(|k| declare(k, &t, at(1)));
        let long = |by, declared, text: &str| say(by, &t, None, declared, None, text, at(3));
        let olgas = long(&olga, &olga_s, &"🌻".repeat(30));
        let pauls = long(&paul, &paul_s, &"🔥".repeat(30));
        let noras = say(&nora, &t, None, &nora_s, None, "🍅", at(4));
        let brings = serde_json::to_string(&nora_s).unwrap().len() as u64;
        assert!(size(&noras) < size(&olgas) && size(&noras) + brings > size(&olgas));
        let refused = |f: &Full| {
            let before = holdings(&f.db);
            assert_eq!(f.offered(&noras), NO_ROOM);
            match f.line_for(LineFor::Itself, &noras, &[&noras], &[&nora_s], f.room) {
                LineCame::Refused(id, Ok(NO_ROOM)) => assert_eq!(id, noras.0.id()),
                came => panic!("{came:?}"),
            }
            assert_eq!(holdings(&f.db), before);
            assert!(!held(&f.db, &nora_s));
        };
        refused(&Full::with(talk(), &[(&olgas, &olga_s), (&pauls, &paul_s)]));

        let first = long(&ned, &ned_s, "🌱");
        let second = say(&ned, &t, Some(&first), &ned_s, None, "🌱", at(5));
        let third = say(&ned, &t, Some(&second), &ned_s, None, "🌱", at(6));
        let neds = [&first, &second, &third].map(|said| (said, &ned_s));
        let mut f = Full::with(talk(), &neds);
        let waited = ["🌻", "🌱"].map(|text| say(&nora, &t, None, &nora_s, None, text, at(5)));
        for said in &waited {
            admit(&f.db, said, wide(), at(NOW));
            assert!(waits(&f.db, said));
            f.room.half += 10 * size(said);
        }
        refused(&f);
        let free = DiscussionRoom {
            free: size(&noras) + brings,
            ..f.room
        };
        let came = f.line_for(LineFor::Itself, &noras, &[&noras], &[&nora_s], free);
        assert!(matches!(came, LineCame::Stored { woke: 2 }), "{came:?}");
        assert!(f.holds(&noras) && waited.iter().all(|said| f.holds(said)));
        f.db.discussion_bytes(&f.t.w.c).unwrap();
    }

    /// What a newcomer's reply needs above it comes with it, each in the
    /// newcomers' own room, or none of it does. Zoe answers what Ned said
    /// before all that's here of his. His comes in the place of the next,
    /// which a list's would be refused for, and hers in the place of what
    /// comes after, as he holds the most. Taken back by Ned, his comes
    /// without its text and with his delete, and no mark is left of that.
    /// An answer of Ned's own that's older than what's here of his isn't
    /// taken, and what's above it isn't then either.
    #[test]
    fn a_newcomers_reply_comes_with_all_it_needs_or_none_of_it_does() {
        let t = talk();
        let (ned, zoe) = (key(50), key(52));
        let [ned_s, zoe_s] = [&ned, &zoe].map(|k| declare(k, &t, at(1)));
        let neds: Vec<Said> = (0..9)
            .map(|n| say(&ned, &t, None, &ned_s, None, "🌱", at(3) + n))
            .collect();
        let zoes = say(&zoe, &t, Some(&neds[0]), &zoe_s, None, "🔥", at(5));
        let back = take_back(&ned, &t, &neds[0], at(6));
        for deleted in [false, true] {
            let (_dir, db) = listening(&t);
            hear_with(&db, &neds[1], &ned_s, at(NOW)).unwrap();
            for said in &neds[2..] {
                hear(&db, said, at(NOW)).unwrap();
            }
            // A delete isn't counted with what newcomers hold.
            let free = match deleted {
                true => ENTRY + serde_json::to_string(&back).unwrap().len() as u64,
                false => ENTRY,
            };
            let f = Full {
                t: talk(),
                _dir,
                db,
                room: room(10 * 8 * size(&neds[1]), free),
                ..Full::new()
            };
            let sent = |said: &Said, delete: Option<&SignedObject>| {
                let above = Above {
                    obj: said.0.clone(),
                    beside: delete.is_none().then(|| Came::Text(said.1.clone())),
                    delete: delete.cloned(),
                };
                (said.0.id(), above)
            };
            let line = |line_for, lowest: &Said, above: Vec<(ObjectId, Above)>| {
                let admission = Admission {
                    discussion: Some(f.room),
                    ..Admission::default()
                };
                let bytes = above
                    .iter()
                    .map(|(_, a)| serde_json::to_string(&a.obj).unwrap().len() as u64)
                    .sum();
                let (came, _) =
                    f.db.receive_line(
                        &t.w.c,
                        &lowest.0.id(),
                        line_for,
                        above.into_iter().collect(),
                        std::slice::from_ref(&zoe_s),
                        bytes,
                        key_of_peer(),
                        at(NOW),
                        |o| o.verify(),
                        &admission,
                    )
                    .unwrap();
                f.db.discussion_bytes(&t.w.c).unwrap();
                came
            };
            let back = deleted.then_some(&back);
            let before = holdings(&f.db);
            let own = say(&ned, &t, Some(&neds[0]), &ned_s, None, "🌱", at(3) + 1);
            let older = own.0.id().to_string() < neds[1].0.id().to_string();
            let came = line(
                LineFor::Itself,
                &own,
                vec![sent(&neds[0], back), sent(&own, None)],
            );
            match came {
                LineCame::Refused(id, Ok(NO_ROOM)) => assert!(older || id == own.0.id()),
                came => panic!("{came:?}"),
            }
            assert_eq!(holdings(&f.db), before, "nothing of it is stored");
            let came = line(
                LineFor::Itself,
                &zoes,
                vec![sent(&neds[0], back), sent(&zoes, None)],
            );
            assert!(matches!(came, LineCame::Stored { woke: 0 }), "{came:?}");
            for said in [&neds[0], &zoes] {
                assert!(f.holds(said));
                assert_eq!(part(&f.db, said), "newcomers");
            }
            assert!(!f.holds(&neds[1]) && !f.holds(&neds[2]) && f.holds(&neds[8]));
            if let Some(back) = back {
                assert!(held(&f.db, back));
                let marks: i64 =
                    f.db.conn()
                        .query_row("SELECT COUNT(*) FROM community_reply_tombstones", [], |r| {
                            r.get(0)
                        })
                        .unwrap();
                assert_eq!(marks, 0);
            }
        }
    }

    /// Ned signed a delete of what he said that carries a proof, as only
    /// the delete of a placement does. It waits for his reply. The reply
    /// comes from another peer, with its text, and is stored: it isn't
    /// refused for that delete's sake. The delete is, and the log says so of
    /// it.
    #[test]
    fn a_delete_that_isnt_one_of_a_reply_doesnt_keep_the_reply_out() {
        let f = Full::new();
        let (ned, neds) = (key(50), &f.neds);
        let of_a_post = Delete {
            actor: ned.public(),
            object: ObjectId::of(b"a post"),
            published: osp_proto::rfc3339_from_ms(at(6) as u64),
        };
        let proof = SignedObject::sign(&ned, &Payload::Delete(of_a_post)).unwrap();
        let body = CommunityBody::Delete(CommunityDelete {
            object: neds.0.id(),
            proof: Some(Box::new(proof)),
        });
        let bad = sign_at(&ned, Some(f.t.w.c), body, at(6));
        let came = from_peer(&f.db, &bad, at(NOW)).unwrap();
        assert!(matches!(came, Received::Waiting { .. }), "{came:?}");
        f.db.standing_log().set(true);
        let came = f.line_for(LineFor::Itself, neds, &[neds], &[], wide());
        assert!(matches!(came, LineCame::Stored { woke: 0 }), "{came:?}");
        assert!(f.holds(neds) && !held(&f.db, &bad));
        assert!(!f.db.community_pending(&bad.id()).unwrap());
        let said = f.db.standing_log().take();
        let refused = said.iter().any(|line| {
            matches!(&line.event, StandingEvent::Woke { id, came_as: CameAs::Refused(_), .. }
                if *id == bad.id())
        });
        assert!(refused, "{said:?}");
    }

    /// What newcomers hold is known through a line, also where a reply of it
    /// moves a newcomer's from their part to the members' or back (the
    /// check is in `Level::give`). Olga holds the most, and what a line
    /// takes comes from her first.
    ///
    /// Nora answers Kim, who answered Ned: none of the three is here.
    /// Kim's brings Ned's with it into the members' part. Then Kim answers
    /// Zoe, and that takes more than newcomers hold past their tenth. The
    /// members' oldest goes for it, which is Kim's answer to another of
    /// Ned's, and his is a newcomer's again.
    #[test]
    fn a_line_follows_what_newcomers_hold_as_members_replies_come_and_go() {
        let t = talk();
        let (kim, ned, nora, zoe, olga) = (&t.w.kim, key(50), key(51), key(52), key(53));
        let [kim_s, ned_s, nora_s, zoe_s, olga_s] =
            [kim, &ned, &nora, &zoe, &olga].map(|k| declare(k, &t, at(1)));
        let old = say(&ned, &t, None, &ned_s, None, "🌱", at(2));
        let hers = say(kim, &t, Some(&old), &kim_s, founding(), "Yes", at(2) + 1);
        let olgas: Vec<Said> = (0..12)
            .map(|n| say(&olga, &t, None, &olga_s, None, "🌻", at(3) + n))
            .collect();
        let neds = say(&ned, &t, None, &ned_s, None, "🌱", at(4));
        let kims = say(kim, &t, Some(&neds), &kim_s, founding(), "Lovely", at(5));
        let noras = say(&nora, &t, Some(&kims), &nora_s, None, "🍅", at(6));
        let zoes = say(&zoe, &t, None, &zoe_s, None, "🔥", at(6));
        let answer = say(kim, &t, Some(&zoes), &kim_s, founding(), "So it is", at(7));
        let here: Vec<(&Said, &SignedObject)> = [(&old, &ned_s), (&hers, &kim_s)]
            .into_iter()
            .chain(olgas.iter().map(|said| (said, &olga_s)))
            .collect();
        let f = Full::with(t, &here);
        assert_eq!(part(&f.db, &old), "members");
        // They hold four more than their tenth.
        let full = room(10 * 8 * size(&olgas[0]), 0);
        let evidence = [&nora_s, &zoe_s];
        let line = [&neds, &kims, &noras];
        let came = f.line_for(LineFor::Itself, &noras, &line, &evidence, full);
        assert!(matches!(came, LineCame::Stored { .. }), "{came:?}");
        for (said, of) in [
            (&neds, "members"),
            (&kims, "members"),
            (&noras, "newcomers"),
        ] {
            assert_eq!(part(&f.db, said), of);
        }
        assert!(f.holds(&hers) && !f.holds(&olgas[0]));

        let left = olgas.iter().filter(|said| f.holds(said)).count() as u64;
        let full = room(10 * (left * size(&olgas[0]) + size(&noras) - 10), 0);
        let line = [&zoes, &answer];
        let came = f.line_for(LineFor::Member, &answer, &line, &evidence, full);
        assert!(matches!(came, LineCame::Stored { .. }), "{came:?}");
        assert!(!f.holds(&hers) && f.holds(&old), "the members' oldest");
        for (said, of) in [(&old, "newcomers"), (&zoes, "members")] {
            assert_eq!(part(&f.db, said), of);
        }
        f.db.discussion_bytes(&f.t.w.c).unwrap();
    }

    /// A member's answer that she took back, inside a line. Whoever holds
    /// the most by what's stored gives for what comes after it. What a line
    /// carried from one reply to the next until 2026-12-31 was wrong from
    /// there on, and somebody who held less gave first.
    ///
    /// Kim, a member, reacted twice without naming her membership, so as a
    /// newcomer, and Olga did four times. Ned's reaction to an answer of
    /// Kim's that she took back takes the place of two. The answer counts
    /// with the members' and not as hers among the newcomers', so both are
    /// Olga's.
    ///
    /// Then Alice, a member, answers one that Kim gave Ned and took back.
    /// With Kim's gone from the members' part, what Ned said above it is a
    /// newcomer's again as Alice's comes. He holds that and a reaction, and
    /// so more than Olga once three of her five went: his reaction goes, and
    /// her last two stay.
    #[test]
    fn a_line_with_an_answer_taken_back_takes_from_whoever_holds_the_most() {
        let t = talk();
        let (kim, alice, ned, olga) = (&t.w.kim, &t.w.alice, key(50), key(53));
        let [kim_s, alice_s, ned_s, olga_s] =
            [kim, alice, &ned, &olga].map(|k| declare(k, &t, at(1)));
        let reacts = |by: &iroh::SecretKey, declared: &SignedObject, day: i64, times: i64| {
            let one = |n: i64| say(by, &t, None, declared, None, "🌱", at(day) + n);
            (0..times).map(one).collect::<Vec<Said>>()
        };
        let holds = |f: &Full, said: &[Said]| said.iter().filter(|s| f.holds(s)).count();

        let (kims, olgas) = (reacts(kim, &kim_s, 3, 2), reacts(&olga, &olga_s, 4, 4));
        let neds = say(&ned, &t, None, &ned_s, None, "🌱", at(2));
        let answer = say(kim, &t, None, &kim_s, founding(), "Yes", at(5));
        let back = take_back(kim, &t, &answer, at(5) + 9);
        let under = say(&ned, &t, Some(&answer), &ned_s, None, "🌱", at(6));
        let here: Vec<(&Said, &SignedObject)> = std::iter::once((&neds, &ned_s))
            .chain(kims.iter().map(|said| (said, &kim_s)))
            .chain(olgas.iter().map(|said| (said, &olga_s)))
            .collect();
        let f = Full::with(talk(), &here);
        let line = [(&answer, Some(&back)), (&under, None)];
        let full = room(10 * size(&neds), 800);
        let came = f.line_with(LineFor::Itself, &under, &line, &[], full);
        assert!(matches!(came, LineCame::Stored { .. }), "{came:?}");
        assert_eq!(part(&f.db, &answer), "members");
        assert_eq!(holds(&f, &kims), 2, "Kim holds less than Olga");
        assert_eq!((holds(&f, &olgas), f.holds(&olgas[0])), (2, false));

        let (reacted, olgas) = (reacts(&ned, &ned_s, 3, 1), reacts(&olga, &olga_s, 4, 5));
        let top = say(&ned, &t, None, &ned_s, None, &"🌱".repeat(8), at(2));
        let kims = say(kim, &t, Some(&top), &kim_s, founding(), "Yes", at(5));
        let back = take_back(kim, &t, &kims, at(5) + 9);
        let answer = say(
            alice,
            &t,
            Some(&kims),
            &alice_s,
            founding(),
            "Lovely",
            at(6),
        );
        let here: Vec<(&Said, &SignedObject)> = std::iter::once((&reacted[0], &ned_s))
            .chain(olgas.iter().map(|said| (said, &olga_s)))
            .collect();
        let f = Full::with(talk(), &here);
        let line = [(&top, None), (&kims, Some(&back)), (&answer, None)];
        let came = f.line_with(LineFor::Member, &answer, &line, &[&kim_s], room(100, 800));
        assert!(matches!(came, LineCame::Stored { .. }), "{came:?}");
        assert_eq!((holds(&f, &reacted), holds(&f, &olgas)), (0, 2));
        assert_eq!(part(&f.db, &top), "members", "Alice's brings it back there");
    }

    /// A line that has no room for all of it leaves nothing: Zoe's reply
    /// under Ned's would fit, and Kim's answer under both doesn't. Nor
    /// does one with a reply above it that isn't taken, whoever is under
    /// it. Of members' talk with no room it's noted how much there has to
    /// be before the peer's list is read again.
    #[test]
    fn a_line_with_no_room_for_all_of_it_leaves_nothing() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let f = Full {
            t,
            _dir,
            db,
            ..Full::new()
        };
        let zoe = key(52);
        let zoe_s = declare(&zoe, &f.t, at(1));
        let zoes = say(&zoe, &f.t, Some(&f.neds), &zoe_s, None, "🔥", at(3));
        let answer = f.kims(&zoes, founding());
        let all = || size(&f.neds) + size(&zoes) + size(&answer);
        let declared = |s: &SignedObject| serde_json::to_string(s).unwrap().len() as u64;
        let whole = all() + declared(&f.ned_s) + declared(&zoe_s);
        let before = holdings(&f.db);
        let bytes = f.db.discussion_bytes(&f.t.w.c).unwrap();
        // The answer waits, so its own bytes are taken already: free for
        // the rest but one byte, there's nothing that could go.
        let short = room(f.room.half, whole - size(&answer) - 1);
        let evidence = [&f.ned_s, &zoe_s];
        match f.line_in(&answer, &[&f.neds, &zoes], &evidence, short) {
            LineCame::Refused(id, Ok(NO_ROOM)) => assert_eq!(id, answer.0.id()),
            came => panic!("{came:?}"),
        }
        assert_eq!(holdings(&f.db), before);
        assert_eq!(f.db.discussion_bytes(&f.t.w.c).unwrap(), bytes);
        let fits = room(f.room.half, whole - size(&answer));
        let came = f.line_in(&answer, &[&f.neds, &zoes], &evidence, fits);
        assert!(matches!(came, LineCame::Stored { woke: 1 }), "{came:?}");

        // Ned's ten of that day are here: his reply isn't taken, and what's
        // under it isn't either.
        let f = Full::new();
        let ned = key(50);
        for n in 1..=10 {
            let said = say(&ned, &f.t, None, &f.ned_s, None, "🌱", at(2) + n);
            admit(&f.db, &said, wide(), at(NOW));
            if n == 1 {
                from_peer(&f.db, &f.ned_s, at(NOW)).unwrap();
            }
            assert!(f.holds(&said));
        }
        let zoes = say(&zoe, &f.t, Some(&f.neds), &zoe_s, None, "🔥", at(3));
        let answer = f.kims(&zoes, founding());
        let before = holdings(&f.db);
        match f.line(&answer, &[&zoes, &f.neds], &[&zoe_s]) {
            LineCame::Refused(id, Ok(Received::NotHeld { .. })) => assert_eq!(id, f.neds.0.id()),
            came => panic!("{came:?}"),
        }
        assert_eq!(holdings(&f.db), before);
    }
}
