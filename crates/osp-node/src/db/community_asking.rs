//! Asking for a sponsor, as the two nodes keep it (ADR 0048, 5.5; Doc 46,
//! R5).
//!
//! Kim's post is public. That she asks Bob to sponsor it in Gardeners, and
//! her note, aren't: they're kept on her node (`community_asks`) and on his
//! (`community_asked`), and no record of the community says so.
//!
//! **Her side.** A request is open until his node says no or that it can't
//! take it, until she takes it back, until 14 days have passed, or until the
//! post is placed. One is open at a time for each post and community. The
//! request to place the post waits beside it in `community_placing`, and
//! goes in the same step as it ends. So nothing stays behind that a
//! sponsorship coming later could set off.
//!
//! **Which sponsorship places a post by itself** ([`Db::goes_sponsored`]):
//! one that comes while a request for it is open, or one the owner knew of
//! when they said that it should be placed. Any other waits for their word.
//!
//! **His side.** One open request from one person in one community,
//! [`MAX_ASKED`] in all and [`MAX_ASKED_AN_HOUR`] new ones an hour, for 14
//! days each. When it's full, those of people he doesn't know go first. One
//! he said no to is remembered for its 14 days, so that asking again about
//! the same post bothers him no more.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use iroh::{EndpointId, PublicKey};
use osp_proto::{
    CommunityBody, ObjectId, SignedObject,
    community::{CommunityId, thread_id},
    placement::Authority,
    rpc::{GivenSponsorship, GivenState},
    sponsorship::{self, Issued, PLACE_WITHIN_MS, SponsorshipFacts},
};
use rusqlite::{Connection, Row, Transaction, params};

use super::{Db, community_placements, community_sponsorship, community_standing};

/// The migration for step 5 of stage 6.6.
///
/// `community_asks`: the owner's own requests. `heard`: the node asked said
/// that it has it. `next_try_ms`: when it's told next, of the request or of
/// its end; null if there's nothing to tell.
///
/// `community_asked`: others' requests of the owner. `known`: the owner
/// follows its author, or they're a member there. `no_ms`: when the owner
/// said no, and the post and the note are dropped then.
///
/// `community_sponsored`: the sponsorships held, by the post.
pub(super) const ASKING_STEP: &str = "
    CREATE TABLE community_asks (
        community   TEXT NOT NULL,
        post        TEXT NOT NULL,
        sponsor     TEXT NOT NULL,
        node        TEXT NOT NULL,
        note        TEXT NOT NULL,
        asked_ms    INTEGER NOT NULL,
        state       TEXT NOT NULL CHECK
            (state IN ('open', 'done', 'no', 'cant', 'one_open', 'back', 'out')),
        heard       INTEGER NOT NULL DEFAULT 0,
        tries       INTEGER NOT NULL DEFAULT 0,
        next_try_ms INTEGER,
        PRIMARY KEY (community, post, sponsor)
    ) WITHOUT ROWID;
    CREATE UNIQUE INDEX community_asks_open ON community_asks (community, post)
        WHERE state = 'open';
    CREATE INDEX community_asks_due ON community_asks (next_try_ms)
        WHERE next_try_ms IS NOT NULL;
    CREATE INDEX community_asks_post ON community_asks (post);
    CREATE TABLE community_asked (
        community   TEXT NOT NULL,
        author      TEXT NOT NULL,
        post        TEXT NOT NULL,
        node        TEXT NOT NULL,
        signed      TEXT,
        profile     TEXT NOT NULL,
        note        TEXT NOT NULL,
        known       INTEGER NOT NULL,
        asked_ms    INTEGER NOT NULL,
        no_ms       INTEGER,
        tries       INTEGER NOT NULL DEFAULT 0,
        next_try_ms INTEGER,
        PRIMARY KEY (community, author, post)
    ) WITHOUT ROWID;
    CREATE UNIQUE INDEX community_asked_open ON community_asked (community, author)
        WHERE no_ms IS NULL;
    CREATE INDEX community_asked_due ON community_asked (next_try_ms)
        WHERE next_try_ms IS NOT NULL;
    CREATE TABLE community_sponsored (
        sponsorship TEXT PRIMARY KEY,
        community   TEXT NOT NULL,
        post        TEXT NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX community_sponsored_post ON community_sponsored (post);
    CREATE TRIGGER community_sponsored_forget AFTER DELETE ON community_records
        WHEN OLD.kind = 'sponsorship'
    BEGIN
        DELETE FROM community_sponsored WHERE sponsorship = OLD.id;
    END;
";

/// A request is open this long, on either side: as long as a sponsorship
/// lets a post be placed.
pub(crate) const OPEN_FOR_MS: i64 = PLACE_WITHIN_MS;
/// Others' requests kept open, at most.
pub(crate) const MAX_ASKED: usize = 50;
/// New ones taken in an hour, at most: identities are free.
pub(crate) const MAX_ASKED_AN_HOUR: usize = 10;
const HOUR_MS: i64 = 60 * 60 * 1000;

/// How a request of the owner's stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AskState {
    Open,
    /// The post was placed with their sponsorship.
    Done,
    /// They said no.
    No,
    /// They can't sponsor there.
    Cant,
    /// A request of the owner's for another post there is open with them.
    OneOpen,
    /// The owner took it back.
    Back,
    /// Its 14 days have passed.
    Out,
}

impl AskState {
    const ALL: [Self; 7] = [
        Self::Open,
        Self::Done,
        Self::No,
        Self::Cant,
        Self::OneOpen,
        Self::Back,
        Self::Out,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Done => "done",
            Self::No => "no",
            Self::Cant => "cant",
            Self::OneOpen => "one_open",
            Self::Back => "back",
            Self::Out => "out",
        }
    }

    fn of(name: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|s| s.name() == name)
            .with_context(|| format!("a stored request is {name:?}"))
    }
}

/// A request of the owner's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ask {
    pub community: CommunityId,
    pub post: ObjectId,
    pub sponsor: PublicKey,
    /// The node it was sent to, or is to be.
    pub node: EndpointId,
    pub note: String,
    pub asked_ms: i64,
    pub state: AskState,
    /// That node has it.
    pub heard: bool,
    pub tries: u32,
}

impl Ask {
    /// Its 14 days are over at `now`.
    pub(crate) fn past(&self, now: i64) -> bool {
        self.asked_ms + OPEN_FOR_MS <= now
    }
}

const ASK: &str = "community, post, sponsor, node, note, asked_ms, state, heard, tries";

fn ask(r: &Row) -> Result<Ask> {
    let text = |n: usize| r.get::<_, String>(n);
    Ok(Ask {
        community: text(0)?.parse().context("a stored community")?,
        post: text(1)?.parse().context("a stored post")?,
        sponsor: text(2)?.parse().context("a stored identity")?,
        node: text(3)?.parse().context("a stored node")?,
        note: text(4)?,
        asked_ms: r.get(5)?,
        state: AskState::of(&text(6)?)?,
        heard: r.get(7)?,
        tries: r.get(8)?,
    })
}

/// Another's request of the owner.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Asked {
    pub community: CommunityId,
    pub author: PublicKey,
    pub post: ObjectId,
    /// The node that asked.
    pub node: EndpointId,
    /// The post, until the owner has said no.
    pub signed: Option<SignedObject>,
    /// Its author's profile, as it came along.
    pub profile: SignedObject,
    pub note: String,
    pub known: bool,
    pub asked_ms: i64,
    pub tries: u32,
}

const ASKED: &str = "community, author, post, node, signed, profile, note, known, asked_ms, tries";

fn asked(r: &Row) -> Result<Asked> {
    let text = |n: usize| r.get::<_, String>(n);
    Ok(Asked {
        community: text(0)?.parse().context("a stored community")?,
        author: text(1)?.parse().context("a stored identity")?,
        post: text(2)?.parse().context("a stored post")?,
        node: text(3)?.parse().context("a stored node")?,
        signed: r
            .get::<_, Option<String>>(4)?
            .map(|s| serde_json::from_str(&s))
            .transpose()
            .context("a stored post")?,
        profile: serde_json::from_str(&text(5)?).context("a stored profile")?,
        note: text(6)?,
        known: r.get(7)?,
        asked_ms: r.get(8)?,
        tries: r.get(9)?,
    })
}

/// What became of a request that came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Took {
    /// It's kept, or was already.
    Kept,
    /// One of the same person for another post there is open.
    OneOpen,
    /// The owner said no to that post.
    SaidNo,
    /// No more for now: it may come again later.
    Full,
}

fn rows<T>(
    conn: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
    of: impl Fn(&Row) -> Result<T>,
) -> Result<Vec<T>> {
    let mut stmt = conn.prepare_cached(sql)?;
    let mut found = stmt.query(params)?;
    let mut all = Vec::new();
    while let Some(row) = found.next()? {
        all.push(of(row)?);
    }
    Ok(all)
}

/// Notes a sponsorship just stored, by its post.
pub(super) fn keep_sponsored(tx: &Transaction, s: &SponsorshipFacts) -> Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO community_sponsored (sponsorship, community, post)
         VALUES (?1, ?2, ?3)",
        params![
            s.id.to_string(),
            s.community.to_string(),
            s.post.to_string()
        ],
    )?;
    Ok(())
}

/// Fills `community_sponsored` from the sponsorships already held, when the
/// table comes.
pub(super) fn backfill_sponsored(tx: &Transaction) -> Result<()> {
    let held: Vec<(String, String)> = tx
        .prepare("SELECT id, signed FROM community_records WHERE kind = 'sponsorship'")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, signed) in held {
        let record = super::community_writer::parsed(&signed)?;
        if let Some(s) = SponsorshipFacts::of(id.parse()?, &record) {
            keep_sponsored(tx, &s)?;
        }
    }
    Ok(())
}

impl Db {
    // ---- the owner's own ----

    /// Keeps the request `new`, which is open, and asks for the post to be
    /// placed there, in one step. Its first try is the caller's, and
    /// `next_try_ms` is for when this node stops before it.
    pub(crate) fn open_ask(&self, new: &Ask, next_try_ms: i64) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (community, post) = (new.community.to_string(), new.post.to_string());
        let open: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM community_asks
                            WHERE community = ?1 AND post = ?2 AND state = 'open')",
            params![community, post],
            |r| r.get(0),
        )?;
        ensure!(
            !open,
            "you've asked somebody about that post there already: take that back first"
        );
        tx.execute(
            "INSERT OR REPLACE INTO community_asks
                 (community, post, sponsor, node, note, asked_ms, state, next_try_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'open', ?7)",
            params![
                community,
                post,
                new.sponsor.to_string(),
                new.node.to_string(),
                new.note,
                new.asked_ms,
                next_try_ms
            ],
        )?;
        community_placements::ask_placing(&tx, &new.community, &new.post, new.asked_ms)?;
        tx.commit()?;
        Ok(())
    }

    /// The open request for `post` to be sponsored in `community`.
    pub(crate) fn open_ask_of(
        &self,
        community: &CommunityId,
        post: &ObjectId,
    ) -> Result<Option<Ask>> {
        Ok(rows(
            &self.conn(),
            &format!(
                "SELECT {ASK} FROM community_asks
                 WHERE community = ?1 AND post = ?2 AND state = 'open'"
            ),
            params![community.to_string(), post.to_string()],
            ask,
        )?
        .pop())
    }

    /// The last request the owner made for `post` in each community, but for
    /// those they took back.
    pub(crate) fn last_asks(&self, post: &ObjectId) -> Result<BTreeMap<CommunityId, Ask>> {
        let all = rows(
            &self.conn(),
            &format!(
                "SELECT {ASK} FROM community_asks WHERE post = ?1 AND state <> 'back'
                 ORDER BY asked_ms, sponsor"
            ),
            params![post.to_string()],
            ask,
        )?;
        Ok(all.into_iter().map(|a| (a.community, a)).collect())
    }

    /// All that are open.
    pub(crate) fn open_asks(&self) -> Result<Vec<Ask>> {
        rows(
            &self.conn(),
            &format!("SELECT {ASK} FROM community_asks WHERE state = 'open'"),
            [],
            ask,
        )
    }

    /// Ends the open request for `post` in `community`, if there is one, and
    /// with it the placement that waits for it. One that's taken back is
    /// told to the node asked, if it may have it. Returns it as it was.
    pub(crate) fn end_ask(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        end: AskState,
        now: i64,
    ) -> Result<Option<Ask>> {
        ensure!(end != AskState::Open, "that isn't an end");
        let Some(was) = self.open_ask_of(community, post)? else {
            return Ok(None);
        };
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let key = params![
            community.to_string(),
            post.to_string(),
            was.sponsor.to_string()
        ];
        let told = was.heard || was.tries > 0;
        if end == AskState::Back && !told {
            tx.execute(
                "DELETE FROM community_asks WHERE community = ?1 AND post = ?2 AND sponsor = ?3",
                key,
            )?;
        } else {
            tx.execute(
                "UPDATE community_asks SET state = ?4, tries = 0, next_try_ms = ?5
                 WHERE community = ?1 AND post = ?2 AND sponsor = ?3",
                params![
                    community.to_string(),
                    post.to_string(),
                    was.sponsor.to_string(),
                    end.name(),
                    (end == AskState::Back).then_some(now)
                ],
            )?;
        }
        tx.execute(
            "DELETE FROM community_placing WHERE community = ?1 AND post = ?2",
            params![community.to_string(), post.to_string()],
        )?;
        tx.commit()?;
        Ok(Some(was))
    }

    /// The requests to be told now, of themselves or of their end.
    pub(crate) fn asks_due(&self, now: i64) -> Result<Vec<Ask>> {
        rows(
            &self.conn(),
            &format!(
                "SELECT {ASK} FROM community_asks
                 WHERE next_try_ms IS NOT NULL AND next_try_ms <= ?1 ORDER BY next_try_ms"
            ),
            params![now],
            ask,
        )
    }

    /// A try begins: `a`, as it's kept now, if there's still something to
    /// tell. Counted before anything is sent, so that the node asked is told
    /// of the end as well, whatever becomes of the try.
    pub(crate) fn ask_try_begins(&self, a: &Ask, next_try_ms: i64) -> Result<Option<Ask>> {
        let key = params![
            a.community.to_string(),
            a.post.to_string(),
            a.sponsor.to_string(),
            next_try_ms
        ];
        let conn = self.conn();
        let counted = conn.execute(
            "UPDATE community_asks SET tries = tries + 1, next_try_ms = ?4
             WHERE community = ?1 AND post = ?2 AND sponsor = ?3 AND next_try_ms IS NOT NULL",
            key,
        )?;
        if counted == 0 {
            return Ok(None);
        }
        Ok(rows(
            &conn,
            &format!(
                "SELECT {ASK} FROM community_asks
                 WHERE community = ?1 AND post = ?2 AND sponsor = ?3"
            ),
            params![
                a.community.to_string(),
                a.post.to_string(),
                a.sponsor.to_string()
            ],
            ask,
        )?
        .pop())
    }

    /// `node` has the request `a`. One that ended meanwhile is still to be
    /// told so.
    pub(crate) fn ask_heard(&self, a: &Ask, node: &EndpointId) -> Result<()> {
        self.conn().execute(
            "UPDATE community_asks SET heard = 1, node = ?4,
                 next_try_ms = CASE WHEN state = 'open' THEN NULL ELSE next_try_ms END
             WHERE community = ?1 AND post = ?2 AND sponsor = ?3",
            params![
                a.community.to_string(),
                a.post.to_string(),
                a.sponsor.to_string(),
                node.to_string()
            ],
        )?;
        Ok(())
    }

    /// A request taken back has been told, or there's no more use in it.
    pub(crate) fn forget_ask(&self, a: &Ask) -> Result<()> {
        self.conn().execute(
            "DELETE FROM community_asks
             WHERE community = ?1 AND post = ?2 AND sponsor = ?3 AND state = 'back'",
            params![
                a.community.to_string(),
                a.post.to_string(),
                a.sponsor.to_string()
            ],
        )?;
        Ok(())
    }

    /// Those that ended long ago go: what became of them has been shown for
    /// as long as they could have been open.
    pub(crate) fn forget_old_asks(&self, now: i64) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "DELETE FROM community_asks WHERE state <> 'open' AND asked_ms < ?1",
            params![now - 2 * OPEN_FOR_MS],
        )?;
        forget_old_asked(&conn, now)
    }

    /// Whether the owner's waiting placement of `post` in `community` may go
    /// with `sponsorship` now: a request for it is open, or the sponsorship
    /// was here when the owner said that the post should be placed.
    pub(crate) fn goes_sponsored(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        sponsorship: &ObjectId,
        now: i64,
    ) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM community_asks
                            WHERE community = ?1 AND post = ?2 AND state = 'open'
                              AND asked_ms > ?4)
                 OR EXISTS (SELECT 1 FROM community_placing p
                            JOIN community_records r ON r.id = ?3
                            WHERE p.community = ?1 AND p.post = ?2
                              AND p.requested_ms >= r.received_ms)",
            params![
                community.to_string(),
                post.to_string(),
                sponsorship.to_string(),
                now - OPEN_FOR_MS
            ],
            |r| r.get(0),
        )?)
    }

    /// The communities with a sponsorship of `post` here, whether or not it
    /// counts.
    pub(crate) fn sponsored_in(&self, post: &ObjectId) -> Result<BTreeSet<CommunityId>> {
        let all = rows(
            &self.conn(),
            "SELECT DISTINCT community FROM community_sponsored WHERE post = ?1",
            params![post.to_string()],
            |r| r.get::<_, String>(0)?.parse().context("a stored community"),
        )?;
        Ok(all.into_iter().collect())
    }

    // ---- others' ----

    /// Keeps the request `new`, if it may be: see the module's notes.
    pub(crate) fn take_asked(&self, new: &Asked, per_hour: usize, most: usize) -> Result<Took> {
        let now = new.asked_ms;
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        forget_old_asked(&tx, now)?;
        let (community, author) = (new.community.to_string(), new.author.to_string());
        let about: Vec<(String, bool)> = tx
            .prepare(
                "SELECT post, no_ms IS NOT NULL FROM community_asked
                 WHERE community = ?1 AND author = ?2",
            )?
            .query_map(params![community, author], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let post = new.post.to_string();
        let (node, profile) = (new.node.to_string(), serde_json::to_string(&new.profile)?);
        match about.iter().find(|(p, _)| *p == post) {
            Some((_, true)) => return Ok(Took::SaidNo),
            // As it comes again after an answer that was lost, or from
            // another node of theirs. Its days go on.
            Some((_, false)) => {
                tx.execute(
                    "UPDATE community_asked SET node = ?4, profile = ?5, note = ?6, known = ?7
                     WHERE community = ?1 AND author = ?2 AND post = ?3",
                    params![community, author, post, node, profile, new.note, new.known],
                )?;
                tx.commit()?;
                return Ok(Took::Kept);
            }
            None if about.iter().any(|(_, no)| !no) => return Ok(Took::OneOpen),
            None => {}
        }
        let this_hour: i64 = tx.query_row(
            "SELECT COUNT(*) FROM community_asked WHERE asked_ms > ?1",
            params![now - HOUR_MS],
            |r| r.get(0),
        )?;
        if this_hour as usize >= per_hour {
            return Ok(Took::Full);
        }
        let open: i64 = tx.query_row(
            "SELECT COUNT(*) FROM community_asked WHERE no_ms IS NULL",
            [],
            |r| r.get(0),
        )?;
        if open as usize >= most {
            let (c, a, p, known): (String, String, String, bool) = tx.query_row(
                "SELECT community, author, post, known FROM community_asked
                 WHERE no_ms IS NULL ORDER BY known, asked_ms, community, author LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )?;
            if known && !new.known {
                return Ok(Took::Full);
            }
            tx.execute(
                "DELETE FROM community_asked WHERE community = ?1 AND author = ?2 AND post = ?3",
                params![c, a, p],
            )?;
        }
        tx.execute(
            "INSERT INTO community_asked
                 (community, author, post, node, signed, profile, note, known, asked_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                community,
                author,
                post,
                node,
                new.signed.as_ref().map(serde_json::to_string).transpose()?,
                profile,
                new.note,
                new.known,
                now
            ],
        )?;
        tx.commit()?;
        Ok(Took::Kept)
    }

    /// The requests that wait for the owner, the newest first.
    pub(crate) fn asked_open(&self, now: i64) -> Result<Vec<Asked>> {
        rows(
            &self.conn(),
            &format!(
                "SELECT {ASKED} FROM community_asked WHERE no_ms IS NULL AND asked_ms > ?1
                 ORDER BY asked_ms DESC, author"
            ),
            params![now - OPEN_FOR_MS],
            asked,
        )
    }

    /// The owner says no to the one for `post` in `community`. Whether it was
    /// open.
    pub(crate) fn say_no(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        now: i64,
    ) -> Result<bool> {
        let said = self.conn().execute(
            "UPDATE community_asked
             SET no_ms = ?3, next_try_ms = ?3, tries = 0, signed = NULL, note = ''
             WHERE community = ?1 AND post = ?2 AND no_ms IS NULL",
            params![community.to_string(), post.to_string(), now],
        )?;
        Ok(said > 0)
    }

    /// The one for `post` in `community` is over, and there's nothing to
    /// tell: the owner sponsored it, or its author took it back from `node`.
    pub(crate) fn forget_asked(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        node: Option<&EndpointId>,
    ) -> Result<()> {
        self.conn().execute(
            "DELETE FROM community_asked
             WHERE community = ?1 AND post = ?2 AND no_ms IS NULL AND (?3 IS NULL OR node = ?3)",
            params![
                community.to_string(),
                post.to_string(),
                node.map(EndpointId::to_string)
            ],
        )?;
        Ok(())
    }

    /// The noes still to be told.
    pub(crate) fn noes_due(&self, now: i64) -> Result<Vec<Asked>> {
        rows(
            &self.conn(),
            &format!(
                "SELECT {ASKED} FROM community_asked
                 WHERE next_try_ms IS NOT NULL AND next_try_ms <= ?1 ORDER BY next_try_ms"
            ),
            params![now],
            asked,
        )
    }

    /// When the no to `a` is told next, or never again.
    pub(crate) fn no_told_next(&self, a: &Asked, next_try_ms: Option<i64>) -> Result<()> {
        self.conn().execute(
            "UPDATE community_asked SET tries = tries + 1, next_try_ms = ?4
             WHERE community = ?1 AND author = ?2 AND post = ?3 AND no_ms IS NOT NULL",
            params![
                a.community.to_string(),
                a.author.to_string(),
                a.post.to_string(),
                next_try_ms
            ],
        )?;
        Ok(())
    }

    // ---- who can sponsor, and what the owner sponsored ----

    /// The people who may sponsor in `community` at `now`, by its records:
    /// founders and Writers with standing. By identity.
    pub(crate) fn sponsors_in(&self, community: &CommunityId, now: i64) -> Result<Vec<PublicKey>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let at = community_standing::StandingAt::load(&tx, community)?;
        let mut people = at.writers_by_record();
        people.extend(rows::<PublicKey>(
            &tx,
            "SELECT DISTINCT subject FROM community_recognitions WHERE community = ?1",
            params![community.to_string()],
            |r| r.get::<_, String>(0)?.parse().context("a stored identity"),
        )?);
        let mut may = Vec::new();
        for who in people {
            if sponsorship::may_sponsor(&at.of(&tx, &who, now)?) {
                may.push(who);
            }
        }
        tx.commit()?;
        Ok(may)
    }

    /// Whether `who` may sponsor in `community` at `now`.
    pub(crate) fn can_sponsor(
        &self,
        community: &CommunityId,
        who: &PublicKey,
        now: i64,
    ) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let at = community_standing::StandingAt::load(&tx, community)?;
        let may = sponsorship::may_sponsor(&at.of(&tx, who, now)?);
        tx.commit()?;
        Ok(may)
    }

    /// Whether `who` is a member of `community` at `now`.
    pub(crate) fn is_member_at(
        &self,
        community: &CommunityId,
        who: &PublicKey,
        now: i64,
    ) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let at = community_standing::StandingAt::load(&tx, community)?;
        let standing = at.of(&tx, who, now)?;
        tx.commit()?;
        Ok(matches!(
            standing.status,
            osp_proto::standing::Status::Member { .. }
        ))
    }

    /// When the issuing limits let the owner sponsor in `community` again, if
    /// they don't at `now`.
    pub(crate) fn sponsors_again_at(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        now: i64,
    ) -> Result<Option<i64>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let issued: Vec<Issued> = community_sponsorship::issued_by(&tx, community, owner)?;
        tx.commit()?;
        Ok(sponsorship::issue_again_at(now, &issued))
    }

    /// The sponsorships `owner` gave in `community`, the newest first, each
    /// with how it stands at `now`.
    pub(crate) fn given_by(
        &self,
        community: &CommunityId,
        owner: &PublicKey,
        now: i64,
    ) -> Result<Vec<GivenSponsorship>> {
        let conn = self.conn();
        let given: Vec<(String, String, bool)> = conn
            .prepare(
                "SELECT s.id, s.signed,
                        EXISTS (SELECT 1 FROM community_deps d
                                JOIN community_records r ON r.id = d.record
                                WHERE d.needs = s.id AND r.kind = 'sponsorship_withdrawal'
                                  AND r.actor = s.actor)
                 FROM community_records s
                 WHERE s.community = ?1 AND s.actor = ?2 AND s.kind = 'sponsorship'
                 ORDER BY s.published_ms DESC, s.id",
            )?
            .query_map(params![community.to_string(), owner.to_string()], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut all = Vec::new();
        for (id, signed, withdrawn) in given {
            let record = super::community_writer::parsed(&signed)?;
            let Some(s) = SponsorshipFacts::of(id.parse()?, &record) else {
                continue;
            };
            let placed = placed_with(&conn, &s)?;
            all.push(GivenSponsorship {
                sponsorship: s.id,
                post: s.post,
                author: s.author,
                name: None,
                given_ms: s.published_ms,
                state: match (placed, withdrawn) {
                    (_, true) => GivenState::Withdrawn,
                    (true, _) => GivenState::Placed,
                    (false, false) if now - s.published_ms > PLACE_WITHIN_MS => GivenState::Over,
                    (false, false) => GivenState::Open,
                },
            });
        }
        Ok(all)
    }
}

/// Whether a placement held here names the sponsorship `s`: none of the
/// tables says so, and its thread has few.
fn placed_with(conn: &Connection, s: &SponsorshipFacts) -> Result<bool> {
    let placements: Vec<String> = conn
        .prepare_cached(
            "SELECT r.signed FROM community_placements p
             JOIN community_records r ON r.id = p.id
             WHERE p.thread = ?1 AND p.author = ?2",
        )?
        .query_map(
            params![
                thread_id(&s.community, &s.post).to_string(),
                s.author.to_string()
            ],
            |r| r.get(0),
        )?
        .collect::<rusqlite::Result<_>>()?;
    for signed in placements {
        let record = super::community_writer::parsed(&signed)?;
        if let CommunityBody::Placement(p) = &record.body
            && matches!(&p.authority, Authority::Sponsorship { sponsorship, .. } if *sponsorship == s.id)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Requests of others past their days go, whether or not they were
/// answered.
fn forget_old_asked(conn: &Connection, now: i64) -> Result<()> {
    conn.execute(
        "DELETE FROM community_asked WHERE asked_ms <= ?1",
        params![now - OPEN_FOR_MS],
    )?;
    Ok(())
}

impl Asked {
    /// Who asks, by the profile that came along.
    pub(crate) fn person(&self) -> Result<osp_proto::Person> {
        match self.profile.stored_payload()? {
            osp_proto::Payload::Person(person) => Ok(person),
            other => anyhow::bail!("a {} was kept as a profile", other.kind()),
        }
    }
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;
    use osp_proto::{Payload, Person};

    use super::*;
    use crate::db::{
        community_placements::tests::{
            HOUR, at, place, post, sponsor, sponsored, take, take_placed,
        },
        community_replies::tests::{listening, talk},
        community_walk::tests::key,
    };

    const DAY: i64 = 24 * HOUR;

    fn mine(c: CommunityId, post: ObjectId, sponsor: u8, now: i64) -> Ask {
        Ask {
            community: c,
            post,
            sponsor: key(sponsor).public(),
            node: key(sponsor + 100).public(),
            note: "Please".into(),
            asked_ms: now,
            state: AskState::Open,
            heard: false,
            tries: 0,
        }
    }

    fn waits(db: &Db, c: &CommunityId, post: &ObjectId) -> bool {
        db.placing_asked_at(c, post).unwrap().is_some()
    }

    /// A request and the placement that waits for it begin and end as one.
    /// One is open for a post. Taken back, it's told to the node asked, if
    /// that may have it: also while a try is on its way.
    #[test]
    fn a_request_and_its_placement_begin_and_end_together() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, p, now) = (t.w.c, ObjectId::from_bytes([4; 32]), at(1));
        let ends = [AskState::No, AskState::Out, AskState::Cant, AskState::Back];
        for (n, end) in ends.into_iter().enumerate() {
            let a = mine(c, p, n as u8 + 10, now + n as i64);
            db.open_ask(&a, now + HOUR).unwrap();
            assert!(waits(&db, &c, &p));
            assert!(db.open_ask(&mine(c, p, 20, now), now).is_err());
            assert!(db.end_ask(&c, &p, end, now).unwrap().is_some());
            assert!(!waits(&db, &c, &p), "{end:?}");
            assert!(db.open_ask_of(&c, &p).unwrap().is_none());
            assert!(db.end_ask(&c, &p, end, now).unwrap().is_none());
            // Nothing was sent, so there's nobody to tell.
            assert!(db.asks_due(now + DAY).unwrap().is_empty());
        }

        // A try begins, and she takes it back before its answer comes.
        let a = mine(c, p, 10, now);
        db.open_ask(&a, now).unwrap();
        let begun = db.ask_try_begins(&a, now + HOUR).unwrap().unwrap();
        assert_eq!((begun.tries, begun.state), (1, AskState::Open));
        db.end_ask(&c, &p, AskState::Back, now + 1).unwrap();
        db.ask_heard(&begun, &begun.node).unwrap();
        let due = db.asks_due(now + 1).unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!((due[0].state, due[0].heard), (AskState::Back, true));
        db.forget_ask(&due[0]).unwrap();
        assert!(db.asks_due(i64::MAX).unwrap().is_empty());
        // The ones before are what the post's line can still say.
        let last = db.last_asks(&p).unwrap();
        assert_eq!(last[&c].state, AskState::Cant);
        db.forget_old_asks(now + 2 * OPEN_FOR_MS + 10).unwrap();
        assert!(db.last_asks(&p).unwrap().is_empty());
    }

    /// A sponsorship places a post by itself while a request is open, or if
    /// it was there when the owner said that the post should be placed.
    #[test]
    fn a_sponsorship_goes_by_an_open_request_or_by_the_owners_word() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, now) = (t.w.c, at(3));
        let hers = post(&t.w.kim, "Tomatoes", at(2));
        let s = sponsor(&t.w.bob, c, &hers, now);
        let goes = |t: i64| db.goes_sponsored(&c, &hers.id(), &s.id(), t).unwrap();
        // The owner asked for it to be placed before anybody sponsored it.
        db.ask_placing(&c, &hers.id(), now - HOUR).unwrap();
        take(&db, &s, now).unwrap();
        assert!(!goes(now));
        db.ask_placing(&c, &hers.id(), now + 1).unwrap();
        assert!(goes(now + 1), "they know of it by now");
        db.forget_placing(&c, &hers.id()).unwrap();
        assert!(!goes(now + 1));

        db.open_ask(&mine(c, hers.id(), 9, now - DAY), now).unwrap();
        assert!(goes(now));
        let last = now - DAY + OPEN_FOR_MS - 1;
        assert!(goes(last) && !goes(last + 1), "to the 14 days exactly");
        db.end_ask(&c, &hers.id(), AskState::No, now).unwrap();
        assert!(!goes(now));
        // Found by its post, as long as it's held.
        assert_eq!(
            db.sponsored_in(&hers.id())
                .unwrap()
                .into_iter()
                .collect::<Vec<_>>(),
            [c]
        );
        assert!(db.sponsored_in(&t.post.id()).unwrap().is_empty());
    }

    fn profile(by: &SecretKey, name: &str) -> SignedObject {
        let person = Person {
            actor: by.public(),
            name: name.into(),
            summary: None,
            discoverable: false,
            nodes: Vec::new(),
            media_endpoints: Vec::new(),
            icon: None,
            attachment: Vec::new(),
            published: osp_proto::rfc3339_from_ms(at(0) as u64),
        };
        SignedObject::sign(by, &Payload::Person(person)).unwrap()
    }

    fn theirs(c: CommunityId, by: u8, words: &str, known: bool, now: i64) -> Asked {
        let signed = post(&key(by), words, now);
        Asked {
            community: c,
            author: key(by).public(),
            post: signed.id(),
            node: key(by + 100).public(),
            profile: profile(&key(by), "Somebody"),
            signed: Some(signed),
            note: String::new(),
            known,
            asked_ms: now,
            tries: 0,
        }
    }

    /// What others ask: one open of each person in a community, so many an
    /// hour, and so many in all. Where there's no more room, people the owner
    /// doesn't know make way, and nobody they know makes way for those. A no
    /// is kept, without the post's words.
    #[test]
    fn requests_are_bounded_and_people_known_come_first() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, other) = (t.w.c, CommunityId::from_bytes([8; 32]));
        let take = |a: &Asked| db.take_asked(a, 4, 3).unwrap();
        let now = at(1);
        let first = theirs(c, 30, "Tomatoes", false, now);
        assert_eq!(take(&first), Took::Kept);
        // The same again, with another note: it's the same one.
        let again = Asked {
            note: "Please".into(),
            asked_ms: now + HOUR,
            ..first.clone()
        };
        assert_eq!(take(&again), Took::Kept);
        let held = db.asked_open(now + HOUR).unwrap();
        assert_eq!(held.len(), 1);
        assert_eq!((held[0].note.as_str(), held[0].asked_ms), ("Please", now));
        assert_eq!(take(&theirs(c, 30, "Beans", false, now)), Took::OneOpen);
        assert_eq!(take(&theirs(other, 30, "Beans", false, now)), Took::Kept);

        // A no: nothing of the post is kept, they may ask about another, and
        // about this one the answer is known.
        assert!(db.say_no(&c, &first.post, now).unwrap());
        assert!(!db.say_no(&c, &first.post, now).unwrap());
        assert_eq!(take(&first), Took::SaidNo);
        let no = db.noes_due(now).unwrap().pop().unwrap();
        assert!(no.signed.is_none() && no.note.is_empty());
        db.no_told_next(&no, None).unwrap();
        assert!(db.noes_due(i64::MAX).unwrap().is_empty());
        assert_eq!(take(&first), Took::SaidNo);

        // Four an hour, whoever they're from.
        assert_eq!(take(&theirs(c, 31, "Peas", true, now)), Took::Kept);
        assert_eq!(take(&theirs(c, 32, "Kale", true, now)), Took::Kept);
        assert_eq!(take(&theirs(c, 33, "Leek", true, now)), Took::Full);
        // Three in all: the one somebody unknown made goes.
        let later = now + 2 * HOUR;
        assert_eq!(take(&theirs(c, 33, "Leek", true, later)), Took::Kept);
        let who = |now: i64| -> BTreeSet<PublicKey> {
            db.asked_open(now)
                .unwrap()
                .iter()
                .map(|a| a.author)
                .collect()
        };
        let known: BTreeSet<PublicKey> = [31, 32, 33].map(|n| key(n).public()).into();
        assert_eq!(who(later), known);
        assert_eq!(take(&theirs(c, 34, "Chard", false, later)), Took::Full);
        assert_eq!(who(later), known);
        // Somebody known takes the place of the oldest.
        assert_eq!(take(&theirs(c, 35, "Chard", true, later)), Took::Kept);
        assert_eq!(who(later).len(), 3);
        assert!(who(later).contains(&key(35).public()));

        // Taken back by the node that asked, and by no other.
        let last = theirs(c, 35, "Chard", true, later);
        db.forget_asked(&c, &last.post, Some(&key(1).public()))
            .unwrap();
        assert!(who(later).contains(&key(35).public()));
        db.forget_asked(&c, &last.post, Some(&last.node)).unwrap();
        assert!(!who(later).contains(&key(35).public()));
        // 14 days each.
        assert!(who(later + OPEN_FOR_MS).is_empty());
        db.forget_old_asks(later + OPEN_FOR_MS).unwrap();
        let left: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM community_asked", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }

    /// Who can sponsor, and what became of the sponsorships Bob gave.
    #[test]
    fn the_people_who_can_sponsor_and_what_they_gave() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let (c, bob, now) = (t.w.c, t.w.bob.public(), at(3));
        let may = db.sponsors_in(&c, now).unwrap();
        assert!(may.contains(&bob) && !may.contains(&t.w.kim.public()));
        for who in &may {
            assert!(db.can_sponsor(&c, who, now).unwrap());
        }
        assert!(!db.can_sponsor(&c, &t.w.jimmy.public(), now).unwrap());
        assert!(db.is_member_at(&c, &t.w.kim.public(), now).unwrap());
        assert!(!db.is_member_at(&c, &key(99).public(), now).unwrap());

        let given: Vec<SignedObject> = (0..10)
            .map(|n| post(&t.w.kim, &format!("Post {n}"), at(2)))
            .collect();
        let mut signed = Vec::new();
        for (n, p) in given.iter().enumerate() {
            let s = sponsor(&t.w.bob, c, p, now + n as i64);
            take(&db, &s, now + n as i64).unwrap();
            signed.push(s);
        }
        let by_bob = sponsored(&signed[0]);
        let placed = place(&t.w.kim, c, &given[0], by_bob, None, now + HOUR);
        let took = take_placed(&db, &placed, &given[0], now + HOUR).unwrap();
        assert!(
            matches!(took, crate::community::Received::Stored { .. }),
            "{took:?}"
        );
        let states = |t: i64| -> Vec<GivenState> {
            db.given_by(&c, &bob, t)
                .unwrap()
                .iter()
                .map(|g| g.state)
                .collect()
        };
        let mut want = vec![GivenState::Open; 9];
        want.push(GivenState::Placed);
        assert_eq!(states(now + HOUR), want);
        // Ten in 14 days: again when the first of them is past.
        let again = db.sponsors_again_at(&c, &bob, now + HOUR).unwrap().unwrap();
        assert_eq!(again, now + PLACE_WITHIN_MS + 1);
        assert_eq!(db.sponsors_again_at(&c, &bob, again).unwrap(), None);
        assert!(states(again + DAY).contains(&GivenState::Over));
    }
}
