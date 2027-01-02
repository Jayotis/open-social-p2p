//! Node metadata in SQLite: objects, outbox, follows, blob classes and known hosts.
//!
//! Blob contents live in the iroh-blobs store (see `store.rs`); this database
//! only records which blobs we have and why.

use std::{collections::HashMap, path::Path, sync::Mutex, time::UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use iroh::{EndpointAddr, EndpointId, PublicKey};
use osp_proto::{
    Announce, BlobHash, BoundEndpoint, CommunityId, Delete, EarlierKeys, EndpointBinding,
    EndpointKind, Key, Note, ObjectId, Payload, Person, SignedObject,
    machine::{ListingEntry, ListingItem, MAX_LISTING_PAGE_BYTES, MachineRecord},
    rpc::{FollowInfo, PeerCounts, StorageInfo, Upload, UploadId},
    universe::{EVENT_HOURS, Event, EventWhat},
};
use rusqlite::{Connection, OptionalExtension, config::DbConfig, params};
use tracing::info;

use crate::{events, meet, peers, trust};

use opened::NOT_OPENED;

pub(crate) mod activity;
mod blocks;
pub(crate) mod carriers;
pub(crate) mod community;
pub(crate) mod community_announce;
pub(crate) mod community_asking;
pub(crate) mod community_authors;
pub(crate) mod community_behind;
pub(crate) mod community_budget;
pub(crate) mod community_copies;
pub(crate) mod community_discussion;
pub(crate) mod community_distribution;
pub(crate) mod community_failed;
pub(crate) mod community_file_wait;
pub(crate) mod community_fill;
pub(crate) mod community_holds;
pub(crate) mod community_horizon;
pub(crate) mod community_lacked;
pub(crate) mod community_leads;
pub(crate) mod community_level;
#[cfg(test)]
mod community_level_cost;
pub(crate) mod community_line;
pub(crate) mod community_lists;
pub(crate) mod community_peers;
pub(crate) mod community_placements;
pub(crate) mod community_posting;
pub(crate) mod community_reading;
pub(crate) mod community_reopened;
pub(crate) mod community_replies;
pub(crate) mod community_sponsorship;
pub(crate) mod community_standing;
pub(crate) mod community_threads;
pub(crate) mod community_told;
pub(crate) mod community_vouching;
pub(crate) mod community_walk;
pub(crate) mod community_work;
pub(crate) mod community_writer;
pub(crate) mod community_writing;
#[cfg(feature = "sim")]
pub(crate) mod discussion_gone;
pub(crate) mod evidence;
pub(crate) mod groups;
mod hide;
mod likes;
pub(crate) mod membership_outbox;
#[cfg(test)]
mod migration_tests;
mod online;
mod opened;
pub(crate) mod partners;
mod profiles;
mod replies;
mod reply_backup;
mod sent_replies;
#[cfg(feature = "sim")]
pub(crate) mod statements;
#[cfg(feature = "sim")]
pub(crate) mod stored_records;
pub(crate) mod subscriptions;
pub(crate) mod tags;
mod universe;
pub(crate) mod visits;
mod vouches;
pub(crate) use carriers::{DAY_MS, Probationer, SUGGESTION_DAYS};
pub use hide::Applied as HideApplied;
pub(crate) use likes::{HeldLike, SentLike};
pub(crate) use replies::{Choice, Held, ReceivedReply, ReplyRow};
pub(crate) use reply_backup::ReplyTables;
pub(crate) use sent_replies::SentReply;
pub(crate) use vouches::{GivenVouch, HeldVouch, NewVouch, SideVouch, VouchTables};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS objects (
    id           TEXT PRIMARY KEY,
    actor        TEXT NOT NULL,
    kind         TEXT NOT NULL,
    published_ms INTEGER NOT NULL,
    received_ms  INTEGER NOT NULL,
    signed       TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS objects_actor ON objects(actor, kind);

-- Our own identity's published objects, in order.
CREATE TABLE IF NOT EXISTS outbox (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id  TEXT NOT NULL UNIQUE
);

CREATE TABLE IF NOT EXISTS follows (
    actor      TEXT PRIMARY KEY,
    node_addr  TEXT NOT NULL,
    cursor     INTEGER NOT NULL DEFAULT 0,
    last_sync  INTEGER,
    last_error TEXT
);

CREATE TABLE IF NOT EXISTS followers (
    node      TEXT PRIMARY KEY,
    node_addr TEXT NOT NULL,
    since     INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS profiles (
    actor  TEXT PRIMARY KEY,
    name   TEXT NOT NULL,
    signed TEXT NOT NULL
);

-- Each blob we keep. `class` is the strongest of its holds (`holds`, ADR
-- 0026): own > replica > distribute > prefetch > cache.
CREATE TABLE IF NOT EXISTS blobs (
    hash        TEXT PRIMARY KEY,
    class       TEXT NOT NULL,
    size        INTEGER NOT NULL,
    added_ms    INTEGER NOT NULL,
    accessed_ms INTEGER NOT NULL
);

-- Nodes believed to serve a blob, learned from authors, hosting reshares and WhoHosts.
CREATE TABLE IF NOT EXISTS hosts (
    blob      TEXT NOT NULL,
    node      TEXT NOT NULL,
    node_addr TEXT NOT NULL,
    seen_ms   INTEGER NOT NULL,
    PRIMARY KEY (blob, node)
);

-- Paired phones (milestone M2).
CREATE TABLE IF NOT EXISTS devices (
    node      TEXT PRIMARY KEY,
    name      TEXT,
    paired_ms INTEGER NOT NULL
);
";

/// A paired device: its ID, name, when it was paired (RFC 3339) and whether
/// the review code paired it.
pub type DeviceRow = (EndpointId, Option<String>, String, bool);

/// Changes to the schema above, applied in order to every database, old or
/// new. SQLite's `user_version` records how many have run. Only ever append.
///
/// **A migration's place is the order its change merged in, never the
/// order it was written in.** A database that ran this list as it stood
/// on main between two merges has counted up to the first one's last
/// migration, and runs only what comes after that count: one put in
/// before it would never run there. A new database can't show the
/// mistake, as it runs them all. The first 88 are as they stood when
/// stage 4's cleanup began, and stay so. From 89 on (the maintainer,
/// 2026-12-18): 89 to 92 are the cleanup, in the order its parts merged
/// (copy counting's tables, `community_peers.unreached_ms`, the author's
/// help, hosting notifications); 93 is the room a paused subscription
/// needed; 94 makes the tag index. `migration_tests` holds them to those
/// places.
///
/// Before 94, one that drops or renames a column, or renames a table,
/// failed on a new database unless the two triggers that name the tag
/// index stepped aside for it: see 90, which drops
/// `community_peers.unreached_ms`. From 94 on the migrations make the tag
/// index themselves, and a later one needs no such step.
const MIGRATIONS: &[&str] = &[
    // 1: when each follower last answered or subscribed, so long-silent ones can be dropped.
    "ALTER TABLE followers ADD COLUMN seen_ms INTEGER",
    // 2: the size stored posts declare for each blob, so a download the
    // phone asks for can be stopped once it passes that. Filled in from
    // the posts already stored by `migrate`.
    "CREATE TABLE declared_sizes (blob TEXT PRIMARY KEY, size INTEGER NOT NULL)",
    // 3: followers still to be told that this identity moved to this node (ADR 0009).
    "ALTER TABLE followers ADD COLUMN tell_moved INTEGER NOT NULL DEFAULT 0",
    // 4: what we know of each identity's signing keys (ADR 0010): its newest
    // key certificate, and the date of the newest one that revoked earlier keys.
    "CREATE TABLE identity_keys (
        actor             TEXT PRIMARY KEY,
        cert              TEXT NOT NULL,
        cert_ms           INTEGER NOT NULL,
        revoked_before_ms INTEGER
    )",
    // 5: objects of followed identities dropped because a key that signed
    // them was revoked, to ask their node for again (ADR 0010), with when
    // each first arrived.
    "CREATE TABLE refetch (
        id          TEXT PRIMARY KEY,
        actor       TEXT NOT NULL,
        received_ms INTEGER NOT NULL
    )",
    // 6: what this node measured about each peer node (ADR 0011): whether it
    // ever contacted the peer itself, first and last contact, and the faded
    // counts as JSON (`PeerCounts`), so a measure can be added without a
    // migration. Counts were last faded at the last contact.
    "CREATE TABLE peers (
        node     TEXT PRIMARY KEY,
        ours     INTEGER NOT NULL,
        first_ms INTEGER NOT NULL,
        last_ms  INTEGER NOT NULL,
        counts   TEXT NOT NULL
    );
    CREATE INDEX peers_by_contact ON peers(ours, last_ms);",
    // 7: the follower swarm (doc 13): whether each follower serves what it
    // fetches ahead of time to anyone, and which followers told us they
    // hold a copy of one of our blobs, last when.
    "ALTER TABLE followers ADD COLUMN shares INTEGER NOT NULL DEFAULT 0;
    CREATE TABLE swarm (
        blob    TEXT NOT NULL,
        node    TEXT NOT NULL,
        seen_ms INTEGER NOT NULL,
        PRIMARY KEY (blob, node)
    );",
    // 8: where each object sits in the feed: when it was published, except
    // for a followed author's post held back while its media is on its way
    // (`insert_object_held`), which takes its place when it's shown.
    "ALTER TABLE objects ADD COLUMN feed_ms INTEGER NOT NULL DEFAULT 0;
    UPDATE objects SET feed_ms = published_ms;",
    // 9: who posted each blob, so a download can leave the author's own
    // nodes until last when it fetches from several at once (doc 13).
    // Filled in from the posts already stored by `migrate`.
    "ALTER TABLE declared_sizes ADD COLUMN author TEXT",
    // 10: uploads from devices that can be resumed after a broken
    // connection (ADR 0008): the post's text and files (JSON `Upload`s),
    // how far it got, and the post ID or the reason it failed.
    "CREATE TABLE uploads (
        device     TEXT NOT NULL,
        id         TEXT NOT NULL,
        content    TEXT NOT NULL,
        files      TEXT NOT NULL,
        state      TEXT NOT NULL,
        outcome    TEXT,
        updated_ms INTEGER NOT NULL,
        PRIMARY KEY (device, id)
    )",
    // 11: trusted followers (ADR 0013): each node that asked to be trusted
    // or was trusted, the identity and name of the profile that listed it,
    // the note it sent, whether it is waiting, allowed or declined, and
    // when it asked (never, if trusted without a request) and was answered.
    "CREATE TABLE trust (
        node        TEXT PRIMARY KEY,
        actor       TEXT NOT NULL,
        name        TEXT NOT NULL,
        note        TEXT NOT NULL,
        state       TEXT NOT NULL,
        asked_ms    INTEGER,
        answered_ms INTEGER
    );
    CREATE INDEX trust_by_actor ON trust(actor);",
    // Other nodes' media and direct endpoints: which node each serves for,
    // from when, and the binding and address as they came (ADR 0014). And the
    // nodes allowed a direct connection by the rule `approved`.
    "CREATE TABLE endpoints (
        endpoint TEXT PRIMARY KEY,
        public   TEXT NOT NULL,
        kind     TEXT NOT NULL,
        since_ms INTEGER NOT NULL,
        bound    TEXT NOT NULL
    );
    CREATE INDEX endpoints_by_public ON endpoints(public, kind);
    CREATE TABLE direct_contacts (
        node     TEXT PRIMARY KEY,
        added_ms INTEGER NOT NULL
    );",
    // 13: the endpoint a follower said it may be named by to other nodes, as
    // a host of our media, and how to reach it (ADR 0014).
    "ALTER TABLE followers ADD COLUMN host TEXT",
    // 14: a directory's lists (ADR 0015). `listed`: who asked to be listed,
    // the node read for them, where its outbox had got to, and when they asked
    // and it was last tried and answered. `map`: machines that answered when
    // greeted back, and when they last greeted and were greeted. `listing`:
    // what readers are given, one row per person or machine as JSON
    // (`ListingItem`), which takes a new number whenever it changes.
    "CREATE TABLE listed (
        actor    TEXT PRIMARY KEY,
        node     TEXT NOT NULL,
        latest   INTEGER NOT NULL DEFAULT 0,
        asked_ms INTEGER NOT NULL,
        tried_ms INTEGER NOT NULL DEFAULT 0,
        read_ms  INTEGER
    );
    CREATE TABLE map (
        machine    TEXT PRIMARY KEY,
        heard_ms   INTEGER NOT NULL,
        greeted_ms INTEGER NOT NULL
    );
    CREATE TABLE listing (
        seq  INTEGER PRIMARY KEY AUTOINCREMENT,
        key  TEXT NOT NULL UNIQUE,
        item TEXT NOT NULL
    );",
    // 15: what this node took from directories (ADR 0015). The profiles and
    // posts themselves are in `profiles` and `objects`, as those of anyone it
    // heard of through a reshare. These say which are only there because of a
    // directory, so they stay capped and go first: who was found, through which
    // directory, when, and how many bytes it came to; which posts; and how far
    // this node has read each directory.
    "CREATE TABLE found_people (
        actor     TEXT PRIMARY KEY,
        directory TEXT NOT NULL,
        read_ms   INTEGER NOT NULL,
        bytes     INTEGER NOT NULL
    );
    CREATE TABLE found_posts (
        id    TEXT PRIMARY KEY,
        actor TEXT NOT NULL
    );
    CREATE INDEX found_posts_by_actor ON found_posts(actor);
    CREATE TABLE directories_read (
        directory TEXT PRIMARY KEY,
        cursor    INTEGER NOT NULL
    );",
    // 16: the machines this node's machine name knows (ADR 0015's step 3),
    // and its record of each, which never leaves the node: its latest record
    // as it signed it, where that first came from, when it was heard of, met,
    // last dialled and last answered, dials in a row unanswered, and faded
    // counts as JSON (`meet::Counts`), last faded at `faded_ms`. And when
    // each of the last hour's new machines was dialled, and whether that dial
    // went to the source heard from less (ADR 0016's rule 2).
    "CREATE TABLE machines (
        machine     TEXT PRIMARY KEY,
        record      TEXT NOT NULL,
        source      TEXT NOT NULL,
        heard_ms    INTEGER NOT NULL,
        met_ms      INTEGER,
        tried_ms    INTEGER NOT NULL,
        tries       INTEGER NOT NULL,
        answered_ms INTEGER,
        counts      TEXT NOT NULL,
        faded_ms    INTEGER NOT NULL
    );
    CREATE TABLE machine_dials (
        at_ms      INTEGER NOT NULL,
        less_heard INTEGER NOT NULL
    );",
    // 17: posts and reshares deleted by their authors (ADR 0019), kept for
    // good: each one's ID and author, the signed `Delete` and its own ID, and
    // when it arrived here, as the date in it is only its signer's word.
    // And what each stored post or reshare refers to: the files a post names,
    // the post a reshare points at, so a `Delete` finds them without reading
    // every object. A trigger forgets an object's refs with it, however it goes.
    "CREATE TABLE tombstones (
        id        TEXT PRIMARY KEY,
        actor     TEXT NOT NULL,
        delete_id   TEXT NOT NULL UNIQUE,
        signed      TEXT NOT NULL,
        received_ms INTEGER NOT NULL
    );
    CREATE TABLE refs (
        ref TEXT NOT NULL,
        id  TEXT NOT NULL,
        PRIMARY KEY (ref, id)
    );
    CREATE INDEX refs_by_id ON refs(id);
    CREATE TRIGGER refs_go_with_objects AFTER DELETE ON objects
    BEGIN
        DELETE FROM refs WHERE id = old.id;
    END;",
    // 18: which reader got as far as each directory's cursor
    // (`directory::READER`). One from before passed over entries a later one
    // takes, so a later one reads that directory again from the start.
    "ALTER TABLE directories_read ADD COLUMN reader INTEGER NOT NULL DEFAULT 0;",
    // 19: whether each of the last hour's dials went to a machine that greeted
    // this one unasked (ADR 0016).
    "ALTER TABLE machine_dials ADD COLUMN greeted_back INTEGER NOT NULL DEFAULT 0;",
    // 20: the media each post a directory brought includes, and the size it
    // declares, so it can be watched through a viewing endpoint (ADR 0024).
    // Its rows come and go with `found_posts`. A post kept for another reason
    // moves to `declared_sizes`. Filled in as directories are read again.
    "CREATE TABLE found_blobs (
        blob TEXT NOT NULL,
        post TEXT NOT NULL,
        size INTEGER NOT NULL,
        PRIMARY KEY (blob, post)
    );
    CREATE INDEX found_blobs_by_post ON found_blobs(post);",
    // 21: reshares in directories' lists (ADR 0025). For a reader: a found
    // reshare's files are kept under the reshare (`post`), with the post they
    // belong to (`note`), and `found_hosts` holds the found reshares a
    // directory marked hosting. For a directory: how each listed reshare's
    // checks of the resharer's copy went, and whether it's listed as hosting.
    "ALTER TABLE found_blobs ADD COLUMN note TEXT;
    CREATE TABLE found_hosts (
        via   TEXT PRIMARY KEY,
        note  TEXT NOT NULL,
        actor TEXT NOT NULL
    );
    CREATE INDEX found_hosts_by_note ON found_hosts(note);
    CREATE TABLE reshare_checks (
        announce   TEXT PRIMARY KEY,
        actor      TEXT NOT NULL,
        post       TEXT NOT NULL,
        passed     INTEGER NOT NULL DEFAULT 0,
        fails      INTEGER NOT NULL DEFAULT 0,
        checked_ms INTEGER NOT NULL,
        hosting    INTEGER NOT NULL DEFAULT 0,
        claims     INTEGER NOT NULL DEFAULT 1
    );
    CREATE INDEX reshare_checks_by_post ON reshare_checks(post);
    CREATE INDEX reshare_checks_by_actor ON reshare_checks(actor);",
    // 22: for an author's node, the resharers that told it they host one of
    // its posts (ADR 0025), each of the post's files a row: the resharer's
    // node, identity and `Announce`, its media endpoint's binding (JSON) from
    // its profile, whether that says it may be listed, and how this node's
    // checks of its copy went. A row is made only once a check passed.
    "CREATE TABLE resharer_hosts (
        blob         TEXT NOT NULL,
        node         TEXT NOT NULL,
        post         TEXT NOT NULL,
        actor        TEXT NOT NULL,
        announce     TEXT NOT NULL,
        media        TEXT NOT NULL,
        discoverable INTEGER NOT NULL,
        fails        INTEGER NOT NULL DEFAULT 0,
        checked_ms   INTEGER NOT NULL,
        PRIMARY KEY (blob, node)
    );
    CREATE INDEX resharer_hosts_by_post ON resharer_hosts(post);",
    // The files of posts this node reshared with hosting (ADR 0025's step
    // 5), and the bytes it has sent others of each, for `osp status`. The
    // count stays on the node.
    "CREATE TABLE shared_served (
        blob  TEXT PRIMARY KEY,
        post  TEXT NOT NULL,
        bytes INTEGER NOT NULL DEFAULT 0
    );",
    // 24: followers' nodes the owner removed, whose subscriptions are refused
    // until the owner allows them again, and when.
    "CREATE TABLE removed_followers (
        node       TEXT PRIMARY KEY,
        removed_ms INTEGER NOT NULL
    );",
    // 25: the search index (`SEARCH_SCHEMA`) gained each post's date. It's
    // built again when the database is opened.
    "DROP TABLE IF EXISTS search_text; DROP TABLE IF EXISTS search_items;",
    // 26: replies to this node's posts (ADR 0028), kept apart from `objects` so
    // they never reach the outbox, the feed, search or a directory's lists.
    // Each post's policy, where its owner set one. Each reply received: the
    // post it answers, its replier and the node that sent it, whether it's
    // published, hidden, a request or declined, its place in the thread (given
    // each time it's published, so readers further on still get it), the
    // signed reply and the profile that came with it, and when it arrived.
    // Repliers the owner allowed or blocked. And repliers' `Delete`s of
    // replies held here, so an old copy can't come back.
    "CREATE TABLE reply_policies (
        post   TEXT PRIMARY KEY,
        policy TEXT NOT NULL
    );
    CREATE TABLE received_replies (
        id          TEXT PRIMARY KEY,
        post        TEXT NOT NULL,
        actor       TEXT NOT NULL,
        node        TEXT NOT NULL,
        state       TEXT NOT NULL,
        thread_seq  INTEGER UNIQUE,
        signed      TEXT NOT NULL,
        profile     TEXT NOT NULL,
        received_ms INTEGER NOT NULL
    );
    CREATE INDEX received_replies_by_post ON received_replies(post, thread_seq);
    CREATE INDEX received_replies_by_actor ON received_replies(actor, post);
    CREATE INDEX received_replies_by_state ON received_replies(state, received_ms);
    CREATE TABLE repliers (
        actor  TEXT PRIMARY KEY,
        choice TEXT NOT NULL,
        at_ms  INTEGER NOT NULL
    );
    CREATE TABLE reply_deletes (
        reply       TEXT PRIMARY KEY,
        post        TEXT NOT NULL,
        actor       TEXT NOT NULL,
        signed      TEXT NOT NULL,
        received_ms INTEGER NOT NULL
    );
    CREATE INDEX reply_deletes_by_post ON reply_deletes(post);",
    // 27: the owner's replies to others' posts (ADR 0028), kept from when
    // they're signed and sent to the creator's node until it answers. The
    // post and its creator, and the node to send to when no newer profile
    // names one. The signed reply, gone once the owner deletes it, and then
    // their `Delete` while that's being sent. Where it stands, and what the
    // creator's node said if it refused. Tries so far, when to try next
    // (none once answered), when this sending began (tries stop 30 days
    // after), and when it was signed.
    "CREATE TABLE sent_replies (
        id            TEXT PRIMARY KEY,
        post          TEXT NOT NULL,
        creator       TEXT NOT NULL,
        creator_node  TEXT NOT NULL,
        signed        TEXT,
        delete_signed TEXT,
        state         TEXT NOT NULL,
        error         TEXT,
        tries         INTEGER NOT NULL DEFAULT 0,
        next_try_ms   INTEGER,
        since_ms      INTEGER NOT NULL,
        sent_ms       INTEGER NOT NULL
    );
    CREATE INDEX sent_replies_next_try ON sent_replies(next_try_ms);",
    // 28: who vouched for this node's owner (ADR 0029). Each vouch: a reshare
    // of one of the owner's posts, or a found-early credit from the author of
    // a post the owner reshared; the post, the voucher, the signed object,
    // when it was first and last heard of, and the post's date, by which the
    // oldest go first. Each voucher's newest signed profile, so their node
    // can be reached. The credits this node's owner gave its posts' early
    // finders, and whether each finder's node has it. And which of the
    // owner's reshares their authors' nodes were told of.
    "CREATE TABLE vouches (
        kind     TEXT NOT NULL,
        post     TEXT NOT NULL,
        voucher  TEXT NOT NULL,
        signed   TEXT NOT NULL,
        first_ms INTEGER NOT NULL,
        heard_ms INTEGER NOT NULL,
        post_ms  INTEGER NOT NULL,
        PRIMARY KEY (kind, post, voucher)
    );
    CREATE INDEX vouches_by_post_ms ON vouches(kind, post_ms);
    CREATE INDEX vouches_by_voucher ON vouches(voucher);
    CREATE TABLE voucher_profiles (
        actor        TEXT PRIMARY KEY,
        profile      TEXT NOT NULL,
        published_ms INTEGER NOT NULL
    );
    CREATE TABLE credits_given (
        post   TEXT NOT NULL,
        finder TEXT NOT NULL,
        signed TEXT NOT NULL,
        told   INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (post, finder)
    );
    CREATE TABLE told_reshares (
        announce TEXT PRIMARY KEY
    );",
    // 29: this node's owner's side (ADR 0029): who vouched for them, who
    // vouched for those, and so on, 3 steps back. Each voucher once, at the
    // nearest step found, with the signed vouch that places them. Replaced
    // whole at each daily gathering, whose time is kept so a restart doesn't
    // gather again early.
    "CREATE TABLE side_vouches (
        voucher TEXT PRIMARY KEY,
        step    INTEGER NOT NULL,
        signed  TEXT NOT NULL
    );
    CREATE TABLE side_gathered (
        id INTEGER PRIMARY KEY CHECK (id = 0),
        ms INTEGER NOT NULL
    );",
    // 30: a stranger's reply and who vouched for them (ADR 0029): whether
    // their node was asked to show its owner's side (0 not asked, 1 asked,
    // 2 shown), and what the meeting with the owner's world found, as JSON.
    "ALTER TABLE received_replies ADD COLUMN side_asked INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE received_replies ADD COLUMN found TEXT;",
    // 31: a person's posts and reshares by date, for their profile's pages
    // (ADR 0032).
    "CREATE INDEX objects_by_actor_date ON objects(actor, kind, published_ms, id)",
    // 32: the picture of each profile held (ADR 0032): its file, the size the
    // profile declares, and whose it is, so a device can open it and the node
    // knows where it comes from. Kept with `profiles`.
    "CREATE TABLE icons (
        actor TEXT PRIMARY KEY,
        blob  TEXT NOT NULL,
        size  INTEGER NOT NULL
    );
    CREATE INDEX icons_by_blob ON icons(blob);",
    // 33: the Universe's places (ADR 0034 §4): each group's lasting ID and
    // where each group and person sits, so they outlast a restart. One
    // row, as JSON. Rebuilt from the public lines if lost.
    "CREATE TABLE universe_places (
        id    INTEGER PRIMARY KEY CHECK (id = 0),
        saved BLOB NOT NULL
    )",
    // 34: the bytes of media this node sent other nodes, by UTC day, for its
    // owner's summary (ADR 0036 §3). Days past `SERVED_DAYS` are dropped.
    "CREATE TABLE served_days (
        day   INTEGER PRIMARY KEY,
        bytes INTEGER NOT NULL
    )",
    // 35: what the node did or saw lately, for its owner's devices to draw
    // (ADR 0036 §1, `events`): `what` is the event as JSON, `subject` what
    // it's about, so events about one thing are summed. And the first post
    // stored that declares each blob, so an event can name it.
    "CREATE TABLE events (
        seq      INTEGER PRIMARY KEY AUTOINCREMENT,
        subject  TEXT NOT NULL,
        first_ms INTEGER NOT NULL,
        last_ms  INTEGER NOT NULL,
        count    INTEGER NOT NULL,
        what     TEXT NOT NULL
    );
    CREATE INDEX events_by_subject ON events(subject, first_ms);
    ALTER TABLE declared_sizes ADD COLUMN post TEXT;",
    // 36: the paths from the owner to a stranger who replied, as the meeting
    // of their side found them (ADR 0037, `connected::Path` as JSON), so
    // "How are we connected?" shows what let the reply in.
    "ALTER TABLE received_replies ADD COLUMN paths TEXT",
    // 37: likes (ADR 0038). On the creator's node, each person's newest like
    // of each of its owner's posts: its ID, the node that sent it, the signed
    // like and the profile that came with it, its date (never later than
    // its arrival), and when it arrived. On the liker's node, one row per
    // post the owner liked or took a like back from: the post's creator and
    // the node to send to when no newer profile names one, the like the
    // creator's node may hold, the signed `Like` or `Undo` to send and its
    // ID, whether it's a like, tries so far, when to try next (none once
    // answered), when this sending began (tries stop 7 days after), and what
    // the creator's node said if it refused.
    "CREATE TABLE likes (
        post         TEXT NOT NULL,
        actor        TEXT NOT NULL,
        id           TEXT NOT NULL,
        node         TEXT NOT NULL,
        signed       TEXT NOT NULL,
        profile      TEXT NOT NULL,
        published_ms INTEGER NOT NULL,
        received_ms  INTEGER NOT NULL,
        PRIMARY KEY (post, actor)
    );
    CREATE INDEX likes_by_id ON likes(id);
    CREATE INDEX likes_by_post_date ON likes(post, published_ms);
    CREATE TABLE sent_likes (
        post         TEXT PRIMARY KEY,
        creator      TEXT NOT NULL,
        creator_node TEXT NOT NULL,
        like_id      TEXT NOT NULL,
        signed       TEXT NOT NULL,
        sent_id      TEXT NOT NULL,
        liked        INTEGER NOT NULL,
        tries        INTEGER NOT NULL DEFAULT 0,
        next_try_ms  INTEGER,
        since_ms     INTEGER NOT NULL,
        error        TEXT
    );
    CREATE INDEX sent_likes_next_try ON sent_likes(next_try_ms);",
    // 38: the owner's Activity (ADR 0038 §3, `db::activity`): one row for
    // each thing it's about, by its key, and whether the owner read it. A
    // change takes the row a new `seq`, so the latest is first. What each
    // says is read from where that's kept.
    "CREATE TABLE activity (
        seq      INTEGER PRIMARY KEY AUTOINCREMENT,
        key      TEXT NOT NULL UNIQUE,
        first_ms INTEGER NOT NULL,
        last_ms  INTEGER NOT NULL,
        read     INTEGER NOT NULL
    );",
    // 39: opened posts (ADR 0039 §4, `db::opened`): a post the owner opened
    // from an OSP code, its author not followed. The post is in `objects`
    // and its media in `found_blobs`, as a found post's are; this marks it,
    // until when it's kept, and its size with its media. `opened_people`
    // are those whose profile is held only because of an opened post: no
    // list shows them.
    "CREATE TABLE opened_posts (
        id        TEXT PRIMARY KEY,
        actor     TEXT NOT NULL,
        opened_ms INTEGER NOT NULL,
        until_ms  INTEGER NOT NULL,
        bytes     INTEGER NOT NULL
    );
    CREATE INDEX opened_posts_by_actor ON opened_posts(actor);
    CREATE INDEX opened_posts_by_until ON opened_posts(until_ms);
    CREATE TABLE opened_people (
        actor TEXT PRIMARY KEY
    );",
    // What the owner blocked (ADR 0042 §5): a person, a post or a file,
    // by its hex ID. `name` is a person's name when they were blocked.
    "CREATE TABLE blocks (
        kind   TEXT NOT NULL,
        target TEXT NOT NULL,
        name   TEXT,
        at_ms  INTEGER NOT NULL,
        PRIMARY KEY (kind, target)
    );",
    // A person's signed profile as it was when they were blocked, out of
    // every list, so unblocking puts it back and they can be followed again.
    "ALTER TABLE blocks ADD COLUMN profile TEXT;",
    // The project's hide list (ADR 0042 §6): its entries in force, each a
    // hash of a post's ID or a file's hash; the list as last applied, signed,
    // for phones, and the owner, whose own posts it never hides; and the posts
    // it hides, kept out of every table that shows them, for a retraction.
    "CREATE TABLE hide_list (
        kind TEXT NOT NULL,
        h    TEXT NOT NULL,
        PRIMARY KEY (kind, h)
    );
    CREATE TABLE hide_state (
        one        INTEGER PRIMARY KEY CHECK (one = 1),
        key        TEXT NOT NULL,
        seq        INTEGER NOT NULL,
        published  TEXT NOT NULL,
        entries    INTEGER NOT NULL,
        fetched_ms INTEGER NOT NULL,
        signed     TEXT NOT NULL,
        owner      TEXT NOT NULL
    );
    CREATE TABLE hidden_objects (
        id          TEXT PRIMARY KEY,
        kind        TEXT NOT NULL,
        actor       TEXT NOT NULL,
        signed      TEXT NOT NULL,
        received_ms INTEGER NOT NULL
    );",
    // People the owner excepted from the hide list: their posts aren't
    // hidden here, though their listed files are never served on.
    "CREATE TABLE hide_exceptions (
        actor TEXT PRIMARY KEY,
        at_ms INTEGER NOT NULL
    );",
    // The posts a block of a post or a file dropped, by ID only, so undoing
    // it asks their authors' nodes for them again (through `refetch`).
    "CREATE TABLE block_dropped (
        kind        TEXT NOT NULL,
        target      TEXT NOT NULL,
        id          TEXT NOT NULL,
        actor       TEXT NOT NULL,
        received_ms INTEGER NOT NULL,
        PRIMARY KEY (kind, target, id)
    );",
    // When each machine in the table started, by the earliest of what its
    // records said and when it was first seen, so a later record can't make
    // it new again (ADR 0043's signed start).
    "CREATE TABLE machine_starts (
        machine       TEXT PRIMARY KEY,
        started_ms    INTEGER NOT NULL,
        first_seen_ms INTEGER NOT NULL
    );",
    // What this node, as a viewer, notes of the carriers its circuits went
    // through (ADR 0017's credit, `db::carriers`): the days each finished a
    // job for it, those it ever finished one with, and its probationers.
    "CREATE TABLE carrier_jobs (
        machine TEXT NOT NULL,
        day     INTEGER NOT NULL,
        PRIMARY KEY (machine, day)
    );
    CREATE TABLE carriers_worked (
        machine  TEXT PRIMARY KEY,
        first_ms INTEGER NOT NULL
    );
    CREATE TABLE carrier_probation (
        machine  TEXT PRIMARY KEY,
        since_ms INTEGER NOT NULL,
        last_day INTEGER NOT NULL
    );",
    // Work offers (`db::carriers`, ADR 0043 part 4d-2): the machines whose
    // first middle job for this node it may offer to those who ask, kept
    // apart from their work (`carrier_jobs`), and the machines offered to
    // this node by those it holds at standing.
    "CREATE TABLE carrier_tips (
        machine  TEXT PRIMARY KEY,
        first_ms INTEGER NOT NULL,
        last_ms  INTEGER NOT NULL,
        handed   INTEGER NOT NULL DEFAULT 0,
        ended    INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE carrier_suggestions (
        machine    TEXT PRIMARY KEY,
        descriptor TEXT NOT NULL,
        from_machine TEXT NOT NULL,
        until_ms   INTEGER NOT NULL
    );",
    // What this node carried for others each UTC day, both ways, so carrying
    // keeps within the month's budget (ADR 0043 part 5).
    "CREATE TABLE carried_days (
        day   INTEGER PRIMARY KEY,
        bytes INTEGER NOT NULL
    );",
    // A pairing code for an app reviewer (`osp pair --for-review`): it lasts
    // days, not minutes, so it outlives restarts, and pairs a few devices.
    // Those devices are marked, so ending the review unpairs them.
    "CREATE TABLE review_pairing (
        secret_hash  TEXT PRIMARY KEY,
        expires_ms   INTEGER NOT NULL,
        devices_left INTEGER NOT NULL
    );
    ALTER TABLE devices ADD COLUMN review INTEGER NOT NULL DEFAULT 0;",
    // People who said in a profile a directory gave that they may not be
    // listed, and its date (ADR 0014): forgetting them took that profile
    // too, so this keeps a directory that's behind from listing them again.
    "CREATE TABLE withdrawn_people (
        actor        TEXT PRIMARY KEY,
        published_ms INTEGER NOT NULL,
        noted_ms     INTEGER NOT NULL
    );
    CREATE INDEX withdrawn_people_by_noted ON withdrawn_people(noted_ms);",
    // A vouch is its own signed object, and expires (ADR 0029 section 7).
    // Held: the `Vouch` valid longest from each voucher and kind for this
    // node's owner. Given: the owner's own, one per person and kind, when
    // each is renewed, and whether that person's node has it. Credits given
    // keep only who was credited for which post: the credit itself is a
    // given vouch. Found-early credits held as rows of `vouches`, and sides
    // gathered from reshares, no longer count, so they go.
    "CREATE TABLE held_vouches (
        voucher        TEXT NOT NULL,
        kind           TEXT NOT NULL,
        signed         TEXT NOT NULL,
        valid_until_ms INTEGER NOT NULL,
        heard_ms       INTEGER NOT NULL,
        PRIMARY KEY (voucher, kind)
    );
    CREATE INDEX held_vouches_by_until ON held_vouches(valid_until_ms);
    CREATE TABLE given_vouches (
        subject        TEXT NOT NULL,
        kind           TEXT NOT NULL,
        signed         TEXT NOT NULL,
        valid_until_ms INTEGER NOT NULL,
        renew_ms       INTEGER NOT NULL,
        told           INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (subject, kind)
    );
    CREATE TABLE credits_kept (
        post   TEXT NOT NULL,
        finder TEXT NOT NULL,
        PRIMARY KEY (post, finder)
    );
    INSERT INTO credits_kept (post, finder)
        SELECT post, finder FROM credits_given ORDER BY rowid;
    DROP TABLE credits_given;
    ALTER TABLE credits_kept RENAME TO credits_given;
    DELETE FROM vouches WHERE kind = 'found_early';
    DELETE FROM side_vouches;
    DELETE FROM side_gathered;",
    // Partners (ADR 0023, `db::partners`): for each swarm, the nodes this
    // node swapped its media with, by a completed, checked download either
    // way. Faded bytes each way, the endpoint to fetch from, until when one
    // that sent bad data isn't a partner, and the days each way happened
    // in the last 30. A swarm is the media's author, for now.
    "CREATE TABLE partners (
        swarm        TEXT NOT NULL,
        node         TEXT NOT NULL,
        endpoint     TEXT NOT NULL,
        served_me    REAL NOT NULL DEFAULT 0,
        served_it    REAL NOT NULL DEFAULT 0,
        faded_ms     INTEGER NOT NULL,
        bad_until_ms INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (swarm, node)
    );
    CREATE TABLE partner_days (
        swarm TEXT NOT NULL,
        node  TEXT NOT NULL,
        way   INTEGER NOT NULL,
        day   INTEGER NOT NULL,
        PRIMARY KEY (swarm, node, way, day)
    );",
    // Why each file is kept, one row per reason (ADR 0026 step 1): a file
    // held for several stays until the last goes. `post` is the post a
    // hosting reshare or a distribution commitment is for, '' for the
    // others. Each file kept so far has the one reason it had; a replica is
    // for the post this node reshared, when that's known.
    "CREATE TABLE holds (
        hash     TEXT NOT NULL,
        kind     TEXT NOT NULL,
        post     TEXT NOT NULL DEFAULT '',
        added_ms INTEGER NOT NULL,
        PRIMARY KEY (hash, kind, post)
    );
    CREATE INDEX holds_by_kind ON holds(kind);
    INSERT INTO holds (hash, kind, post, added_ms)
        SELECT hash, class,
               CASE class WHEN 'replica' THEN COALESCE(
                   (SELECT post FROM shared_served WHERE shared_served.blob = blobs.hash), '')
               ELSE '' END,
               added_ms
        FROM blobs;",
    // The community store (ADR 0045 §2.3, `db::community`). Every checked
    // community record, by `seq`, this node's own order of arrival, which
    // peers' cursors count along. `scope` is NULL only for a delete whose
    // target hasn't arrived; `target` is set only on deletes. `epoch` changes
    // if the tables are ever rebuilt, never when records are removed (ADR
    // 0049, 6.0f), and `next_seq` hands out `seq`, so a delete can be given
    // a new one when its scope is learned.
    // Records missing something they depend on wait in `community_pending`,
    // with what each waits for in `community_waits`. `community_cursors` and
    // `community_carried` are for sync (§2.4); subscriptions replaced the
    // second (ADR 0047, below). The views are derived, apart:
    // `COMMUNITY_VIEWS_SCHEMA`.
    "CREATE TABLE community_state (
        singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
        epoch    TEXT NOT NULL,
        next_seq INTEGER NOT NULL
    );
    INSERT INTO community_state (singleton, epoch, next_seq)
        VALUES (1, lower(hex(randomblob(16))), 1);
    CREATE TABLE community_records (
        id           TEXT PRIMARY KEY,
        seq          INTEGER NOT NULL UNIQUE,
        community    TEXT NOT NULL,
        kind         TEXT NOT NULL,
        scope        TEXT,
        actor        TEXT NOT NULL,
        target       TEXT,
        published_ms INTEGER NOT NULL,
        received_ms  INTEGER NOT NULL,
        signed       TEXT NOT NULL
    );
    CREATE INDEX community_records_by_scope ON community_records(community, scope, seq);
    CREATE INDEX community_records_by_target ON community_records(target) WHERE target IS NOT NULL;
    CREATE TABLE community_pending (
        id          TEXT PRIMARY KEY,
        community   TEXT NOT NULL,
        from_node   TEXT,
        arrived_ms  INTEGER NOT NULL,
        signed      TEXT NOT NULL
    );
    CREATE INDEX community_pending_by_community ON community_pending(community);
    CREATE INDEX community_pending_by_arrival ON community_pending(arrived_ms);
    CREATE TABLE community_waits (
        missing TEXT NOT NULL,
        waiting TEXT NOT NULL,
        PRIMARY KEY (missing, waiting)
    );
    CREATE INDEX community_waits_by_waiting ON community_waits(waiting);
    CREATE TABLE community_cursors (
        peer      TEXT NOT NULL,
        community TEXT NOT NULL,
        scope     TEXT NOT NULL,
        after_seq INTEGER NOT NULL,
        epoch     TEXT NOT NULL,
        PRIMARY KEY (peer, community, scope)
    );
    CREATE TABLE community_carried (
        community TEXT NOT NULL,
        peer      TEXT NOT NULL DEFAULT '',
        PRIMARY KEY (community, peer)
    );",
    // The `@-` tags whose evidence changed, to look at again for emerging groups (ADR 0046 §3.2), oldest mark first. A
    // reshare coming or going marks its original's tags, by these triggers
    // on `refs`, so no way a reshare is stored or removed is missed. A
    // trigger can't read the node's clock, so it leaves `since_ms` empty and
    // `tags::stamp_due` fills it in, in the same transaction.
    "CREATE TABLE tags_due (
        tag      TEXT PRIMARY KEY,
        since_ms INTEGER
    );
    CREATE TRIGGER tags_due_on_reshare AFTER INSERT ON refs
    BEGIN
        INSERT OR IGNORE INTO tags_due (tag)
            SELECT tag FROM post_tags WHERE post = new.ref;
    END;
    CREATE TRIGGER tags_due_on_unshare AFTER DELETE ON refs
    BEGIN
        INSERT OR IGNORE INTO tags_due (tag)
            SELECT tag FROM post_tags WHERE post = old.ref;
    END;",
    // Emerging groups under `@-` tags kept between passes, the owner's
    // answers by handle, and the records of groups answered No, which
    // outlive their groups (ADR 0046 §3.3, `db::groups`).
    "CREATE TABLE tag_groups (
        handle      INTEGER PRIMARY KEY,
        tag         TEXT NOT NULL,
        shown       TEXT NOT NULL,
        members     TEXT NOT NULL,
        founders    TEXT NOT NULL,
        days        INTEGER NOT NULL,
        suggested   INTEGER NOT NULL,
        first_ms    INTEGER NOT NULL,
        updated_ms  INTEGER NOT NULL,
        last_act_ms INTEGER NOT NULL
    );
    CREATE INDEX tag_groups_by_tag ON tag_groups(tag);
    CREATE TABLE tag_group_answers (
        handle   INTEGER PRIMARY KEY,
        answer   TEXT NOT NULL,
        until_ms INTEGER
    );
    CREATE TABLE tag_group_dismissed (
        id      INTEGER PRIMARY KEY,
        tag     TEXT NOT NULL,
        shown   TEXT NOT NULL,
        members TEXT NOT NULL,
        at_ms   INTEGER NOT NULL
    );",
    // Kept evidence (ADR 0046 §3.2a, `db::evidence`): one record per counted
    // act, and copies of the reshares and originals behind them once their
    // ordinary copies leave `objects`. The triggers copy an object an act
    // needs as it leaves, and remove acts when their objects are deleted,
    // blocked or hidden, marking the acts' tags.
    "CREATE TABLE tag_acts (
        tag      TEXT NOT NULL,
        resharer TEXT NOT NULL,
        author   TEXT NOT NULL,
        day      INTEGER NOT NULL,
        reshare  TEXT NOT NULL,
        post     TEXT NOT NULL,
        PRIMARY KEY (tag, resharer, author, day)
    );
    CREATE INDEX tag_acts_by_reshare ON tag_acts(reshare);
    CREATE INDEX tag_acts_by_post ON tag_acts(post);
    CREATE INDEX tag_acts_by_resharer ON tag_acts(resharer);
    CREATE INDEX tag_acts_by_author ON tag_acts(author);
    CREATE TABLE tag_act_copies (
        id     TEXT PRIMARY KEY,
        actor  TEXT NOT NULL,
        signed TEXT NOT NULL
    );
    CREATE INDEX tag_act_copies_by_actor ON tag_act_copies(actor);
    CREATE TRIGGER tag_acts_keep_copy BEFORE DELETE ON objects
    WHEN EXISTS (SELECT 1 FROM tag_acts WHERE reshare = old.id)
      OR EXISTS (SELECT 1 FROM tag_acts WHERE post = old.id)
    BEGIN
        INSERT OR IGNORE INTO tag_act_copies (id, actor, signed)
            VALUES (old.id, old.actor, old.signed);
    END;
    CREATE TRIGGER tag_acts_on_delete AFTER INSERT ON tombstones
    BEGIN
        INSERT OR IGNORE INTO tags_due (tag)
            SELECT tag FROM tag_acts WHERE reshare = new.id OR post = new.id;
        DELETE FROM tag_acts WHERE reshare = new.id OR post = new.id;
        DELETE FROM tag_act_copies WHERE id = new.id;
    END;
    CREATE TRIGGER tag_acts_on_hide AFTER INSERT ON hidden_objects
    BEGIN
        INSERT OR IGNORE INTO tags_due (tag)
            SELECT tag FROM tag_acts WHERE reshare = new.id OR post = new.id;
        DELETE FROM tag_acts WHERE reshare = new.id OR post = new.id;
        DELETE FROM tag_act_copies WHERE id = new.id;
    END;
    CREATE TRIGGER tag_acts_on_block AFTER INSERT ON blocks
    BEGIN
        INSERT OR IGNORE INTO tags_due (tag)
            SELECT tag FROM tag_acts
            WHERE (new.kind = 'account' AND (resharer = new.target OR author = new.target))
               OR (new.kind = 'post' AND (reshare = new.target OR post = new.target));
        DELETE FROM tag_acts
            WHERE (new.kind = 'account' AND (resharer = new.target OR author = new.target))
               OR (new.kind = 'post' AND (reshare = new.target OR post = new.target));
        DELETE FROM tag_act_copies
            WHERE (new.kind = 'account' AND actor = new.target)
               OR (new.kind = 'post' AND id = new.target);
    END;",
    // Kept evidence's running totals (ADR 0046 §3.2a, choice 6), so a
    // trim reads what the store holds instead of counting it: each copy's
    // size, the acts, copies and copy bytes in all, each resharer's acts,
    // and each resharer's under each tag. Triggers keep them in the same transaction as the change, and
    // drop a copy as soon as no act needs it or its object is held again.
    "ALTER TABLE tag_act_copies ADD COLUMN bytes INTEGER NOT NULL DEFAULT 0;
    UPDATE tag_act_copies SET bytes = LENGTH(CAST(signed AS BLOB));
    CREATE INDEX tag_acts_by_day ON tag_acts(day);
    CREATE TABLE tag_act_totals (
        id         INTEGER PRIMARY KEY CHECK (id = 0),
        acts       INTEGER NOT NULL,
        copies     INTEGER NOT NULL,
        copy_bytes INTEGER NOT NULL
    );
    INSERT INTO tag_act_totals VALUES (0, (SELECT COUNT(*) FROM tag_acts),
        (SELECT COUNT(*) FROM tag_act_copies),
        (SELECT COALESCE(SUM(bytes), 0) FROM tag_act_copies));
    CREATE TABLE tag_act_resharers (
        resharer TEXT PRIMARY KEY,
        acts     INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX tag_act_resharers_by_acts ON tag_act_resharers(acts);
    INSERT INTO tag_act_resharers SELECT resharer, COUNT(*) FROM tag_acts GROUP BY resharer;
    CREATE TABLE tag_act_counts (
        tag      TEXT NOT NULL,
        resharer TEXT NOT NULL,
        acts     INTEGER NOT NULL,
        PRIMARY KEY (tag, resharer)
    ) WITHOUT ROWID;
    INSERT INTO tag_act_counts SELECT tag, resharer, COUNT(*) FROM tag_acts GROUP BY tag, resharer;
    DROP TRIGGER tag_acts_keep_copy;
    CREATE TRIGGER tag_acts_keep_copy BEFORE DELETE ON objects
    WHEN EXISTS (SELECT 1 FROM tag_acts WHERE reshare = old.id)
      OR EXISTS (SELECT 1 FROM tag_acts WHERE post = old.id)
    BEGIN
        INSERT OR IGNORE INTO tag_act_copies (id, actor, signed, bytes)
            VALUES (old.id, old.actor, old.signed, LENGTH(CAST(old.signed AS BLOB)));
    END;
    CREATE TRIGGER tag_acts_count AFTER INSERT ON tag_acts
    BEGIN
        UPDATE tag_act_totals SET acts = acts + 1;
        INSERT INTO tag_act_resharers VALUES (new.resharer, 1)
            ON CONFLICT (resharer) DO UPDATE SET acts = acts + 1;
        INSERT INTO tag_act_counts VALUES (new.tag, new.resharer, 1)
            ON CONFLICT (tag, resharer) DO UPDATE SET acts = acts + 1;
    END;
    CREATE TRIGGER tag_acts_uncount AFTER DELETE ON tag_acts
    BEGIN
        UPDATE tag_act_totals SET acts = acts - 1;
        UPDATE tag_act_resharers SET acts = acts - 1 WHERE resharer = old.resharer;
        DELETE FROM tag_act_resharers WHERE resharer = old.resharer AND acts <= 0;
        UPDATE tag_act_counts SET acts = acts - 1
            WHERE tag = old.tag AND resharer = old.resharer;
        DELETE FROM tag_act_counts
            WHERE tag = old.tag AND resharer = old.resharer AND acts <= 0;
        DELETE FROM tag_act_copies WHERE id IN (old.reshare, old.post)
            AND NOT EXISTS (SELECT 1 FROM tag_acts WHERE reshare = tag_act_copies.id)
            AND NOT EXISTS (SELECT 1 FROM tag_acts WHERE post = tag_act_copies.id);
    END;
    CREATE TRIGGER tag_act_copies_count AFTER INSERT ON tag_act_copies
    BEGIN
        UPDATE tag_act_totals SET copies = copies + 1, copy_bytes = copy_bytes + new.bytes;
    END;
    CREATE TRIGGER tag_act_copies_uncount AFTER DELETE ON tag_act_copies
    BEGIN
        UPDATE tag_act_totals SET copies = copies - 1, copy_bytes = copy_bytes - old.bytes;
    END;
    CREATE TRIGGER tag_act_copies_held_again AFTER INSERT ON objects
    BEGIN
        DELETE FROM tag_act_copies WHERE id = new.id;
    END;
    DELETE FROM tag_act_copies
        WHERE (NOT EXISTS (SELECT 1 FROM tag_acts WHERE reshare = tag_act_copies.id)
           AND NOT EXISTS (SELECT 1 FROM tag_acts WHERE post = tag_act_copies.id))
           OR EXISTS (SELECT 1 FROM objects WHERE id = tag_act_copies.id);",
    // Kept evidence's marks (ADR 0046 §3.2a, amended 2026-12-02): a pair
    // under a tag with acts on 3 days within the window is marked, and stays
    // marked while it keeps any act, so the trim keeps treating it as an
    // established relationship after dropping its older days. A mark isn't
    // evidence: links, seeds and groups come from acts alone. `today` is
    // the day the last trim ran, for the window (30 days, `TAG_WINDOW_DAYS`),
    // since a trigger can't read the clock. The marks count against the
    // byte budget (`marks`).
    "ALTER TABLE tag_act_totals ADD COLUMN marks INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE tag_act_totals ADD COLUMN today INTEGER NOT NULL DEFAULT 0;
    CREATE TABLE tag_pairs_marked (
        tag TEXT NOT NULL,
        a   TEXT NOT NULL,
        b   TEXT NOT NULL,
        PRIMARY KEY (tag, a, b)
    ) WITHOUT ROWID;
    CREATE TRIGGER tag_pairs_count AFTER INSERT ON tag_pairs_marked
    BEGIN
        UPDATE tag_act_totals SET marks = marks + 1;
    END;
    CREATE TRIGGER tag_pairs_uncount AFTER DELETE ON tag_pairs_marked
    BEGIN
        UPDATE tag_act_totals SET marks = marks - 1;
    END;
    INSERT INTO tag_pairs_marked
        SELECT tag, MIN(resharer, author), MAX(resharer, author) FROM tag_acts
        GROUP BY tag, MIN(resharer, author), MAX(resharer, author)
        HAVING COUNT(DISTINCT day) >= 3;
    CREATE TRIGGER tag_pairs_mark AFTER INSERT ON tag_acts
    WHEN (SELECT COUNT(*) FROM (
            SELECT day FROM tag_acts
            WHERE tag = new.tag AND resharer = new.resharer AND author = new.author
              AND day > (SELECT today FROM tag_act_totals) - 30
            UNION
            SELECT day FROM tag_acts
            WHERE tag = new.tag AND resharer = new.author AND author = new.resharer
              AND day > (SELECT today FROM tag_act_totals) - 30)) >= 3
    BEGIN
        INSERT OR IGNORE INTO tag_pairs_marked
            VALUES (new.tag, MIN(new.resharer, new.author), MAX(new.resharer, new.author));
    END;
    CREATE TRIGGER tag_pairs_unmark AFTER DELETE ON tag_acts
    WHEN NOT EXISTS (SELECT 1 FROM tag_acts
                     WHERE tag = old.tag AND resharer = old.resharer AND author = old.author)
     AND NOT EXISTS (SELECT 1 FROM tag_acts
                     WHERE tag = old.tag AND resharer = old.author AND author = old.resharer)
    BEGIN
        DELETE FROM tag_pairs_marked
            WHERE tag = old.tag AND a = MIN(old.resharer, old.author)
              AND b = MAX(old.resharer, old.author);
    END;",
    // Subscriptions (ADR 0047 §4.1, `db::subscriptions`), in place of
    // `community_carried`: one row a community this node subscribes to, its
    // state, when it began, and the participation record signed for it
    // (none for one carried before subscriptions). `community_peers` holds
    // the nodes it's pulled from, the contact given on subscribing among
    // them; 4.2 adds what kind of peer each is. A carried community, which
    // only test builds could make, becomes an active subscription.
    "CREATE TABLE community_subscriptions (
        community   TEXT PRIMARY KEY,
        state       TEXT NOT NULL CHECK (state IN ('checking', 'active', 'paused')),
        since_ms    INTEGER NOT NULL,
        declaration TEXT
    );
    CREATE TABLE community_peers (
        community TEXT NOT NULL,
        peer      TEXT NOT NULL,
        added_ms  INTEGER NOT NULL,
        PRIMARY KEY (community, peer)
    );
    INSERT INTO community_subscriptions (community, state, since_ms)
        SELECT DISTINCT community, 'active', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)
        FROM community_carried;
    INSERT INTO community_peers (community, peer, added_ms)
        SELECT community, peer, CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)
        FROM community_carried WHERE peer != '';
    DROP TABLE community_carried;",
    // Community peers in kinds (ADR 0047 §4.2, `db::community_peers`): a
    // potential peer, from the owner's contact or a referral, is tried at
    // most 3 times a day apart (`tries`, `tried_ms`); one that serves a
    // checked record is reachable while it has done so in the last 14 days
    // (`served_ms`), and is asked for referrals once a day (`asked_ms`); one
    // that didn't answer isn't picked again for an hour (`failed_ms`). A
    // subscriber's introduction of itself makes a potential peer too.
    // `community_excluded` holds the peers whose tries ran out, not taken
    // from a referral again for 30 days; `community_referred` what each
    // referrer gave a day; `community_tries` the node's tries a day. The
    // salt picks each day's 8 referrals, the same all day. Peers carried
    // over from before were pulled from, so they're reachable.
    "ALTER TABLE community_peers ADD COLUMN kind TEXT NOT NULL DEFAULT 'potential'
        CHECK (kind IN ('potential', 'reachable'));
    ALTER TABLE community_peers ADD COLUMN source TEXT NOT NULL DEFAULT 'contact'
        CHECK (source IN ('contact', 'referral', 'introduction'));
    ALTER TABLE community_peers ADD COLUMN referrer TEXT;
    ALTER TABLE community_peers ADD COLUMN tries INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_peers ADD COLUMN tried_ms INTEGER;
    ALTER TABLE community_peers ADD COLUMN served_ms INTEGER;
    ALTER TABLE community_peers ADD COLUMN asked_ms INTEGER;
    ALTER TABLE community_peers ADD COLUMN failed_ms INTEGER;
    CREATE INDEX community_peers_by_kind ON community_peers(kind, community);
    CREATE INDEX community_peers_by_peer ON community_peers(peer);
    UPDATE community_peers SET kind = 'reachable', served_ms = added_ms
        WHERE community IN (SELECT community FROM community_subscriptions
                            WHERE state != 'checking');
    CREATE TABLE community_excluded (
        community TEXT NOT NULL,
        peer      TEXT NOT NULL,
        until_ms  INTEGER NOT NULL,
        PRIMARY KEY (community, peer)
    );
    CREATE TABLE community_referred (
        community TEXT NOT NULL,
        referrer  TEXT NOT NULL,
        day       INTEGER NOT NULL,
        count     INTEGER NOT NULL,
        PRIMARY KEY (community, referrer, day)
    );
    CREATE TABLE community_tries (
        day   INTEGER PRIMARY KEY,
        count INTEGER NOT NULL
    );
    ALTER TABLE community_state ADD COLUMN referral_salt TEXT;
    UPDATE community_state SET referral_salt = lower(hex(randomblob(16)));",
    // The community views gain the files live records use (ADR 0047 §4.3):
    // dropped, so `Db::open` builds them again from the records.
    "DROP TABLE IF EXISTS community_live; DROP TABLE IF EXISTS community_founding;
    DROP TABLE IF EXISTS community_members; DROP TABLE IF EXISTS community_media;",
    // Scarcity first (ADR 0047 §4.4, `db::community_copies`): what other
    // subscribers claim to hold of a community's files, and when a piece
    // of each last checked out; the node's estimating checks a day by
    // file; copies waiting to be let go, or kept after a release was
    // cancelled; peers whose claims aren't taken for a while, after they
    // sent bad data or couldn't send what they had just claimed; and when
    // each peer was last asked `have`.
    "CREATE TABLE community_copies (
        community    TEXT NOT NULL,
        blob         TEXT NOT NULL,
        peer         TEXT NOT NULL,
        claimed_ms   INTEGER NOT NULL,
        confirmed_ms INTEGER,
        PRIMARY KEY (community, blob, peer)
    );
    CREATE TABLE community_checks (
        day   INTEGER NOT NULL,
        blob  TEXT NOT NULL,
        count INTEGER NOT NULL,
        PRIMARY KEY (day, blob)
    );
    CREATE TABLE community_releases (
        community     TEXT NOT NULL,
        blob          TEXT NOT NULL,
        due_ms        INTEGER,
        kept_until_ms INTEGER,
        PRIMARY KEY (community, blob)
    );
    CREATE TABLE community_doubted (
        community TEXT NOT NULL,
        peer      TEXT NOT NULL,
        until_ms  INTEGER NOT NULL,
        PRIMARY KEY (community, peer)
    );
    ALTER TABLE community_peers ADD COLUMN have_ms INTEGER;",
    // One budget (ADR 0047 §4.5, `db::community_budget`): each record's size
    // in bytes, as the budget counts it; `community_deps` what each record
    // depends on beyond its founding record, so none is removed while a
    // kept one needs it; a subscription's own cap (`limit_mb`), whether it
    // was paused because its essential records didn't fit (`room_paused`),
    // and whether ordinary records were passed over for room (`behind`),
    // so its cursors start again once room comes; the scopes a community
    // must read from a peer to its end before it shows anything again
    // (`community_catch_up`), and whether that's because an essential
    // record didn't fit (`out_of_date`); former subscriptions, whose
    // founding record and the owner's own declarations stay within the
    // budget; and tombstones, the target and author of each delete removed
    // for room, so what it deleted never shows again. Records waiting for
    // one they depend on count too, by size and whether they're essential.
    // Communities with records and no subscription are former ones.
    "ALTER TABLE community_records ADD COLUMN bytes INTEGER NOT NULL DEFAULT 0;
    UPDATE community_records SET bytes = length(CAST(signed AS BLOB));
    ALTER TABLE community_pending ADD COLUMN bytes INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_pending ADD COLUMN essential INTEGER NOT NULL DEFAULT 0;
    UPDATE community_pending SET bytes = length(CAST(signed AS BLOB));
    CREATE TABLE community_tombstones (
        community TEXT NOT NULL,
        target    TEXT NOT NULL,
        actor     TEXT NOT NULL,
        PRIMARY KEY (community, target)
    );
    CREATE INDEX community_records_by_age ON community_records(community, published_ms, seq);
    CREATE TABLE community_deps (
        record TEXT NOT NULL,
        needs  TEXT NOT NULL,
        PRIMARY KEY (needs, record)
    );
    CREATE INDEX community_deps_by_record ON community_deps(record);
    ALTER TABLE community_subscriptions ADD COLUMN limit_mb INTEGER;
    ALTER TABLE community_subscriptions ADD COLUMN room_paused INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_subscriptions ADD COLUMN behind INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE community_subscriptions ADD COLUMN out_of_date INTEGER NOT NULL DEFAULT 0;
    CREATE TABLE community_catch_up (
        community TEXT NOT NULL,
        scope     TEXT NOT NULL,
        PRIMARY KEY (community, scope)
    );
    CREATE TABLE community_former (
        community TEXT PRIMARY KEY,
        ended_ms  INTEGER NOT NULL
    );
    INSERT INTO community_former (community, ended_ms)
        SELECT DISTINCT community, CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)
        FROM community_records
        WHERE community NOT IN (SELECT community FROM community_subscriptions);",
    // Membership vouchers (ADR 0048 §5.2, `db::community_walk`): each one
    // taken in, with what the rules read of it and its walk's verdict:
    // `todo` until walked, then `valid`, `waiting` (on the vouchers in
    // `community_walk_waits`), `refused` or `displaced` (its period admits
    // a lower ID). A refused or displaced voucher's record goes and its row
    // stays, so a voucher naming it passes over it the same way on every
    // node, and it isn't taken in again. Any other voucher's row goes with
    // its record.
    "CREATE TABLE community_walk (
        id           TEXT PRIMARY KEY,
        community    TEXT NOT NULL,
        issuer       TEXT NOT NULL,
        subject      TEXT NOT NULL,
        period       INTEGER NOT NULL,
        published_ms INTEGER NOT NULL,
        basis        TEXT NOT NULL,
        verdict      TEXT NOT NULL,
        reason       TEXT
    );
    CREATE INDEX community_walk_by_period
        ON community_walk(community, issuer, subject, period);
    CREATE INDEX community_walk_by_verdict ON community_walk(community, verdict, published_ms);
    CREATE TABLE community_walk_waits (
        missing TEXT NOT NULL,
        voucher TEXT NOT NULL,
        PRIMARY KEY (missing, voucher)
    );
    CREATE INDEX community_walk_waits_by_voucher ON community_walk_waits(voucher);
    CREATE TRIGGER community_walk_forget AFTER DELETE ON community_records
    WHEN OLD.kind = 'membership_voucher'
    BEGIN
        DELETE FROM community_walk
            WHERE id = OLD.id AND verdict NOT IN ('refused', 'displaced');
        DELETE FROM community_walk_waits WHERE voucher = OLD.id;
    END;",
    // Issuing vouchers and keeping their chain (ADR 0048 §5.1, §5.2, part
    // 5.2c, `db::community_vouching`): the days each subject's node served
    // this one qualifying work, by community (filled by `fixture_work`
    // until 5.1 records real work); the owner's vouching switch; the date
    // before which this node dropped chain links for room, which makes it a
    // partial history carrier; and the node's hour of the day to vouch, at
    // random, with the last day it did.
    "CREATE TABLE community_work_days (
        community TEXT NOT NULL,
        subject   TEXT NOT NULL,
        day       INTEGER NOT NULL,
        PRIMARY KEY (community, subject, day)
    );
    ALTER TABLE community_subscriptions ADD COLUMN vouching INTEGER NOT NULL DEFAULT 1;
    ALTER TABLE community_subscriptions ADD COLUMN history_from_ms INTEGER;
    CREATE TABLE community_vouching (
        singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
        hour_ms   INTEGER NOT NULL,
        last_day  INTEGER
    );
    INSERT INTO community_vouching (singleton, hour_ms)
        VALUES (1, abs(random() % 86400000));",
    // Who sent a fetch event's bytes, kept beside it so a summed event's
    // `from_author` counts all of them (ADR 0033): never part of the event.
    "ALTER TABLE events ADD COLUMN sources TEXT",
    // Derived standing (ADR 0048 §5.3, part 5.3b, `db::community_standing`):
    // each identity's standing in each community, as of the last refresh,
    // with when it next changes if no record comes. Triggers mark the
    // identities a change names as dirty, '*' for a whole community when
    // its founding record comes or goes, and a refresh recomputes only
    // those and the ones whose time has come. `community_pending_links`
    // names the author of each withdrawal or reactivation waiting in
    // `community_pending`, written as it goes in; it marks the author when
    // it comes and when it goes. Every subscribed community is derived in
    // full on its first refresh. A link already waiting before this isn't
    // named: it's stored or dropped within the pending table's 20 minutes.
    "CREATE TABLE community_standing (
        community      TEXT NOT NULL,
        identity       TEXT NOT NULL,
        status         TEXT NOT NULL CHECK (status IN
                           ('member', 'lapsed', 'withdrawn', 'restricted', 'pending', 'never')),
        status_ms      INTEGER,
        level          TEXT NOT NULL,
        office         TEXT,
        link_pending   INTEGER NOT NULL,
        next_change_ms INTEGER,
        PRIMARY KEY (community, identity)
    );
    CREATE INDEX community_standing_by_change ON community_standing(community, next_change_ms);
    CREATE TABLE community_standing_dirty (
        community TEXT NOT NULL,
        identity  TEXT NOT NULL,
        PRIMARY KEY (community, identity)
    );
    CREATE INDEX community_walk_by_subject ON community_walk(community, subject);
    CREATE INDEX community_records_links ON community_records(community, actor)
        WHERE kind IN ('membership_withdrawal', 'membership_reactivation');
    CREATE TRIGGER community_standing_voucher_in AFTER INSERT ON community_walk
    BEGIN
        INSERT OR IGNORE INTO community_standing_dirty VALUES (NEW.community, NEW.subject);
    END;
    CREATE TRIGGER community_standing_voucher_verdict AFTER UPDATE OF verdict ON community_walk
    BEGIN
        INSERT OR IGNORE INTO community_standing_dirty VALUES (NEW.community, NEW.subject);
    END;
    CREATE TRIGGER community_standing_voucher_out AFTER DELETE ON community_walk
    BEGIN
        INSERT OR IGNORE INTO community_standing_dirty VALUES (OLD.community, OLD.subject);
    END;
    CREATE TRIGGER community_standing_record_in AFTER INSERT ON community_records
    WHEN NEW.id = NEW.community
      OR NEW.kind IN ('membership_withdrawal', 'membership_reactivation')
    BEGIN
        INSERT OR IGNORE INTO community_standing_dirty VALUES (NEW.community,
            CASE WHEN NEW.id = NEW.community THEN '*' ELSE NEW.actor END);
    END;
    CREATE TRIGGER community_standing_record_out AFTER DELETE ON community_records
    WHEN OLD.id = OLD.community
      OR OLD.kind IN ('membership_withdrawal', 'membership_reactivation')
    BEGIN
        INSERT OR IGNORE INTO community_standing_dirty VALUES (OLD.community,
            CASE WHEN OLD.id = OLD.community THEN '*' ELSE OLD.actor END);
    END;
    CREATE TABLE community_pending_links (
        id        TEXT PRIMARY KEY,
        community TEXT NOT NULL,
        author    TEXT NOT NULL
    );
    CREATE INDEX community_pending_links_by_author ON community_pending_links(community, author);
    CREATE TRIGGER community_standing_link_waits AFTER INSERT ON community_pending_links
    BEGIN
        INSERT OR IGNORE INTO community_standing_dirty VALUES (NEW.community, NEW.author);
    END;
    CREATE TRIGGER community_standing_link_waits_no_more AFTER DELETE ON community_pending
    BEGIN
        INSERT OR IGNORE INTO community_standing_dirty
            SELECT community, author FROM community_pending_links WHERE id = OLD.id;
        DELETE FROM community_pending_links WHERE id = OLD.id;
    END;
    CREATE TRIGGER community_standing_unsubscribed AFTER DELETE ON community_subscriptions
    BEGIN
        DELETE FROM community_standing WHERE community = OLD.community;
        DELETE FROM community_standing_dirty WHERE community = OLD.community;
        DELETE FROM community_pending_links WHERE community = OLD.community;
    END;
    INSERT INTO community_standing_dirty (community, identity)
        SELECT community, '*' FROM community_subscriptions;",
    // Leaving and rejoining (ADR 0048 §5.3, part 5.3c,
    // `db::membership_outbox`). `membership_own`: every withdrawal and
    // reactivation the owner's node signed, kept for good apart from the
    // budget and from delivery, so a node whose remains went still knows
    // its owner's chain. `membership_held`: the latest time the node saw its
    // owner hold recognized membership in each community, kept after the
    // vouchers that showed it go; private. `membership_departures`: an
    // unsubscribe whose publicity couldn't be decided, as a link of the
    // owner's was waiting for one the node never signed; decided on
    // subscribing again. `membership_outbox`: delivery of the owner's
    // withdrawal from each community it left as a recognized member, and
    // how it ended (3 held, or 30 days without); its delivery list, each
    // peer with its tries, when it may be tried next, and whether it
    // answered held, until delivery ends. `membership_rejoining`: the
    // subscriptions that haven't yet read a peer's membership list to its
    // end, which sign no link and vouch for no one until they have.
    "CREATE TABLE membership_own (
        id           TEXT PRIMARY KEY,
        community    TEXT NOT NULL,
        published_ms INTEGER NOT NULL,
        signed       TEXT NOT NULL
    );
    CREATE INDEX membership_own_by_community ON membership_own(community, published_ms);
    CREATE TABLE membership_held (
        community TEXT PRIMARY KEY,
        held_ms   INTEGER NOT NULL
    );
    CREATE TABLE membership_departures (
        community   TEXT PRIMARY KEY,
        departed_ms INTEGER NOT NULL
    );
    CREATE TABLE membership_outbox (
        community TEXT PRIMARY KEY,
        record    TEXT NOT NULL REFERENCES membership_own(id),
        queued_ms INTEGER NOT NULL,
        state     TEXT NOT NULL DEFAULT 'delivering'
                      CHECK (state IN ('delivering', 'delivered', 'gave_up')),
        held      INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE membership_outbox_peers (
        community TEXT NOT NULL,
        peer      TEXT NOT NULL,
        tries     INTEGER NOT NULL DEFAULT 0,
        next_ms   INTEGER NOT NULL,
        held      INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (community, peer)
    );
    CREATE TABLE membership_rejoining (
        community TEXT PRIMARY KEY
    );",
    // Leaving and rejoining, the review's safeguards (ADR 0048 §5.3, part
    // 5.3c, `db::membership_outbox`): an undecided leaving keeps the owner's
    // signed links it held then, stored or waiting, not only its time, so
    // rejoining through a peer that lacks them can't make them disappear.
    // They're stored again on rejoining, and the leaving is decided only
    // once every one of them is held; until then the node signs and vouches
    // for nothing there.
    "CREATE TABLE membership_departure_links (
        id           TEXT PRIMARY KEY,
        community    TEXT NOT NULL,
        published_ms INTEGER NOT NULL,
        signed       TEXT NOT NULL
    );
    CREATE INDEX membership_departure_links_by_community
        ON membership_departure_links(community, published_ms);",
    // Writer (ADR 0048 §5.4, part 5.4a): a nominator's nominations, read to
    // keep them within one live per subject and 10 at once.
    "CREATE INDEX community_records_nominations ON community_records(community, actor)
        WHERE kind = 'nomination'",
    // Writer in the standing table (ADR 0048 §5.4, part 5.4b): each Writer
    // recognition held, by subject and by moderator, written on intake
    // (and here from the records already held) and gone with its record. A
    // recognition coming or going marks its subject dirty, and so does an
    // acceptance or resignation, whose author is the subject. A moderator
    // whose records change marks the subjects they recognized
    // (`db::community_standing::refresh`). Every subscribed community is
    // derived again.
    "CREATE TABLE community_recognitions (
        id           TEXT PRIMARY KEY,
        community    TEXT NOT NULL,
        moderator    TEXT NOT NULL,
        subject      TEXT NOT NULL,
        published_ms INTEGER NOT NULL
    );
    CREATE INDEX community_recognitions_by_subject ON community_recognitions(community, subject);
    CREATE INDEX community_recognitions_by_moderator
        ON community_recognitions(community, moderator);
    CREATE INDEX community_records_answers ON community_records(community, actor)
        WHERE kind IN ('writer_acceptance', 'writer_resignation');
    CREATE TRIGGER community_recognitions_forget AFTER DELETE ON community_records
    WHEN OLD.kind = 'writer_recognition'
    BEGIN
        DELETE FROM community_recognitions WHERE id = OLD.id;
    END;
    CREATE TRIGGER community_standing_recognition_in AFTER INSERT ON community_recognitions
    BEGIN
        INSERT OR IGNORE INTO community_standing_dirty VALUES (NEW.community, NEW.subject);
    END;
    CREATE TRIGGER community_standing_recognition_out AFTER DELETE ON community_recognitions
    BEGIN
        INSERT OR IGNORE INTO community_standing_dirty VALUES (OLD.community, OLD.subject);
    END;
    DROP TRIGGER community_standing_record_in;
    DROP TRIGGER community_standing_record_out;
    CREATE TRIGGER community_standing_record_in AFTER INSERT ON community_records
    WHEN NEW.id = NEW.community
      OR NEW.kind IN ('membership_withdrawal', 'membership_reactivation',
                      'writer_acceptance', 'writer_resignation')
    BEGIN
        INSERT OR IGNORE INTO community_standing_dirty VALUES (NEW.community,
            CASE WHEN NEW.id = NEW.community THEN '*' ELSE NEW.actor END);
    END;
    CREATE TRIGGER community_standing_record_out AFTER DELETE ON community_records
    WHEN OLD.id = OLD.community
      OR OLD.kind IN ('membership_withdrawal', 'membership_reactivation',
                      'writer_acceptance', 'writer_resignation')
    BEGIN
        INSERT OR IGNORE INTO community_standing_dirty VALUES (OLD.community,
            CASE WHEN OLD.id = OLD.community THEN '*' ELSE OLD.actor END);
    END;
    INSERT OR IGNORE INTO community_standing_dirty (community, identity)
        SELECT community, '*' FROM community_subscriptions;",
    // Real community work (ADR 0048 §5.1, part 5.1b, `db::community_work`):
    // items waiting for their endpoint's day assignment and when each was
    // last asked for; the assignments kept and whether one changed; which
    // endpoints each work row came from; endpoints whose work doesn't count
    // here for now; and this node's own day workers, fixed in advance.
    // An assignment keeps when its profile and that profile's key date
    // from, so a later profile or revocation stops it being used.
    // Fixture rows get the empty source, so no penalty touches them.
    "CREATE TABLE community_work_pending (
        community TEXT NOT NULL,
        endpoint  TEXT NOT NULL,
        day       INTEGER NOT NULL,
        authors   TEXT NOT NULL,
        noted_ms  INTEGER NOT NULL,
        PRIMARY KEY (community, endpoint, day, authors)
    );
    CREATE TABLE community_work_asks (
        community TEXT NOT NULL,
        endpoint  TEXT NOT NULL,
        day       INTEGER NOT NULL,
        asked_ms  INTEGER NOT NULL,
        PRIMARY KEY (community, endpoint, day)
    );
    CREATE TABLE community_work_assignments (
        community  TEXT NOT NULL,
        endpoint   TEXT NOT NULL,
        day        INTEGER NOT NULL,
        identity   TEXT NOT NULL,
        state      INTEGER NOT NULL,
        profile_ms INTEGER NOT NULL,
        key_ms     INTEGER,
        PRIMARY KEY (community, endpoint, day)
    );
    CREATE TABLE community_work_sources (
        community TEXT NOT NULL,
        subject   TEXT NOT NULL,
        day       INTEGER NOT NULL,
        endpoint  TEXT NOT NULL,
        PRIMARY KEY (community, subject, day, endpoint)
    );
    CREATE INDEX community_work_sources_by_endpoint
        ON community_work_sources(community, endpoint, day);
    CREATE TRIGGER community_work_sources_forget AFTER DELETE ON community_work_days
    BEGIN
        DELETE FROM community_work_sources
            WHERE community = OLD.community AND subject = OLD.subject AND day = OLD.day;
    END;
    INSERT INTO community_work_sources (community, subject, day, endpoint)
        SELECT community, subject, day, '' FROM community_work_days;
    CREATE TABLE community_work_blocks (
        community TEXT NOT NULL,
        endpoint  TEXT NOT NULL,
        until_ms  INTEGER NOT NULL,
        PRIMARY KEY (community, endpoint)
    );
    CREATE TABLE community_day_workers (
        community TEXT NOT NULL,
        day       INTEGER NOT NULL,
        identity  TEXT NOT NULL,
        PRIMARY KEY (community, day)
    );",
    // Asks of reachable peers for referrals (ADR 0047 §4.2, amended
    // 2026-12-07, `db::community_peers`), kept for a rolling day: when,
    // whether it was a retry after an unsuccessful ask, and whether it was
    // answered with a referral (NULL while it's under way).
    "CREATE TABLE community_referral_asks (
        community TEXT NOT NULL,
        peer      TEXT NOT NULL,
        at_ms     INTEGER NOT NULL,
        retry     INTEGER NOT NULL,
        answered  INTEGER
    );
    CREATE INDEX community_referral_asks_by_peer
        ON community_referral_asks(community, peer, at_ms);
    CREATE INDEX community_referral_asks_by_time ON community_referral_asks(at_ms);",
    // Picking sources for a community's file (ADR 0047 §4.4, amended
    // 2026-12-07, `db::community_copies`): a peer's latest word that it
    // doesn't hold the file, or a failure to reach it for the file, until a
    // claim or a confirmation comes after it. Never held against the peer.
    "CREATE TABLE community_unheld (
        community   TEXT NOT NULL,
        blob        TEXT NOT NULL,
        peer        TEXT NOT NULL,
        at_ms       INTEGER NOT NULL,
        unreachable INTEGER NOT NULL,
        PRIMARY KEY (community, blob, peer)
    );
    CREATE INDEX community_unheld_by_time ON community_unheld(at_ms);",
    // A potential peer's tries that it answered busy (ADR 0047 §4.2, busy peers): one
    // that ran out of tries with any of them busy is dropped, not excluded.
    "ALTER TABLE community_peers ADD COLUMN busy_tries INTEGER NOT NULL DEFAULT 0;",
    // ADR 0051's exploratory variants, removed since: the node's own
    // running time, which stays (`db::online`); a deferral clock, in
    // that time, for each community file it lacks and can't yet tell is
    // scarce; the estimating checks of the last 24 hours, for the rolling
    // allowances; and when each community peer was last out of reach, not
    // as busy.
    "CREATE TABLE node_online (
        id        INTEGER PRIMARY KEY CHECK (id = 0),
        online_ms INTEGER NOT NULL,
        last_ms   INTEGER NOT NULL
    );
    CREATE TABLE community_deferrals (
        community   TEXT NOT NULL,
        blob        TEXT NOT NULL,
        since_ms    INTEGER NOT NULL,
        eligible_ms INTEGER,
        PRIMARY KEY (community, blob)
    );
    CREATE TABLE community_check_times (
        at_ms INTEGER NOT NULL,
        blob  TEXT NOT NULL
    );
    CREATE INDEX community_check_times_by_time ON community_check_times(at_ms);
    ALTER TABLE community_peers ADD COLUMN unreached_ms INTEGER;",
    // Ordinary distribution (ADR 0047, amended 2026-12-10,
    // `db::community_distribution`): for each community file this node
    // fetched, or its owner opened, why it's wanted, when it came, and when
    // it was last used: served to another node, or opened.
    "CREATE TABLE community_use (
        community  TEXT NOT NULL,
        blob       TEXT NOT NULL,
        why        TEXT NOT NULL,
        wanted_ms  INTEGER NOT NULL,
        fetched_ms INTEGER,
        used_ms    INTEGER,
        PRIMARY KEY (community, blob)
    );
    CREATE INDEX community_use_by_blob ON community_use(blob);",
    // A newcomer's first fill (ADR 0047, amended 2026-12-10,
    // `db::community_fill`): one a subscription, with the node's online
    // time as it began, when a peer's list of posts was first read to its
    // end, and how it ended; and what each peer asked said of each file.
    "CREATE TABLE community_fill (
        community  TEXT PRIMARY KEY,
        began_ms   INTEGER NOT NULL,
        online_ms  INTEGER NOT NULL,
        listed_ms  INTEGER,
        ended_ms   INTEGER,
        ended      TEXT
    );
    CREATE TABLE community_fill_answers (
        community TEXT NOT NULL,
        blob      TEXT NOT NULL,
        peer      TEXT NOT NULL,
        held      INTEGER NOT NULL,
        at_ms     INTEGER NOT NULL,
        PRIMARY KEY (community, blob, peer)
    );",
    // Authors' profiles passed on within communities (ADR 0047 item 5,
    // `db::community_authors`): the newest checked profile of each author
    // of posts held, apart from `profiles`; and when each author lacking
    // one, or whose node didn't answer where it said, is due to be asked
    // about.
    "CREATE TABLE community_authors (
        actor        TEXT PRIMARY KEY,
        published_ms INTEGER NOT NULL,
        signed       TEXT NOT NULL,
        at_ms        INTEGER NOT NULL
    );
    CREATE TABLE community_author_asks (
        actor  TEXT PRIMARY KEY,
        due_ms INTEGER NOT NULL,
        tries  INTEGER NOT NULL,
        stale  INTEGER NOT NULL
    );",
    // Hosting notifications (ADR 0047, part E, `db::community_hosting`):
    // those waiting to go; who announced a copy of the owner's files, and
    // when its piece check passed; authors' nodes to ask `who_hosts`; and
    // the hosts they named.
    "CREATE TABLE community_hosting_out (
        community TEXT NOT NULL,
        blob      TEXT NOT NULL,
        author    TEXT NOT NULL,
        queued_ms INTEGER NOT NULL,
        due_ms    INTEGER NOT NULL,
        tries     INTEGER NOT NULL,
        PRIMARY KEY (community, blob, author)
    );
    CREATE INDEX community_hosting_out_due ON community_hosting_out(community, due_ms);
    CREATE TABLE community_announcers (
        community    TEXT NOT NULL,
        blob         TEXT NOT NULL,
        endpoint     TEXT NOT NULL,
        announced_ms INTEGER NOT NULL,
        checked_ms   INTEGER,
        tried_ms     INTEGER,
        PRIMARY KEY (community, blob, endpoint)
    );
    CREATE INDEX community_announcers_by_time ON community_announcers(announced_ms);
    CREATE TABLE community_who_hosts (
        community TEXT NOT NULL,
        blob      TEXT NOT NULL,
        author    TEXT NOT NULL,
        due_ms    INTEGER,
        asked_ms  INTEGER,
        PRIMARY KEY (community, blob, author)
    );
    CREATE TABLE community_named (
        community TEXT NOT NULL,
        blob      TEXT NOT NULL,
        host      TEXT NOT NULL,
        named_ms  INTEGER NOT NULL,
        PRIMARY KEY (community, blob, host)
    );",
    // The growing wait (ADR 0047, part F, `db::community_copies`): how many
    // times a source turned a file down or missed it, its wait over each
    // time, and when its wait ends; and the files the node tried and
    // failed to fetch, which wait behind the rest (`db::community_failed`).
    "ALTER TABLE community_unheld ADD COLUMN strikes INTEGER NOT NULL DEFAULT 1;
    ALTER TABLE community_unheld ADD COLUMN until_ms INTEGER NOT NULL DEFAULT 0;
    UPDATE community_unheld SET until_ms = at_ms + 2 * 60 * 60 * 1000;
    CREATE TABLE community_failed (
        community TEXT NOT NULL,
        blob      TEXT NOT NULL,
        first_ms  INTEGER NOT NULL,
        last_ms   INTEGER NOT NULL,
        fails     INTEGER NOT NULL,
        PRIMARY KEY (community, blob)
    );
    CREATE INDEX community_failed_by_time ON community_failed(last_ms);",
    // ADR 0047, amended 2026-12-11: a file's own wait, the credible
    // evidence that ends it early (`db::community_file_wait`), and the
    // short waits a source gets for a new post's file known to exist.
    "CREATE TABLE community_file_waits (
        community TEXT NOT NULL,
        blob      TEXT NOT NULL,
        empty     INTEGER NOT NULL,
        at_ms     INTEGER NOT NULL,
        until_ms  INTEGER NOT NULL,
        PRIMARY KEY (community, blob)
    );
    CREATE INDEX community_file_waits_by_time ON community_file_waits(at_ms);
    CREATE TABLE community_file_evidence (
        community TEXT NOT NULL,
        blob      TEXT NOT NULL,
        peer      TEXT NOT NULL,
        at_ms     INTEGER NOT NULL,
        PRIMARY KEY (community, blob, peer)
    );
    CREATE INDEX community_file_evidence_by_time ON community_file_evidence(at_ms);
    ALTER TABLE community_unheld ADD COLUMN shorts INTEGER NOT NULL DEFAULT 0;",
    // ADR 0047, amended 2026-12-13: holders announce
    // (`db::community_announce`). The files this node announces, kept while
    // their posts are new so none goes twice; the sources announced to it;
    // the announcements of posts it hasn't seen yet; a file's own wait
    // apart from a wait for a busy source, and the early ends of that.
    "CREATE TABLE community_announce_out (
        community TEXT NOT NULL,
        blob      TEXT NOT NULL,
        author    INTEGER NOT NULL,
        queued_ms INTEGER NOT NULL,
        sent_ms   INTEGER,
        PRIMARY KEY (community, blob)
    );
    CREATE INDEX community_announce_out_by_time ON community_announce_out(queued_ms);
    CREATE TABLE community_announced (
        community TEXT NOT NULL,
        blob      TEXT NOT NULL,
        peer      TEXT NOT NULL,
        at_ms     INTEGER NOT NULL,
        PRIMARY KEY (community, blob, peer)
    );
    CREATE INDEX community_announced_by_time ON community_announced(at_ms);
    CREATE TABLE community_announce_unseen (
        community TEXT NOT NULL,
        blob      TEXT NOT NULL,
        peer      TEXT NOT NULL,
        at_ms     INTEGER NOT NULL,
        PRIMARY KEY (community, blob, peer)
    );
    CREATE INDEX community_announce_unseen_by_time ON community_announce_unseen(at_ms);
    CREATE TABLE community_busy_wait_ends (
        community TEXT NOT NULL,
        blob      TEXT NOT NULL,
        at_ms     INTEGER NOT NULL
    );
    CREATE INDEX community_busy_wait_ends_by_file ON community_busy_wait_ends(community, blob);
    ALTER TABLE community_file_waits ADD COLUMN own_until_ms INTEGER NOT NULL DEFAULT 0;
    UPDATE community_file_waits SET own_until_ms = until_ms WHERE empty > 0;",
    // ADR 0047, amended 2026-12-13, item 9: recovery from missed
    // announcements. Who this node asked about which file, and how often;
    // and the peers that asked it about a file it lacked, to tell first.
    "CREATE TABLE community_recovery_asks (
        community TEXT NOT NULL,
        blob      TEXT NOT NULL,
        peer      TEXT NOT NULL,
        asks      INTEGER NOT NULL,
        last_ms   INTEGER NOT NULL,
        PRIMARY KEY (community, blob, peer)
    );
    CREATE INDEX community_recovery_asks_by_time ON community_recovery_asks(last_ms);
    CREATE TABLE community_announce_notes (
        community TEXT NOT NULL,
        blob      TEXT NOT NULL,
        peer      TEXT NOT NULL,
        at_ms     INTEGER NOT NULL,
        PRIMARY KEY (community, blob, peer)
    );
    CREATE INDEX community_announce_notes_by_time ON community_announce_notes(at_ms);",
    // ADR 0047, amended 2026-12-13, item 4: when the owner first posted
    // each of her files, for its first spread. One row a file, kept, so a
    // restart or a new post with the same file starts no new spread.
    "CREATE TABLE community_first_posted (
        blob     TEXT PRIMARY KEY,
        first_ms INTEGER NOT NULL
    );",
    // ADR 0047, amended 2026-12-13, second, part 5: the author's help. The
    // `who_hosts` a node asked an author's node about a new post's file
    // before asking it for the file: how many in the day from the first,
    // and when the last.
    "CREATE TABLE community_assist_asks (
        community TEXT NOT NULL,
        blob      TEXT NOT NULL,
        asks      INTEGER NOT NULL,
        first_ms  INTEGER NOT NULL,
        last_ms   INTEGER NOT NULL,
        PRIMARY KEY (community, blob)
    );
    CREATE INDEX community_assist_asks_by_time ON community_assist_asks(last_ms);",
    // The author's first spread went (the maintainer, 2026-12-15), and with
    // it the times her files were first posted.
    "DROP TABLE IF EXISTS community_first_posted;",
    // Stage 4's cleanup (Doc 43, "Removed"): the design tried first counted
    // each file's copies. Its estimating checks, by day and of the last 24
    // hours, its queue of copies to let go and its deferral clocks go. No
    // code reads or writes them.
    "DROP TABLE IF EXISTS community_checks;
    DROP TABLE IF EXISTS community_check_times;
    DROP TABLE IF EXISTS community_releases;
    DROP TABLE IF EXISTS community_deferrals;",
    // And when each community peer was last out of reach, which that
    // design's variants read, and nothing a node does since.
    //
    // SQLite checks every trigger of the database before it drops a
    // column, and refuses if one names a table that isn't there. The two
    // triggers on `refs` name the tag index, `post_tags`, which isn't made
    // by a migration: it's built once they have run
    // (`tags::build_tag_index`), so a new database doesn't have it yet
    // here. The two step aside and are made again, word for word as their
    // migration made them. A later migration that drops or renames a
    // column, or renames a table, has to do the same.
    "DROP TRIGGER tags_due_on_reshare;
    DROP TRIGGER tags_due_on_unshare;
    ALTER TABLE community_peers DROP COLUMN unreached_ms;
    CREATE TRIGGER tags_due_on_reshare AFTER INSERT ON refs
    BEGIN
        INSERT OR IGNORE INTO tags_due (tag)
            SELECT tag FROM post_tags WHERE post = new.ref;
    END;
    CREATE TRIGGER tags_due_on_unshare AFTER DELETE ON refs
    BEGIN
        INSERT OR IGNORE INTO tags_due (tag)
            SELECT tag FROM post_tags WHERE post = old.ref;
    END;",
    // The author's help went (the maintainer, 2026-12-17: the retention
    // criterion set for it beforehand wasn't met), and with it its counts
    // of the `who_hosts` asked before an author's node. It ran in the
    // simulator only.
    "DROP TABLE IF EXISTS community_assist_asks;",
    // Hosting notifications went with it (the maintainer, 2026-12-17):
    // those waiting to go, the copies announced to an author's node and
    // their piece checks, the authors' nodes to ask `who_hosts`, and the
    // hosts they named.
    "DROP TABLE IF EXISTS community_hosting_out;
    DROP TABLE IF EXISTS community_announcers;
    DROP TABLE IF EXISTS community_who_hosts;
    DROP TABLE IF EXISTS community_named;",
    // ADR 0047, amended 2026-12-17: a subscription the node paused for room
    // is resumed by the node once the room has returned. `room_needed` is
    // what its essential records took when it was paused, in bytes: none
    // when it isn't paused for room, or once the owner paused it herself,
    // so the node leaves it paused. `room_resumed_ms` is when the node last
    // resumed it, as it does so once a day at most. One paused for room
    // before this is resumed at the first room.
    "ALTER TABLE community_subscriptions ADD COLUMN room_needed INTEGER;
    ALTER TABLE community_subscriptions ADD COLUMN room_resumed_ms INTEGER;
    UPDATE community_subscriptions SET room_needed = 1
        WHERE room_paused = 1 AND state = 'paused';",
    // The tag index, `post_tags` (ADR 0046), which the node built after
    // its migrations until now. Two triggers above name it
    // (`tags_due_on_reshare`, `tags_due_on_unshare`), and SQLite checks
    // every trigger before it drops or renames a column or renames a
    // table: a new database, not yet having the index, refused such a
    // migration ("no such table: main.post_tags"). From here on the
    // migrations leave the whole schema, and a later one may change a
    // column. The work is this migration's step in `migrate`.
    tags::TAG_INDEX_STEP,
    // ADR 0052: each community's record bytes, kept as its records change.
    community_budget::RECORD_TOTALS_STEP,
    // ADR 0052: the walk's clean-up and the files an owner opened, each
    // found by what changed.
    community_walk::IDLE_ROUNDS_STEP,
    // ADR 0047, amended 2026-12-22, part 2: a reachable peer whose answer
    // came without the community's founding record isn't carrying the
    // community. `recheck_ms` is when it's asked for the record again: none
    // while it carries the community, as every peer from before does until
    // it answers otherwise. `rechecks` is how many of those asks have
    // counted. A day's asks go in `tries` and `tried_ms`, as a potential
    // peer's tries do.
    "ALTER TABLE community_peers ADD COLUMN recheck_ms INTEGER;
    ALTER TABLE community_peers ADD COLUMN rechecks INTEGER;",
    // ADR 0047, amended 2026-12-22, part 2, item 8: a subscriber back from
    // a pause. `paused_ms` is when the subscription was paused, by its
    // owner or by the node for room: none while it's active. The days of a
    // pause don't count against its peers, so they're moved on by its
    // length when it ends. `resumed_ms` is when it last became active again
    // after a pause: from then each peer is asked for the founding record
    // first, and for a day the node introduces itself. A subscription
    // already paused when this runs has no pause time: its peers went on
    // ageing, and resume as old as they are.
    "ALTER TABLE community_subscriptions ADD COLUMN paused_ms INTEGER;
    ALTER TABLE community_subscriptions ADD COLUMN resumed_ms INTEGER;",
    // ADR 0047, amended 2026-12-22, part 4: leads that don't come from
    // peers. `community_contacts` is the owner's contacts, 8 a community at
    // most, kept until she removes one or unsubscribes, whatever becomes of
    // the node on the list of peers. Those she gave before this are taken
    // from that list, where a row still says so, the oldest 8.
    // `community_leads` is what a node keeps of being short of leads: since
    // when it has had fewer than 4 usable peers, and at most 1, since when
    // it hasn't been short, the turns it has taken at its anchors, when the
    // next is due, whether its tries have left it short, which is when its
    // owner is told, and the UTC day of its last turn with the anchors taken
    // that day, 6 at most. `community_anchors` is the anchors it took as
    // leads while short, and when: the owner's notice says how many it
    // tried. It also holds when a node was last seen not to carry the
    // community: for 30 days that node isn't taken as an anchor. Each date
    // is cleared after 30 days, and no sooner because the owner removed the
    // node from her contacts. `community_peers.joined_ms` is when a peer last
    // came to serve: for a day after, a node short of leads repeats an
    // ask for referrals it left unanswered after a pull that brought
    // nothing new.
    "CREATE TABLE community_contacts (
        community TEXT NOT NULL,
        peer TEXT NOT NULL,
        added_ms INTEGER NOT NULL,
        PRIMARY KEY (community, peer)
    );
    INSERT INTO community_contacts (community, peer, added_ms)
    SELECT community, peer, added_ms FROM (
        SELECT community, peer, added_ms,
               ROW_NUMBER() OVER (PARTITION BY community ORDER BY added_ms, rowid) AS place
        FROM community_peers WHERE source = 'contact')
    WHERE place <= 8
    ORDER BY community, place;
    CREATE TABLE community_leads (
        community TEXT PRIMARY KEY,
        few_since_ms INTEGER,
        one_since_ms INTEGER,
        well_since_ms INTEGER,
        turns INTEGER NOT NULL DEFAULT 0,
        next_ms INTEGER,
        told INTEGER NOT NULL DEFAULT 0,
        day INTEGER NOT NULL DEFAULT 0,
        day_taken INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE community_anchors (
        community TEXT NOT NULL,
        peer TEXT NOT NULL,
        taken_ms INTEGER,
        left_ms INTEGER,
        PRIMARY KEY (community, peer)
    );
    ALTER TABLE community_peers ADD COLUMN joined_ms INTEGER;",
    // ADR 0049, 6.0a (change 1): links that make nothing essential, for
    // stage 6's kinds, and the mark on a voucher standing let go while a
    // held record is kept with it. The triggers that keep each
    // community's record bytes are made again to read the mark.
    community_budget::KEPT_WITH_STEP,
    // ADR 0049, 6.0f (changes 5 and 6): where a structure record sits in
    // its thread, for `path` and `thread`, and the records that waited
    // out their 20 minutes from a peer, which that peer's list passes.
    community::DISCUSSION_SYNC_STEP,
    // Placements and receipts (ADR 0049, 6.1).
    community_placements::PLACEMENTS_STEP,
    // Replies (ADR 0049, 6.2; changes 2 and 8): what a node keeps of
    // each, the mark on a declaration held as a reply's evidence, and
    // the triggers that keep each community's record bytes made again:
    // such a declaration and a reply's delete aren't essential.
    community_replies::REPLIES_STEP,
    community_discussion::DISCUSSION_STEP,
    // Stage 6.3 (ADR 0049; changes 2, 14 and 16): the mark on a deleted
    // post's placements and on their deletes, a thread's closures and
    // reopenings, and the triggers that keep each community's record
    // bytes made again: a placement's delete stored with it isn't
    // essential.
    community_threads::THREADS_STEP,
    // Stage 6.4 (ADR 0049): the threads the owner opened, the older
    // replies that came for that, and their bytes.
    community_reading::READING_STEP,
    // A visitor's private cache (ADR 0049, 6.4): no part of the
    // community store.
    visits::VISITS_STEP,
    // Discussion's room, clarified 2026-12-28 (ADR 0049): what waits
    // counted with the newcomers', the owner's own replies' bytes, and
    // what has to be free before a horizon goes back.
    community_discussion::DISCUSSION_ROOM_STEP,
    // A live record's files carry its date, with an index on it (ADR
    // 0052): the views are dropped, so `Db::open` builds them again from
    // the records.
    community_distribution::NEW_FILES_STEP,
    // What a node says of a thread it holds part of (ADR 0049, amended
    // 2026-12-29): an entry for each reply let go for room, the reading
    // rows made again with what a thread knows of its own missing parts,
    // and the peers it was read from.
    community_reading::MISSING_STEP,
    // After a reopening each peer's list of discussion is read once more
    // from the reopening's date, beside its cursor (ADR 0049, amended
    // 2026-12-29).
    community_reopened::REOPENED_STEP,
    // Of newcomers' replies that went for room before their own date, which
    // was ahead of this node's clock: what a start needs to know them by
    // (ADR 0049, amended 2026-12-31).
    community_horizon::TRACES_STEP,
    // What the app lists of communities' posts and threads (Doc 46): how
    // far the owner had seen a thread, and replies read in order of date.
    community_lists::LISTS_STEP,
    // What goes with a reply written in the app (Doc 46): whether its
    // author's profile does, and whether a node has read it.
    community_writing::WRITING_STEP,
    // The communities a post whose files are on their way is for (Doc 46).
    community_posting::POSTING_STEP,
    // Asking for a sponsor, and being asked (ADR 0048, 5.5).
    community_asking::ASKING_STEP,
    // Whether the owner is told of replies to them in a community (Doc 46).
    community_told::TELLING_STEP,
];

/// What the community store derives from `community_records` alone (ADR
/// 0045 §2.3): each community's founding fields and members, and its live
/// records, those neither a delete nor deleted, and the files those use
/// (ADR 0047 §4.3). Not in `MIGRATIONS`:
/// `Db::open` builds them from the records whenever they're missing, so a
/// migration that changes them drops them.
const COMMUNITY_VIEWS_SCHEMA: &str = "
CREATE TABLE community_founding (
    community    TEXT PRIMARY KEY,
    actor        TEXT NOT NULL,
    kind         TEXT NOT NULL,
    name         TEXT NOT NULL,
    published_ms INTEGER NOT NULL
);
CREATE TABLE community_members (
    community TEXT NOT NULL,
    member    TEXT NOT NULL,
    PRIMARY KEY (community, member)
);
CREATE TABLE community_live (
    id           TEXT PRIMARY KEY,
    community    TEXT NOT NULL,
    kind         TEXT NOT NULL,
    scope        TEXT NOT NULL,
    actor        TEXT NOT NULL,
    published_ms INTEGER NOT NULL,
    seq          INTEGER NOT NULL
);
CREATE INDEX community_live_by_community ON community_live(community, seq);
CREATE INDEX community_live_posts ON community_live(community, actor, published_ms)
    WHERE kind IN ('placement', 'fixture_note');
CREATE INDEX community_live_posts_by_actor ON community_live(actor, community)
    WHERE kind IN ('placement', 'fixture_note');
CREATE TABLE community_media (
    record       TEXT NOT NULL,
    community    TEXT NOT NULL,
    blob         TEXT NOT NULL,
    size         INTEGER NOT NULL,
    published_ms INTEGER NOT NULL,
    PRIMARY KEY (record, blob)
);
CREATE INDEX community_media_by_community ON community_media(community, blob);
CREATE INDEX community_media_by_age ON community_media(community, published_ms);
";

/// Withdrawals from being listed kept (`withdrawn_people`), the newest: about
/// a megabyte. Identities are free, so a directory could list many.
const MAX_WITHDRAWN: usize = 10_000;

/// How many days of `served_days` are kept: the summary's 30, and today.
pub const SERVED_DAYS: i64 = 31;

/// The UTC day a time falls on, counted from 1970.
pub fn day_of(ms: i64) -> i64 {
    ms.div_euclid(86_400_000)
}

/// The search index (ADR 0014): a number for each post, by its object ID, and
/// each profile, by its identity, and FTS5's index of their words by that
/// number. The words themselves stay only in the signed objects. A post's
/// date (`objects.published_ms`) is kept by its number too, so a search can
/// order what it finds without looking each match up in `objects`; a
/// profile has none.
///
/// It's derived from `objects` and `profiles`, so it isn't in `MIGRATIONS`:
/// `Db::open` builds it whenever it's missing. To change it, say for another
/// tokenizer, a migration drops both tables.
const SEARCH_SCHEMA: &str = "
CREATE TABLE search_items (
    id           INTEGER PRIMARY KEY,
    key          TEXT NOT NULL UNIQUE,
    published_ms INTEGER
);
CREATE VIRTUAL TABLE search_text USING fts5(
    text,
    content = '',
    contentless_delete = 1,
    tokenize = 'unicode61 remove_diacritics 2'
);
";

/// Words of a search that count. Far more than anyone types; the rest of a
/// long paste is ignored rather than making the node match all of it.
const MAX_SEARCH_WORDS: usize = 32;

/// Hosts remembered per blob. More than enough to find a copy; a peer
/// can't grow the table without bound by naming hosts.
const MAX_HOSTS_PER_BLOB: i64 = 20;

/// Followers remembered as holding a copy of one of our blobs. Plenty to
/// pick a few from.
const MAX_SWARM_PER_BLOB: i64 = 100;
/// Of those, the most kept for trusted followers (ADR 0013), so an owner
/// who trusts many can't fill the list (`add_swarm_member`).
const MAX_TRUSTED_SWARM_PER_BLOB: i64 = 25;

/// A blob's `accessed_ms` is updated at most this often, so a phone
/// seeking through a video doesn't write to the database on every request.
const TOUCH_EVERY_MS: i64 = 60_000;

const HOUR_MS: i64 = 60 * 60 * 1000;

/// Machines a directory's map holds. A full one loses whichever was heard from
/// longest ago, and machines check in often, so a crowd of new names passes
/// through without pushing out those still there.
const MAX_MAP: i64 = 10_000;

/// Someone a directory lists, and the node it reads for them (ADR 0015).
#[derive(Debug, Clone)]
pub struct Listed {
    pub actor: PublicKey,
    pub node: EndpointId,
    /// Where their outbox had got to when it was last read.
    pub latest: u64,
}

/// Why a blob is kept, which decides who it is served to.
/// A reshare a directory listed, checked by the reader (ADR 0025).
pub struct FoundReshare {
    pub announce: SignedObject,
    pub announce_payload: Payload,
    pub post: SignedObject,
    pub post_payload: Payload,
    /// The directory marked it hosting.
    pub hosting: bool,
}

/// How a directory's checks of one listed reshare's copy have gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReshareCheck {
    /// One has passed, ever.
    pub passed: bool,
    /// Failed in a row since the last that passed.
    pub fails: u32,
    pub checked_ms: i64,
}

/// A listed reshare that says it hosts its post, for the day's pick of the
/// post's hosts (ADR 0025).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostingClaim {
    pub announce: ObjectId,
    pub actor: PublicKey,
    /// When its resharer first asked to be listed; None if they aren't now.
    pub listed_ms: Option<i64>,
    /// Its copy's checks pass: one passed, and not 2 failed in a row since.
    pub passing: bool,
    /// Listed as hosting now.
    pub hosting: bool,
}

/// A resharer that told this node it hosts one of its posts (ADR 0025).
#[derive(Debug, Clone, PartialEq)]
pub struct ResharerHost {
    pub node: EndpointId,
    pub post: ObjectId,
    pub actor: PublicKey,
    pub announce: ObjectId,
    pub media: EndpointBinding,
    pub discoverable: bool,
    /// Checks failed in a row since the last that passed.
    pub fails: u32,
    pub checked_ms: i64,
}

/// What a `Delete` did on this node (`Db::apply_delete`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deleted {
    /// Whether this node held the post or reshare, and removed it.
    pub removed: bool,
    /// Files no post kept here names any more: to stop serving, and let go.
    pub files: Vec<BlobHash>,
    /// Whether one of the reshares that went was this node's owner's, so
    /// they pass the `Delete` on.
    pub ours: bool,
    /// For a hosting reshare that went, the files of the post it pointed
    /// at, which its resharer's nodes no longer host.
    pub unhosted: Vec<BlobHash>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BlobClass {
    /// Fetched when one of my devices opened it. Served only to them;
    /// evicted first.
    Cache,
    /// Fetched ahead of time because I follow its author or a resharer
    /// (doc 13). Served to anyone if I share prefetched copies
    /// (`swarm.share_prefetched`), otherwise only to my devices. Evicted
    /// after `Cache`.
    Prefetch,
    /// Media a live record of a community this node subscribes to uses
    /// (ADR 0047 §4.3), one hold per file and community. Served to anyone
    /// while the subscription is active, never while it's paused. Below own
    /// posts, replicas and distributions, above prefetched copies and the
    /// cache; not evicted by their quota.
    Community,
    /// Media I help distribute (ADR 0026): served only by the hosting key,
    /// never by the media endpoint or the public ID. Not evicted.
    Distribute,
    /// Media I chose to host by resharing. Served to anyone.
    Replica,
    /// A file I imported to post in a community, until its post is written
    /// (ADR 0047, amended 2026-12-17), one hold per file and community.
    /// Mine from the import: nothing that makes room lets it go. Not served
    /// for being this. It becomes `Own` with its post, and goes after a day
    /// if no post of mine names it.
    ToPost,
    /// Media of my own posts. Served to anyone; never evicted.
    Own,
}

impl BlobClass {
    pub fn as_str(&self) -> &'static str {
        match self {
            BlobClass::Cache => "cache",
            BlobClass::Prefetch => "prefetch",
            BlobClass::Community => "community",
            BlobClass::Distribute => "distribute",
            BlobClass::Replica => "replica",
            BlobClass::ToPost => "to_post",
            BlobClass::Own => "own",
        }
    }

    fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "cache" => BlobClass::Cache,
            "prefetch" => BlobClass::Prefetch,
            "community" => BlobClass::Community,
            "distribute" => BlobClass::Distribute,
            "replica" => BlobClass::Replica,
            "to_post" => BlobClass::ToPost,
            "own" => BlobClass::Own,
            other => anyhow::bail!("unknown blob class {other}"),
        })
    }

    /// Whether anyone (not just my own devices) may download it, whatever
    /// the settings: hosting it is a promise.
    pub fn is_public(&self) -> bool {
        matches!(self, BlobClass::Own | BlobClass::Replica)
    }

    /// Whether anyone may download it now. Prefetched copies may be when
    /// the owner chose to share them.
    pub fn served_to_anyone(&self, share_prefetched: bool) -> bool {
        self.is_public() || (*self == BlobClass::Prefetch && share_prefetched)
    }

    /// Whether it counts against the cache quota and is evicted to make room.
    pub fn is_evictable(&self) -> bool {
        matches!(self, BlobClass::Cache | BlobClass::Prefetch)
    }
}

/// One reason to keep a file (ADR 0026): its kind, and for a hosting
/// reshare or a distribution commitment, the post it's for. A node
/// reshares a post only once, so the post stands for the reshare.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlobHold {
    pub class: BlobClass,
    pub post: Option<ObjectId>,
}

impl BlobHold {
    /// Hosting `post`'s files, reshared by this node.
    pub fn replica(post: ObjectId) -> Self {
        Self {
            class: BlobClass::Replica,
            post: Some(post),
        }
    }

    /// Helping distribute `post`'s files. Commitments come in ADR 0026
    /// step 2; until then only tests make one.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn distribute(post: ObjectId) -> Self {
        Self {
            class: BlobClass::Distribute,
            post: Some(post),
        }
    }

    /// Holding a file a live record of `community` uses.
    pub fn community(community: &osp_proto::CommunityId) -> Self {
        Self {
            class: BlobClass::Community,
            post: Some(community.founding()),
        }
    }

    /// Holding a file its owner imported to post in `community`, until the
    /// post is written.
    pub fn to_post(community: &osp_proto::CommunityId) -> Self {
        Self {
            class: BlobClass::ToPost,
            post: Some(community.founding()),
        }
    }

    fn post_key(&self) -> String {
        self.post.map(|p| p.to_string()).unwrap_or_default()
    }
}

impl From<BlobClass> for BlobHold {
    fn from(class: BlobClass) -> Self {
        Self { class, post: None }
    }
}

/// Which files an endpoint serves (ADR 0026's table). A refused file is
/// answered as one the node doesn't have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServingList {
    /// The media endpoint, or the public ID on a node without others: own
    /// posts, hosting reshares, and prefetched copies when the owner shares
    /// them (ADR 0012). The node's own devices get anything held.
    Public,
    /// The hosting key: the files of the posts it distributes, nothing else.
    /// It gets an endpoint in ADR 0026 step 2, and is tested on its own.
    #[cfg_attr(not(test), allow(dead_code))]
    Hosting,
}

impl ServingList {
    /// Whether a file held under `held` is on this list.
    pub fn serves(self, held: &[BlobClass], share_prefetched: bool) -> bool {
        held.iter().any(|class| match self {
            ServingList::Public => class.served_to_anyone(share_prefetched),
            ServingList::Hosting => *class == BlobClass::Distribute,
        })
    }
}

/// A followed identity and where we sync it from.
#[derive(Debug, Clone)]
pub struct Follow {
    pub actor: PublicKey,
    pub addr: EndpointAddr,
    pub cursor: u64,
    /// Whether a sync has ever completed a page from this follow.
    pub synced: bool,
}

/// What this node measured about one peer node (ADR 0011).
#[derive(Debug, Clone)]
pub struct PeerRow {
    pub node: EndpointId,
    /// Whether this node ever contacted it, rather than only the other way round.
    pub ours: bool,
    pub first_ms: i64,
    pub last_ms: i64,
    pub counts: PeerCounts,
}

/// A request to be a trusted follower, or a node trusted (ADR 0013).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustRow {
    pub node: EndpointId,
    /// The identity whose profile listed the node, and its name there.
    pub actor: PublicKey,
    pub name: String,
    /// Sent with the request; empty if trusted without one.
    pub note: String,
    /// When it asked, while waiting; when it was trusted, once allowed.
    pub at_ms: i64,
}

/// An upload from a paired device (`uploads.rs`).
#[derive(Debug, Clone)]
pub struct UploadRow {
    pub device: EndpointId,
    pub id: UploadId,
    pub content: String,
    pub files: Vec<Upload>,
    pub state: UploadState,
    /// When it last started, stopped or changed state.
    pub updated_ms: i64,
    /// The communities its post goes to (Doc 46, R4).
    pub communities: Vec<CommunityId>,
}

/// Why nothing comes of an upload its owner discarded.
pub(crate) const DISCARDED: &str = "you discarded this post";

/// How far an upload got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadState {
    /// Waiting for the files, or the rest of them.
    Receiving,
    /// All the files are here; the post is being transcoded and published.
    Preparing,
    Posted(ObjectId),
    Failed(String),
}

impl UploadState {
    fn to_columns(&self) -> (&'static str, Option<String>) {
        match self {
            UploadState::Receiving => ("receiving", None),
            UploadState::Preparing => ("preparing", None),
            UploadState::Posted(id) => ("posted", Some(id.to_string())),
            UploadState::Failed(reason) => ("failed", Some(reason.clone())),
        }
    }

    fn from_columns(state: &str, outcome: Option<String>) -> Result<Self> {
        Ok(match (state, outcome) {
            ("receiving", _) => UploadState::Receiving,
            ("preparing", _) => UploadState::Preparing,
            ("posted", Some(id)) => UploadState::Posted(id.parse()?),
            ("failed", reason) => UploadState::Failed(reason.unwrap_or_default()),
            (other, _) => anyhow::bail!("unknown upload state {other}"),
        })
    }

    pub fn is_finished(&self) -> bool {
        matches!(self, UploadState::Posted(_) | UploadState::Failed(_))
    }
}

/// The most reshares shown with a found post: a directory lists up to 16
/// hosting each (ADR 0025).
pub const MAX_FOUND_RESHARES_SHOWN: u32 = 16;

/// A follower's node as stored (`Db::follower_rows`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowerRow {
    pub node: EndpointId,
    pub since_ms: i64,
    pub seen_ms: i64,
    pub shares: bool,
}

/// A follower holding a copy of a blob (`Db::swarm_members`).
#[derive(Debug, Clone)]
pub struct SwarmMember {
    pub addr: EndpointAddr,
    /// Trusted by the owner (ADR 0013).
    pub trusted: bool,
    /// The endpoint it may be named by to other nodes, if it has one.
    pub host: Option<BoundEndpoint>,
    /// When this node checked its copy and noted it.
    pub verified_ms: i64,
}

/// SQLite connection shared by the node's tasks.
///
/// Queries are short, so a plain mutex is fine; a busy node could move to a
/// connection pool later.
pub struct Db {
    conn: Mutex<Connection>,
    /// The standing event log, off but in `osp-sim` (ADR 0048 §5.6).
    events: crate::standing_events::EventLog,
    /// `SimSettings::fixture_posters`: empty but in `osp-sim`.
    fixture_posters: std::sync::RwLock<Vec<iroh::PublicKey>>,
    /// What was last worked out of who holds the most of each
    /// community's newcomers' talk. Locked after `conn`, never before it.
    levels: Mutex<HashMap<osp_proto::community::CommunityId, community_level::KnownLevel>>,
    /// The peers' answers of which a record is still to be checked.
    answers: crate::community_answers::Answers,
    /// What each statement cost, while a test or `osp-sim` has it counted.
    #[cfg(feature = "sim")]
    statements: statements::Statements,
    /// `SimSettings::stored_records`.
    #[cfg(feature = "sim")]
    stored: std::sync::OnceLock<std::sync::Arc<stored_records::StoredRecords>>,
}

/// In a test build, every database is checked as it closes: the totals
/// kept for its communities' records (ADR 0052) must equal the sums of the
/// rows, and every live row must be its record's. So every test that
/// stores, removes or walks a record also tests the triggers that keep the
/// totals, whatever it was written for.
#[cfg(debug_assertions)]
impl Drop for Db {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        let conn = self.conn.get_mut().unwrap_or_else(|e| e.into_inner());
        // A database a test left without its tables, or closed on purpose
        // partway, has nothing to check.
        if let Ok(differing) = community_budget::record_totals_differing(conn) {
            assert_eq!(
                differing, 0,
                "record totals differed from their rows as the database closed"
            );
        }
        if let Ok(astray) = community::live_rows_astray(conn) {
            assert_eq!(
                astray, 0,
                "live rows differed from their records as the database closed"
            );
        }
        if let Ok(astray) = community_level::holdings_astray(conn) {
            assert_eq!(
                astray, 0,
                "what newcomers hold differed from their rows as the database closed"
            );
        }
        if let Ok(astray) = community::files_astray(conn) {
            assert_eq!(
                astray, 0,
                "files' rows differed from their records as the database closed"
            );
        }
    }
}

/// The current time in Unix milliseconds, from the one clock (ADR 0045).
pub fn now_ms() -> i64 {
    osp_proto::clock::now_ms()
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        refuse_newer(&conn).with_context(|| format!("opening {}", path.display()))?;
        // A round runs some 60 statements over and over; kept prepared,
        // their text isn't parsed and planned again each time, which had
        // become a quarter of a node's CPU time once the statements
        // themselves were cheap (ADR 0052's measurements). rusqlite keeps
        // 16 by default.
        conn.set_prepared_statement_cache_capacity(96);
        // A plan is made once, from the statement's text, and never from
        // the values bound to it. Without this SQLite reads a bound LIMIT
        // (and a bound value a partial index could use) while planning,
        // and so plans the statement again every time a value is bound:
        // every run of every listing a round makes, kept prepared or not
        // (ADR 0052's measurements: 60% of a node's CPU time by then).
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_QPSG, true)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(SCHEMA)?;
        migrate(&conn).with_context(|| format!("updating {}", path.display()))?;
        build_search_index(&conn)
            .with_context(|| format!("building the search index of {}", path.display()))?;
        tags::build_tag_index(&conn)
            .with_context(|| format!("building the tag index of {}", path.display()))?;
        evidence::backfill(&conn)
            .with_context(|| format!("recording the tag evidence of {}", path.display()))?;
        community::build_views(&conn)
            .with_context(|| format!("building the community views of {}", path.display()))?;
        let differing = community_budget::audit_record_totals(&conn)
            .with_context(|| format!("checking the record totals of {}", path.display()))?;
        debug_assert_eq!(differing, 0, "record totals differed from their rows");
        community_level::keep(&conn)?;
        community_horizon::keep(&conn)?;
        community_lists::functions(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            events: Default::default(),
            fixture_posters: Default::default(),
            levels: Default::default(),
            answers: Default::default(),
            #[cfg(feature = "sim")]
            statements: Default::default(),
            #[cfg(feature = "sim")]
            stored: Default::default(),
        })
    }

    /// The database's bytes, every table and index, and of them those of
    /// `tables` with their indexes. For `osp-sim`'s reports (part 11).
    #[cfg(feature = "community-fixtures")]
    pub(crate) fn db_bytes(&self, tables: &[&str]) -> Result<(u64, u64)> {
        let conn = self.conn();
        let pages: i64 = conn.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        let size: i64 = conn.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        let mut named = 0i64;
        for table in tables {
            let btrees: Vec<String> = conn
                .prepare(
                    "SELECT name FROM sqlite_schema
                     WHERE tbl_name = ?1 AND type IN ('table', 'index')",
                )?
                .query_map(params![table], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for btree in btrees {
                named += conn.query_row(
                    "SELECT COALESCE(SUM(pgsize), 0) FROM dbstat WHERE name = ?1",
                    params![btree],
                    |r| r.get::<_, i64>(0),
                )?;
            }
        }
        Ok(((pages * size).max(0) as u64, named.max(0) as u64))
    }

    /// The standing event log (`SimSettings::record_standing_events`).
    pub(crate) fn standing_log(&self) -> &crate::standing_events::EventLog {
        &self.events
    }

    /// The peers' answers of which a record is still to be checked.
    pub(crate) fn answers(&self) -> &crate::community_answers::Answers {
        &self.answers
    }

    /// Sets `SimSettings::fixture_posters`, once, as the node starts.
    pub(crate) fn set_fixture_posters(&self, posters: Vec<iroh::PublicKey>) {
        *self
            .fixture_posters
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = posters;
    }

    /// Whether `identity` may write `fixture_note`s though it isn't a
    /// member by the founding record (`SimSettings::fixture_posters`).
    pub(crate) fn fixture_poster(&self, identity: &iroh::PublicKey) -> bool {
        self.fixture_posters
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(identity)
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        // A panic while holding the lock leaves SQLite itself consistent, so keep going.
        let lock = || self.conn.lock().unwrap_or_else(|e| e.into_inner());
        if self.events.on() {
            // Part 5's database time leaves a work call's wait out.
            crate::standing_events::waiting_for(lock)
        } else {
            lock()
        }
    }

    // ---- objects ----

    /// Stores a verified object. Returns false if we already had it.
    pub fn insert_object(&self, obj: &SignedObject, payload: &Payload) -> Result<bool> {
        self.insert(obj, payload, now_ms(), None)
    }

    /// Like `insert_object`, for an object that first arrived at `received`:
    /// a copy fetched again after a revocation takes the place of the one
    /// that was dropped, so it doesn't count as new today (ADR 0010).
    pub fn insert_object_received(
        &self,
        obj: &SignedObject,
        payload: &Payload,
        received: i64,
    ) -> Result<bool> {
        self.insert(obj, payload, received, None)
    }

    /// Like `insert_object`, for a post kept out of the feed until
    /// `until_ms`, or until `show_held` is called for it, while its media
    /// is on its way.
    pub fn insert_object_held(
        &self,
        obj: &SignedObject,
        payload: &Payload,
        until_ms: i64,
    ) -> Result<bool> {
        self.insert(obj, payload, now_ms(), Some(until_ms))
    }

    fn insert(
        &self,
        obj: &SignedObject,
        payload: &Payload,
        received: i64,
        held_until: Option<i64>,
    ) -> Result<bool> {
        // Kept apart, never among objects: an outbox or a feed never holds
        // one (ADR 0038).
        ensure!(
            !matches!(payload, Payload::Like(_) | Payload::Undo(_)),
            "a like isn't kept among objects"
        );
        // Said to one node at a time, and kept by none (ADR 0048, 5.1).
        ensure!(
            !matches!(payload, Payload::Serves(_)),
            "whose an endpoint is isn't kept among objects"
        );
        // Kept in the community store (ADR 0045), never among objects.
        ensure!(
            !matches!(payload, Payload::Community(_)),
            "a community record isn't kept among objects"
        );
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let is_new = insert_object(&tx, obj, payload, received, held_until)?;
        if let (true, Payload::Note(note)) = (is_new, payload) {
            declare_sizes(&tx, note, Some(&obj.id()))?;
        }
        if let (true, Payload::Announce(a)) = (is_new, payload) {
            note_reshare(&tx, a, now_ms())?;
        }
        // One a directory brought now has another reason to be here.
        if !is_new {
            found_post_is_kept(&tx, &obj.id().to_string())?;
        }
        tx.commit()?;
        Ok(is_new)
    }

    /// How many objects by `actor` arrived at or after `since_ms`.
    pub fn objects_received_since(&self, actor: &PublicKey, since_ms: i64) -> Result<usize> {
        let n: i64 = self.conn().query_row(
            "SELECT COUNT(*) FROM objects WHERE actor = ?1 AND received_ms >= ?2",
            params![actor.to_string(), since_ms],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }

    pub fn get_object(&self, id: &ObjectId) -> Result<Option<SignedObject>> {
        let json: Option<String> = self
            .conn()
            .query_row(
                "SELECT signed FROM objects WHERE id = ?1",
                params![id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        json.map(|j| serde_json::from_str(&j).context("corrupt stored object"))
            .transpose()
    }

    /// Stores `obj` in place of the object with its ID: the same payload,
    /// signed again by a newer key (ADR 0010).
    pub fn replace_signed(&self, obj: &SignedObject) -> Result<()> {
        let conn = self.conn();
        let (id, json) = (obj.id().to_string(), serde_json::to_string(obj)?);
        conn.execute(
            "UPDATE objects SET signed = ?2 WHERE id = ?1",
            params![id, json],
        )?;
        // One of our deletes is kept in its tombstone too (ADR 0019).
        conn.execute(
            "UPDATE tombstones SET signed = ?2 WHERE delete_id = ?1",
            params![id, json],
        )?;
        Ok(())
    }

    /// Posts and reshares by the given identities, newest first: by when
    /// they were published, or, for one that was held back, when it was
    /// shown, so it lands above what the person may have scrolled past.
    pub fn feed(&self, actors: &[PublicKey], limit: u32) -> Result<Vec<SignedObject>> {
        if actors.is_empty() {
            return Ok(vec![]);
        }
        let placeholders = vec!["?"; actors.len()].join(",");
        let now = now_ms();
        let sql = format!(
            "SELECT signed FROM objects
             WHERE kind IN ('Note', 'Announce') AND actor IN ({placeholders}) AND feed_ms <= {now}
               AND {NOT_OPENED}
             ORDER BY feed_ms DESC LIMIT {limit}"
        );
        let conn = self.conn();
        let mut stmt = conn.prepare(&sql)?;
        let actors: Vec<String> = actors.iter().map(|a| a.to_string()).collect();
        let rows = stmt.query_map(rusqlite::params_from_iter(actors), |row| {
            row.get::<_, String>(0)
        })?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }

    /// Shows posts held back from the feed now, at the top: their media
    /// arrived, or won't. One shown already stays where it is.
    pub fn show_held(&self, ids: &[ObjectId]) -> Result<()> {
        let now = now_ms();
        let conn = self.conn();
        for id in ids {
            conn.execute(
                "UPDATE objects SET feed_ms = ?2 WHERE id = ?1 AND feed_ms > ?2",
                params![id.to_string(), now],
            )?;
        }
        Ok(())
    }

    /// Shows every post held back from the feed now. Returns how many.
    pub fn show_all_held(&self) -> Result<usize> {
        Ok(self.conn().execute(
            "UPDATE objects SET feed_ms = ?1 WHERE feed_ms > ?1",
            params![now_ms()],
        )?)
    }

    // ---- deletes (ADR 0019) ----

    /// Acts on `delete`, the verified signed form of `d`. If this node holds
    /// the post or reshare it names, it must be `d.actor`'s: it goes, with a
    /// post's reshares, from objects, the outbox, the feed, search and found
    /// posts, and the post's files go unless another post kept here names
    /// them. A tombstone is kept if something went, or with `always`, as for
    /// a `Delete` in an outbox this node syncs, so an old copy arriving later
    /// is refused. `None` if it was deleted already, or wasn't here and
    /// isn't to be kept. `me` is this node's owner, whose reshares say so.
    pub fn apply_delete(
        &self,
        delete: &SignedObject,
        d: &Delete,
        always: bool,
        me: &PublicKey,
    ) -> Result<Option<Deleted>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let target = d.object.to_string();
        let already: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM tombstones WHERE id = ?1",
                params![target],
                |row| row.get(0),
            )
            .optional()?;
        if already.is_some() {
            // A tombstone under this ID may be someone else's, kept from
            // an outbox this node syncs. Her own delete still takes her
            // post out of the communities she placed it in (ADR 0049,
            // 6.0g): placements are read by post and author.
            if community_threads::post_deleted_ordinarily(&tx, &d.object, &d.actor, now_ms())? {
                tx.commit()?;
            }
            return Ok(None);
        }
        let held: Option<(String, String)> = tx
            .query_row(
                "SELECT actor, signed FROM objects WHERE id = ?1",
                params![target],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        // Kept evidence's copy of it (ADR 0046 §3.2a) counts as held for
        // the tombstone, so the evidence goes and an old copy stays out.
        let copied: Option<String> = tx
            .query_row(
                "SELECT actor FROM tag_act_copies WHERE id = ?1",
                params![target],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(actor) = held.as_ref().map(|(actor, _)| actor).or(copied.as_ref()) {
            ensure!(
                *actor == d.actor.to_string(),
                "a delete of a post by someone else, refused"
            );
        } else if !always
            && !community_threads::placed_anywhere(&tx, &target, &d.actor.to_string())?
        {
            return Ok(None);
        }
        // A placement of it in a community: the post is deleted there at
        // once, and the delete is kept, so this node can carry it to that
        // community (ADR 0049, 6.0g).
        community_threads::post_deleted_ordinarily(&tx, &d.object, &d.actor, now_ms())?;
        tx.execute(
            "INSERT INTO tombstones (id, actor, delete_id, signed, received_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                target,
                d.actor.to_string(),
                delete.id().to_string(),
                serde_json::to_string(delete)?,
                now_ms()
            ],
        )?;
        let mut deleted = Deleted {
            removed: held.is_some(),
            files: Vec::new(),
            ours: false,
            unhosted: Vec::new(),
        };
        if let Some((_, json)) = held {
            let obj: SignedObject = serde_json::from_str(&json).context("corrupt stored object")?;
            let mut gone = vec![target.clone()];
            let note = match obj.verify() {
                Ok(Payload::Note(note)) => Some(note),
                Ok(Payload::Announce(a)) if a.hosting && a.object_actor != d.actor => {
                    let reshared: Option<String> = tx
                        .query_row(
                            "SELECT signed FROM objects WHERE id = ?1",
                            params![a.object.to_string()],
                            |row| row.get(0),
                        )
                        .optional()?;
                    let reshared = reshared.and_then(|json| {
                        let obj: SignedObject = serde_json::from_str(&json).ok()?;
                        match obj.verify() {
                            Ok(Payload::Note(note)) => Some(note),
                            _ => None,
                        }
                    });
                    deleted.unhosted = reshared.iter().flat_map(|n| n.blobs()).collect();
                    None
                }
                _ => None,
            };
            if note.is_some() {
                let mut stmt = tx.prepare(
                    "SELECT refs.id, objects.actor FROM refs JOIN objects ON objects.id = refs.id
                     WHERE refs.ref = ?1 AND objects.kind = 'Announce'",
                )?;
                let reshares = stmt.query_map(params![target], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                for reshare in reshares {
                    let (id, actor) = reshare?;
                    deleted.ours |= actor == me.to_string();
                    gone.push(id);
                }
            }
            drop_objects(
                &tx,
                &gone,
                note.iter().flat_map(|n| n.blobs()),
                &mut deleted.files,
            )?;
            opened::settle_opened_person(&tx, &d.actor.to_string())?;
        }
        tx.commit()?;
        Ok(Some(deleted))
    }

    /// Whether `obj`'s author deleted it, or, for a reshare, the post it
    /// points at.
    pub fn is_deleted(&self, obj: &SignedObject, payload: &Payload) -> Result<bool> {
        is_deleted(&self.conn(), &obj.id(), payload)
    }

    /// Whether a post kept here names `blob`, or a profile held here gives
    /// it as its picture.
    pub fn is_named(&self, blob: &BlobHash) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT 1 FROM refs WHERE ref = ?1
                 UNION ALL SELECT 1 FROM icons WHERE blob = ?1 LIMIT 1",
                params![blob.to_string()],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// Stops hosting `post`'s files `blobs` for others, now that the owner
    /// deleted the reshare that promised to host them (ADR 0019): that hold
    /// goes. A file nothing else keeps is kept as fetched ahead of time if
    /// it's in `ahead`, as a follow would have fetched it, otherwise as
    /// cache; one that was cached already stays counted there (ADR 0026).
    pub fn stop_hosting(
        &self,
        post: &ObjectId,
        blobs: &[BlobHash],
        ahead: &[BlobHash],
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        for blob in blobs {
            let hex = blob.to_string();
            // Or kept from before holds, when the post wasn't noted.
            let dropped = tx.execute(
                "DELETE FROM holds WHERE hash = ?1 AND kind = 'replica' AND post IN (?2, '')",
                params![hex, post.to_string()],
            )?;
            if dropped == 0 {
                continue;
            }
            if !held_kinds(&tx, &hex)?.iter().any(|c| !c.is_evictable()) {
                let class = match ahead.contains(blob) {
                    true => BlobClass::Prefetch,
                    false => BlobClass::Cache,
                };
                add_hold(&tx, &hex, class.into())?;
            }
            refresh_class(&tx, &hex)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Whether `post` by `author` comes to this node through a follow: its
    /// author is followed, or someone followed reshared it.
    pub fn comes_through_a_follow(&self, post: &ObjectId, author: &PublicKey) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM follows WHERE actor = ?2)
                 OR EXISTS (SELECT 1 FROM refs
                            JOIN objects ON objects.id = refs.id
                            JOIN follows ON follows.actor = objects.actor
                            WHERE refs.ref = ?1 AND objects.kind = 'Announce')",
            params![post.to_string(), author.to_string()],
            |row| row.get(0),
        )?)
    }

    /// The owner's reshare of `post`, if their outbox holds one.
    pub fn own_reshare_of(&self, me: &PublicKey, post: &ObjectId) -> Result<Option<ObjectId>> {
        let id: Option<String> = self
            .conn()
            .query_row(
                "SELECT objects.id FROM refs
                 JOIN objects ON objects.id = refs.id
                 JOIN outbox ON outbox.id = objects.id
                 WHERE refs.ref = ?1 AND objects.kind = 'Announce' AND objects.actor = ?2
                 ORDER BY objects.published_ms DESC LIMIT 1",
                params![post.to_string(), me.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        id.map(|id| id.parse()).transpose()
    }

    /// The posts the owner reshared, each with its author, from the outbox.
    pub fn own_reshares(&self, me: &PublicKey) -> Result<Vec<(ObjectId, PublicKey)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT objects.signed FROM outbox JOIN objects ON objects.id = outbox.id
             WHERE objects.kind = 'Announce' AND objects.actor = ?1",
        )?;
        let rows = stmt.query_map(params![me.to_string()], |row| row.get::<_, String>(0))?;
        let mut reshares = Vec::new();
        for json in rows {
            let obj: SignedObject =
                serde_json::from_str(&json?).context("corrupt stored object")?;
            if let Ok(Payload::Announce(a)) = obj.verify() {
                reshares.push((a.object, a.object_actor));
            }
        }
        Ok(reshares)
    }

    /// When this node heard that `id`'s author deleted it, if it did.
    #[cfg(test)]
    pub fn deleted_at(&self, id: &ObjectId) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT received_ms FROM tombstones WHERE id = ?1",
                params![id.to_string()],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Whether `id`'s author deleted it.
    pub fn is_tombstoned(&self, id: &ObjectId) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT 1 FROM tombstones WHERE id = ?1",
                params![id.to_string()],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// The signed `Delete` of `id`, if its author deleted it and it's `actor`'s.
    pub fn delete_of(&self, id: &ObjectId, actor: &PublicKey) -> Result<Option<SignedObject>> {
        let json: Option<String> = self
            .conn()
            .query_row(
                "SELECT signed FROM tombstones WHERE id = ?1 AND actor = ?2",
                params![id.to_string(), actor.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        json.map(|j| serde_json::from_str(&j).context("corrupt tombstone"))
            .transpose()
    }

    /// A signed `Delete` this node keeps, by its own ID, as a forward carries it.
    pub fn delete_by_id(&self, delete_id: &ObjectId) -> Result<Option<SignedObject>> {
        let json: Option<String> = self
            .conn()
            .query_row(
                "SELECT signed FROM tombstones WHERE delete_id = ?1",
                params![delete_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        json.map(|j| serde_json::from_str(&j).context("corrupt tombstone"))
            .transpose()
    }

    // ---- our outbox ----

    pub fn append_outbox(&self, id: &ObjectId) -> Result<u64> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO outbox (id) VALUES (?1)",
            params![id.to_string()],
        )?;
        Ok(conn.last_insert_rowid() as u64)
    }

    pub fn outbox_since(&self, since: u64, limit: u32) -> Result<Vec<(u64, SignedObject)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT outbox.seq, objects.signed FROM outbox
             JOIN objects ON objects.id = outbox.id
             WHERE outbox.seq > ?1 ORDER BY outbox.seq LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![since as i64, limit], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.map(|r| {
            let (seq, json) = r?;
            Ok((seq as u64, serde_json::from_str(&json)?))
        })
        .collect()
    }

    /// An object in our own outbox, by ID.
    pub fn outbox_object(&self, id: &ObjectId) -> Result<Option<SignedObject>> {
        let json: Option<String> = self
            .conn()
            .query_row(
                "SELECT objects.signed FROM outbox
                 JOIN objects ON objects.id = outbox.id
                 WHERE outbox.id = ?1",
                params![id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        json.map(|j| serde_json::from_str(&j).context("corrupt stored object"))
            .transpose()
    }

    pub fn outbox_latest(&self) -> Result<u64> {
        let seq: Option<i64> = self
            .conn()
            .query_row("SELECT MAX(seq) FROM outbox", [], |row| row.get(0))?;
        Ok(seq.unwrap_or(0) as u64)
    }

    // ---- follows ----

    /// Follows `actor` at `addr`, or updates the address of a follow. A
    /// follow that moves to a different node starts over like a new one,
    /// since that node numbers its outbox from 1 (ADR 0009).
    pub fn upsert_follow(&self, actor: &PublicKey, addr: &EndpointAddr) -> Result<()> {
        let conn = self.conn();
        let current: Option<String> = conn
            .query_row(
                "SELECT node_addr FROM follows WHERE actor = ?1",
                params![actor.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        let same_node = match current {
            Some(json) => serde_json::from_str::<EndpointAddr>(&json)?.id == addr.id,
            None => false,
        };
        let sql = if same_node {
            "UPDATE follows SET node_addr = ?2 WHERE actor = ?1"
        } else {
            // Replacing the row resets its position, sync time and error.
            "INSERT OR REPLACE INTO follows (actor, node_addr) VALUES (?1, ?2)"
        };
        conn.execute(
            sql,
            params![actor.to_string(), serde_json::to_string(addr)?],
        )?;
        Ok(())
    }

    /// Stops following `actor`, and forgets what was still to be fetched
    /// again from its node.
    pub fn remove_follow(&self, actor: &PublicKey) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let n = tx.execute(
            "DELETE FROM follows WHERE actor = ?1",
            params![actor.to_string()],
        )?;
        tx.execute(
            "DELETE FROM refetch WHERE actor = ?1",
            params![actor.to_string()],
        )?;
        tx.commit()?;
        Ok(n > 0)
    }

    pub fn follows(&self) -> Result<Vec<Follow>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare("SELECT actor, node_addr, cursor, last_sync IS NOT NULL FROM follows")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, bool>(3)?,
            ))
        })?;
        rows.map(|r| {
            let (actor, addr, cursor, synced) = r?;
            Ok(Follow {
                actor: actor.parse()?,
                addr: serde_json::from_str(&addr)?,
                cursor: cursor as u64,
                synced,
            })
        })
        .collect()
    }

    pub fn follow_infos(&self) -> Result<Vec<FollowInfo>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT follows.actor, profiles.name, cursor, last_sync, last_error
             FROM follows LEFT JOIN profiles ON profiles.actor = follows.actor",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })?;
        rows.map(|r| {
            let (actor, name, cursor, last_sync, last_error) = r?;
            Ok(FollowInfo {
                actor: actor.parse()?,
                name,
                cursor: cursor as u64,
                last_sync: last_sync.map(format_ms),
                last_error,
            })
        })
        .collect()
    }

    pub fn set_follow_synced(&self, actor: &PublicKey, cursor: u64) -> Result<()> {
        // Never move the cursor backwards if two syncs overlap.
        self.conn().execute(
            "UPDATE follows SET cursor = MAX(cursor, ?2), last_sync = ?3, last_error = NULL
             WHERE actor = ?1",
            params![actor.to_string(), cursor as i64, now_ms()],
        )?;
        Ok(())
    }

    pub fn set_follow_error(&self, actor: &PublicKey, error: &str) -> Result<()> {
        self.conn().execute(
            "UPDATE follows SET last_error = ?2 WHERE actor = ?1",
            params![actor.to_string(), error],
        )?;
        Ok(())
    }

    // ---- followers ----

    /// Records a follower, or updates the address of one we have. Either
    /// way it counts as heard from now. A follower subscribing here knows
    /// where we are, so it needn't be told we moved.
    pub fn add_follower(&self, addr: &EndpointAddr, shares: bool) -> Result<()> {
        self.conn().execute(
            "INSERT INTO followers (node, node_addr, since, seen_ms, shares) VALUES (?1, ?2, ?3, ?3, ?4)
             ON CONFLICT(node) DO UPDATE SET node_addr = excluded.node_addr,
                 seen_ms = excluded.seen_ms, tell_moved = 0, shares = excluded.shares",
            params![
                addr.id.to_string(),
                serde_json::to_string(addr)?,
                now_ms(),
                shares
            ],
        )?;
        Ok(())
    }

    /// Whether a follower said it shares what it fetches ahead of time.
    pub fn follower_shares(&self, node: &EndpointId) -> Result<bool> {
        let shares: Option<bool> = self
            .conn()
            .query_row(
                "SELECT shares FROM followers WHERE node = ?1",
                params![node.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(shares == Some(true))
    }

    /// Marks every follower as still to be told that we moved (ADR 0009).
    pub fn mark_followers_to_tell_moved(&self) -> Result<usize> {
        Ok(self
            .conn()
            .execute("UPDATE followers SET tell_moved = 1", [])?)
    }

    pub fn followers_to_tell_moved(&self) -> Result<Vec<EndpointAddr>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT node_addr FROM followers WHERE tell_moved = 1")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }

    /// Notes that a follower heard we moved.
    pub fn told_moved(&self, node: &EndpointId) -> Result<()> {
        self.conn().execute(
            "UPDATE followers SET tell_moved = 0, seen_ms = ?2 WHERE node = ?1",
            params![node.to_string(), now_ms()],
        )?;
        Ok(())
    }

    pub fn is_follower(&self, node: &EndpointId) -> Result<bool> {
        let found: Option<i64> = self
            .conn()
            .query_row(
                "SELECT 1 FROM followers WHERE node = ?1",
                params![node.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    /// Notes that a follower's node answered.
    pub fn follower_seen(&self, node: &EndpointId) -> Result<()> {
        self.conn().execute(
            "UPDATE followers SET seen_ms = ?2 WHERE node = ?1",
            params![node.to_string(), now_ms()],
        )?;
        Ok(())
    }

    /// How many followers first subscribed at or after `since_ms`.
    pub fn new_followers_since(&self, since_ms: i64) -> Result<usize> {
        let n: i64 = self.conn().query_row(
            "SELECT COUNT(*) FROM followers WHERE since >= ?1",
            params![since_ms],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }

    /// Forgets followers not heard from since `before_ms`. Returns how many.
    pub fn drop_silent_followers(&self, before_ms: i64) -> Result<usize> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        // A node we follow as well asks for them again at its next sync.
        tx.execute(
            "DELETE FROM endpoints WHERE public IN
             (SELECT node FROM followers WHERE COALESCE(seen_ms, since) < ?1)",
            params![before_ms],
        )?;
        let n = tx.execute(
            "DELETE FROM followers WHERE COALESCE(seen_ms, since) < ?1",
            params![before_ms],
        )?;
        tx.commit()?;
        Ok(n)
    }

    /// Records the endpoint a follower may be named by to other nodes.
    pub fn set_follower_host(&self, node: &EndpointId, host: Option<&BoundEndpoint>) -> Result<()> {
        let host = host.map(serde_json::to_string).transpose()?;
        self.conn().execute(
            "UPDATE followers SET host = ?2 WHERE node = ?1",
            params![node.to_string(), host],
        )?;
        Ok(())
    }

    /// The endpoint a follower may be named by to other nodes.
    pub fn follower_host(&self, node: &EndpointId) -> Result<Option<BoundEndpoint>> {
        let host: Option<Option<String>> = self
            .conn()
            .query_row(
                "SELECT host FROM followers WHERE node = ?1",
                params![node.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(host
            .flatten()
            .map(|host| serde_json::from_str(&host))
            .transpose()?)
    }

    pub fn followers(&self) -> Result<Vec<EndpointAddr>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT node_addr FROM followers")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }

    /// Each follower's node, when it first subscribed and was last heard
    /// from, and whether it shares what it fetches ahead of time; oldest first.
    pub fn follower_rows(&self) -> Result<Vec<FollowerRow>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT node, since, COALESCE(seen_ms, since), shares FROM followers ORDER BY since",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, bool>(3)?,
            ))
        })?;
        rows.map(|r| {
            let (node, since_ms, seen_ms, shares) = r?;
            Ok(FollowerRow {
                node: node.parse()?,
                since_ms,
                seen_ms,
                shares,
            })
        })
        .collect()
    }

    /// Removes a follower's node: forgets it as a follower, with its
    /// endpoints, the copies it said it holds and any trust, and refuses its
    /// subscriptions until `allow_follower`. Returns whether it was a follower.
    pub fn remove_follower(&self, node: &EndpointId) -> Result<bool> {
        let node = node.to_string();
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let was = tx.execute("DELETE FROM followers WHERE node = ?1", params![node])? > 0;
        // A node we follow as well asks for them again at its next sync.
        tx.execute("DELETE FROM endpoints WHERE public = ?1", params![node])?;
        tx.execute("DELETE FROM swarm WHERE node = ?1", params![node])?;
        tx.execute("DELETE FROM trust WHERE node = ?1", params![node])?;
        tx.execute(
            "INSERT OR IGNORE INTO removed_followers (node, removed_ms) VALUES (?1, ?2)",
            params![node, now_ms()],
        )?;
        tx.commit()?;
        Ok(was)
    }

    /// Lets a removed follower's node subscribe again. Returns whether it
    /// was removed.
    pub fn allow_follower(&self, node: &EndpointId) -> Result<bool> {
        let n = self.conn().execute(
            "DELETE FROM removed_followers WHERE node = ?1",
            params![node.to_string()],
        )?;
        Ok(n > 0)
    }

    /// Whether the owner removed this node as a follower.
    pub fn is_removed_follower(&self, node: &EndpointId) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT 1 FROM removed_followers WHERE node = ?1",
                params![node.to_string()],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// The nodes removed as followers, oldest first.
    pub fn removed_followers(&self) -> Result<Vec<EndpointId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT node FROM removed_followers ORDER BY removed_ms")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        rows.map(|r| Ok(r?.parse()?)).collect()
    }

    // ---- identity keys (ADR 0010) ----

    /// Checks the key certificate `cert`, dated `cert_ms`, against what we
    /// know of its identity's keys, and keeps it if it's the newest we've
    /// seen. Refuses a key that a newer certificate revoked. Returns true
    /// if this certificate revoked the keys before it.
    pub fn check_key(&self, cert: &SignedObject, key: &Key, cert_ms: i64) -> Result<bool> {
        let conn = self.conn();
        let actor = key.actor.to_string();
        let known: Option<(i64, Option<i64>)> = conn
            .query_row(
                "SELECT cert_ms, revoked_before_ms FROM identity_keys WHERE actor = ?1",
                params![actor],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let revoked_before = known.and_then(|(_, before)| before);
        ensure!(
            revoked_before.is_none_or(|before| cert_ms >= before),
            "signed with a key that {} has revoked",
            key.actor.fmt_short()
        );
        if known.is_some_and(|(newest, _)| cert_ms <= newest) {
            return Ok(false);
        }
        let revokes = key.earlier_keys == EarlierKeys::Revoked;
        let revoked_before = if revokes {
            Some(cert_ms)
        } else {
            revoked_before
        };
        conn.execute(
            "INSERT INTO identity_keys (actor, cert, cert_ms, revoked_before_ms)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(actor) DO UPDATE SET cert = excluded.cert,
                 cert_ms = excluded.cert_ms, revoked_before_ms = excluded.revoked_before_ms",
            params![actor, serde_json::to_string(cert)?, cert_ms, revoked_before],
        )?;
        Ok(revokes)
    }

    /// Whether `obj` was signed by a key its identity has since revoked.
    pub fn signed_by_revoked_key(&self, obj: &SignedObject) -> Result<bool> {
        let before: Option<Option<i64>> = self
            .conn()
            .query_row(
                "SELECT revoked_before_ms FROM identity_keys WHERE actor = ?1",
                params![obj.signer().to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(before
            .flatten()
            .is_some_and(|before| signed_before(obj, before)))
    }

    /// Deletes the stored objects of `actor` signed by keys certified before
    /// `before_ms`, which a newer certificate revoked (ADR 0010), and its
    /// stored profile if one of those keys signed it. With `refetch`, keeps
    /// each deleted object's ID and when it arrived, to ask the identity's
    /// node for a copy signed by its new key. Returns how many it deleted.
    pub fn drop_revoked(&self, actor: &PublicKey, before_ms: i64, refetch: bool) -> Result<usize> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let mut dropped = Vec::new();
        {
            let mut stmt =
                tx.prepare("SELECT id, received_ms, signed FROM objects WHERE actor = ?1")?;
            let rows = stmt.query_map(params![actor.to_string()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            for row in rows {
                let (id, received, json) = row?;
                let obj: SignedObject =
                    serde_json::from_str(&json).context("corrupt stored object")?;
                if signed_before(&obj, before_ms) {
                    dropped.push((id, received));
                }
            }
        }
        // Their kept evidence goes too (ADR 0046 §3.2a): what they signed
        // with the revoked keys, held or only kept as a copy.
        let mut gone: Vec<String> = dropped.iter().map(|(id, _)| id.clone()).collect();
        for copy in evidence::copies(&tx, Some(&actor.to_string()))? {
            if signed_before(&copy, before_ms) {
                gone.push(copy.id().to_string());
            }
        }
        for (id, received) in &dropped {
            tx.execute("DELETE FROM objects WHERE id = ?1", params![id])?;
            tx.execute("DELETE FROM found_posts WHERE id = ?1", params![id])?;
            tx.execute("DELETE FROM found_blobs WHERE post = ?1", params![id])?;
            tx.execute("DELETE FROM opened_posts WHERE id = ?1", params![id])?;
            remove_from_search(&tx, id)?;
            if refetch {
                tx.execute(
                    "INSERT OR IGNORE INTO refetch (id, actor, received_ms) VALUES (?1, ?2, ?3)",
                    params![id, actor.to_string(), received],
                )?;
            }
        }
        evidence::remove_objects(&tx, &gone)?;
        // A thief's deletes go too (ADR 0019): the post they named is asked
        // for again, and comes back if the owner's node still has it.
        let mut undone = Vec::new();
        {
            let mut stmt = tx.prepare("SELECT id, signed FROM tombstones WHERE actor = ?1")?;
            let rows = stmt.query_map(params![actor.to_string()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (id, json) = row?;
                let delete: SignedObject =
                    serde_json::from_str(&json).context("corrupt tombstone")?;
                if signed_before(&delete, before_ms) {
                    undone.push(id);
                }
            }
        }
        for id in &undone {
            tx.execute("DELETE FROM tombstones WHERE id = ?1", params![id])?;
            if refetch {
                tx.execute(
                    "INSERT OR IGNORE INTO refetch (id, actor, received_ms) VALUES (?1, ?2, ?3)",
                    params![id, actor.to_string(), now_ms()],
                )?;
            }
        }
        let profile: Option<String> = tx
            .query_row(
                "SELECT signed FROM profiles WHERE actor = ?1",
                params![actor.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(json) = profile
            && signed_before(&serde_json::from_str(&json)?, before_ms)
        {
            tx.execute(
                "DELETE FROM profiles WHERE actor = ?1",
                params![actor.to_string()],
            )?;
            profiles::forget_icon(&tx, &actor.to_string())?;
            remove_from_search(&tx, &actor.to_string())?;
        }
        // Their hosting reshares of this node's posts aren't named any more.
        // Only each reshare's ID is kept here, not which key signed it, so
        // all of them go: a thief's would pass the rechecks by serving the
        // file. Their own node signs its reshares again with the new key and
        // tells this one again, and is noted again then (ADR 0025, 0010).
        tx.execute(
            "DELETE FROM resharer_hosts WHERE actor = ?1",
            params![actor.to_string()],
        )?;
        tx.commit()?;
        Ok(dropped.len())
    }

    /// Up to `limit` objects of `actor` still to ask its node for again,
    /// with when each first arrived.
    pub fn refetch_due(&self, actor: &PublicKey, limit: usize) -> Result<Vec<(ObjectId, i64)>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare("SELECT id, received_ms FROM refetch WHERE actor = ?1 LIMIT ?2")?;
        let rows = stmt.query_map(params![actor.to_string(), limit as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        rows.map(|r| {
            let (id, received) = r?;
            Ok((id.parse()?, received))
        })
        .collect()
    }

    /// Forgets objects that were asked for again, whether they came back or not.
    pub fn refetch_done(&self, ids: &[ObjectId]) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        for id in ids {
            tx.execute("DELETE FROM refetch WHERE id = ?1", params![id.to_string()])?;
        }
        tx.commit()?;
        Ok(())
    }

    // ---- profiles ----

    /// Stores `obj`, the signed form of `person`, in place of the identity's
    /// profile. Every sync brings the profile again, usually unchanged, and
    /// then nothing is written.
    pub fn upsert_profile(&self, person: &Person, obj: &SignedObject) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        upsert_profile(&tx, person, obj)?;
        tx.commit()?;
        Ok(())
    }

    pub fn profile(&self, actor: &PublicKey) -> Result<Option<SignedObject>> {
        let json: Option<String> = self
            .conn()
            .query_row(
                "SELECT signed FROM profiles WHERE actor = ?1",
                params![actor.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        json.map(|j| serde_json::from_str(&j).context("corrupt stored profile"))
            .transpose()
    }

    /// The media endpoints the newest profile held for `actor` gives, those
    /// that check out (ADR 0024). An older profile's never replaces it, so
    /// neither do its bindings.
    pub fn media_endpoints_of(&self, actor: &PublicKey) -> Result<Vec<EndpointBinding>> {
        Ok(match self.profile(actor)?.map(|obj| obj.verify()) {
            Some(Ok(Payload::Person(person))) if person.actor == *actor => {
                person.media_endpoints().cloned().collect()
            }
            _ => vec![],
        })
    }

    pub fn profile_name(&self, actor: &PublicKey) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT name FROM profiles WHERE actor = ?1",
                params![actor.to_string()],
                |row| row.get(0),
            )
            .optional()?)
    }

    // ---- a directory's lists (ADR 0015) ----

    /// The node read for someone listed, if they are.
    pub fn listed_node(&self, actor: &PublicKey) -> Result<Option<EndpointId>> {
        let node: Option<String> = self
            .conn()
            .query_row(
                "SELECT node FROM listed WHERE actor = ?1",
                params![actor.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(node.map(|node| node.parse()).transpose()?)
    }

    pub fn listed_count(&self) -> Result<usize> {
        let n: i64 = self
            .conn()
            .query_row("SELECT COUNT(*) FROM listed", [], |row| row.get(0))?;
        Ok(n as usize)
    }

    /// How many people first asked to be listed at or after `since_ms`.
    pub fn new_listings_since(&self, since_ms: i64) -> Result<usize> {
        let n: i64 = self.conn().query_row(
            "SELECT COUNT(*) FROM listed WHERE asked_ms >= ?1",
            params![since_ms],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }

    /// Lists someone, read through `node`. If they're listed through another
    /// node already, reads this one instead, and soon.
    pub fn add_listed(&self, actor: &PublicKey, node: &EndpointId) -> Result<()> {
        self.conn().execute(
            "INSERT INTO listed (actor, node, asked_ms) VALUES (?1, ?2, ?3)
             ON CONFLICT(actor) DO UPDATE SET node = excluded.node, latest = 0, tried_ms = 0",
            params![actor.to_string(), node.to_string(), now_ms()],
        )?;
        Ok(())
    }

    /// Those listed who haven't been tried since `tried_before_ms`, the longest
    /// waiting first.
    pub fn listed_due(&self, tried_before_ms: i64) -> Result<Vec<Listed>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT actor, node, latest FROM listed WHERE tried_ms <= ?1 ORDER BY tried_ms",
        )?;
        let rows = stmt.query_map(params![tried_before_ms], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        rows.map(|row| {
            let (actor, node, latest) = row?;
            Ok(Listed {
                actor: actor.parse()?,
                node: node.parse()?,
                latest: latest as u64,
            })
        })
        .collect()
    }

    pub fn set_listed_tried(&self, actor: &PublicKey, now: i64) -> Result<()> {
        self.conn().execute(
            "UPDATE listed SET tried_ms = ?2 WHERE actor = ?1",
            params![actor.to_string(), now],
        )?;
        Ok(())
    }

    /// Someone's node answered, and nothing they're listed with changed.
    pub fn set_listed_read(&self, actor: &PublicKey, latest: u64, now: i64) -> Result<()> {
        self.conn().execute(
            "UPDATE listed SET latest = ?2, read_ms = ?3 WHERE actor = ?1",
            params![actor.to_string(), latest as i64, now],
        )?;
        Ok(())
    }

    /// What readers are given for someone listed.
    pub fn listed_item(&self, actor: &PublicKey) -> Result<Option<ListingItem>> {
        let item: Option<String> = self
            .conn()
            .query_row(
                "SELECT item FROM listing WHERE key = ?1",
                params![person_listing_key(actor)],
                |row| row.get(0),
            )
            .optional()?;
        item.map(|item| serde_json::from_str(&item).context("corrupt listing"))
            .transpose()
    }

    /// Someone's node answered, and this is what readers are to be given for
    /// them. It takes a new number only if it changed, so readers aren't sent
    /// the same thing again.
    pub fn put_listed(
        &self,
        actor: &PublicKey,
        item: &ListingItem,
        latest: u64,
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE listed SET latest = ?2, read_ms = ?3 WHERE actor = ?1",
            params![actor.to_string(), latest as i64, now],
        )?;
        put_listing(&tx, &person_listing_key(actor), item)?;
        tx.commit()?;
        Ok(())
    }

    /// Drops someone from the lists, telling readers they're gone. Says whether
    /// they were listed.
    pub fn drop_listed(&self, actor: &PublicKey) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let dropped = drop_listed(&tx, actor)?;
        tx.commit()?;
        Ok(dropped)
    }

    /// Drops those whose nodes haven't answered since `before_ms`, or ever,
    /// having asked before it. Returns how many.
    pub fn drop_silent_listed(&self, before_ms: i64) -> Result<usize> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let silent: Vec<String> = {
            let mut stmt =
                tx.prepare("SELECT actor FROM listed WHERE COALESCE(read_ms, asked_ms) < ?1")?;
            let rows = stmt.query_map(params![before_ms], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for actor in &silent {
            drop_listed(&tx, &actor.parse()?)?;
        }
        tx.commit()?;
        Ok(silent.len())
    }

    /// Notes a machine that greeted this directory. If it's on the map, says
    /// when it was last greeted back.
    pub fn heard_machine(&self, machine: &EndpointId, now: i64) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .query_row(
                "UPDATE map SET heard_ms = ?2 WHERE machine = ?1 RETURNING greeted_ms",
                params![machine.to_string(), now],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// A machine answered when greeted back: it goes on the map with its
    /// record. If the map is full, it takes the place of the one heard from
    /// longest ago.
    pub fn put_machine(
        &self,
        machine: &EndpointId,
        record: &MachineRecord,
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO map (machine, heard_ms, greeted_ms) VALUES (?1, ?2, ?2)
             ON CONFLICT(machine) DO UPDATE SET heard_ms = ?2, greeted_ms = ?2",
            params![machine.to_string(), now],
        )?;
        let item = ListingItem::Machine {
            record: record.clone(),
        };
        put_listing(&tx, &machine_listing_key(machine), &item)?;
        let oldest: Vec<String> = {
            let mut stmt =
                tx.prepare("SELECT machine FROM map ORDER BY heard_ms DESC LIMIT -1 OFFSET ?1")?;
            let rows = stmt.query_map(params![MAX_MAP], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for machine in &oldest {
            forget_machine(&tx, machine)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Takes machines not heard from since `before_ms` off the map. Readers
    /// aren't told: a machine's record says how old it is.
    pub fn forget_silent_machines(&self, before_ms: i64) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let silent: Vec<String> = {
            let mut stmt = tx.prepare("SELECT machine FROM map WHERE heard_ms < ?1")?;
            let rows = stmt.query_map(params![before_ms], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for machine in &silent {
            forget_machine(&tx, machine)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// How many people and machines a directory holds.
    pub fn directory_counts(&self) -> Result<(u64, u64)> {
        let conn = self.conn();
        let count = |table: &str| -> Result<u64> {
            let sql = format!("SELECT COUNT(*) FROM {table}");
            let n: i64 = conn.query_row(&sql, [], |row| row.get(0))?;
            Ok(n as u64)
        };
        Ok((count("listed")?, count("map")?))
    }

    /// A page of the lists: entries numbered above `since`, in order, stopping
    /// before `MAX_LISTING_PAGE_BYTES`. Also the newest number ever given, which
    /// never goes down, though the row that had it may have gone.
    pub fn listing_since(&self, since: u64, limit: u32) -> Result<(Vec<ListingEntry>, u64)> {
        let conn = self.conn();
        let latest: Option<i64> = conn
            .query_row(
                "SELECT seq FROM sqlite_sequence WHERE name = 'listing'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let mut stmt =
            conn.prepare("SELECT seq, item FROM listing WHERE seq > ?1 ORDER BY seq LIMIT ?2")?;
        let mut rows = stmt.query(params![since as i64, limit])?;
        let mut entries = Vec::new();
        let mut bytes = 0;
        while let Some(row) = rows.next()? {
            let item: String = row.get(1)?;
            bytes += item.len();
            if !entries.is_empty() && bytes > MAX_LISTING_PAGE_BYTES {
                break;
            }
            let mut item: ListingItem = serde_json::from_str(&item).context("corrupt listing")?;
            // What the hide list holds isn't given out (ADR 0042 §6).
            if let ListingItem::Person {
                posts, reshares, ..
            } = &mut item
            {
                posts.retain(|p| !hide_held_object(&conn, p));
                reshares.retain(|r| {
                    !hide_held_object(&conn, &r.announce) && !hide_held_object(&conn, &r.post)
                });
            }
            entries.push(ListingEntry {
                seq: row.get::<_, i64>(0)? as u64,
                item,
            });
        }
        Ok((entries, latest.unwrap_or(0) as u64))
    }

    // ---- the machines this node knows (ADR 0015's step 3) ----

    /// The machines stored, and when the last hour's new ones were dialled. A
    /// row that doesn't read back is left out.
    pub fn machines(&self) -> Result<(Vec<meet::Entry>, Vec<meet::Dial>)> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT machine, record, source, heard_ms, met_ms, tried_ms, tries, answered_ms,
                    counts, faded_ms
             FROM machines",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                (
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                ),
                row.get::<_, String>(8)?,
                row.get(9)?,
            ))
        })?;
        let mut entries = Vec::new();
        for row in rows {
            let (machine, record, source, times, counts, faded_ms) = row?;
            let (heard_ms, met_ms, tried_ms, tries, answered_ms) = times;
            let entry = (|| -> Result<meet::Entry> {
                let machine: EndpointId = machine.parse()?;
                let record: MachineRecord = serde_json::from_str(&record)?;
                let info = record.verify()?;
                ensure!(info.machine == machine, "a record of another machine");
                Ok(meet::Entry {
                    machine,
                    published_ms: osp_proto::parse_rfc3339_ms(&info.published)
                        .context("undated")?,
                    record,
                    source: meet::Source::from_db(&source)?,
                    heard_ms,
                    met_ms,
                    tried_ms,
                    tries,
                    answered_ms,
                    counts: serde_json::from_str(&counts)?,
                    faded_ms,
                })
            })();
            match entry {
                Ok(entry) => entries.push(entry),
                Err(e) => tracing::warn!("leaving out a machine stored that doesn't read: {e:#}"),
            }
        }
        let mut stmt = conn
            .prepare("SELECT at_ms, less_heard, greeted_back FROM machine_dials ORDER BY at_ms")?;
        let dials = stmt
            .query_map([], |row| {
                Ok(meet::Dial {
                    at_ms: row.get(0)?,
                    less_heard: row.get(1)?,
                    greeted_back: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok((entries, dials))
    }

    /// Writes what changed in the table, all at once.
    pub fn save_machines(&self, changes: &meet::Changes) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        for e in &changes.put {
            tx.execute(
                "INSERT OR REPLACE INTO machines (machine, record, source, heard_ms, met_ms,
                    tried_ms, tries, answered_ms, counts, faded_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    e.machine.to_string(),
                    serde_json::to_string(&e.record)?,
                    e.source.to_db(),
                    e.heard_ms,
                    e.met_ms,
                    e.tried_ms,
                    e.tries,
                    e.answered_ms,
                    serde_json::to_string(&e.counts)?,
                    e.faded_ms,
                ],
            )?;
        }
        for machine in &changes.removed {
            tx.execute(
                "DELETE FROM machines WHERE machine = ?1",
                params![machine.to_string()],
            )?;
        }
        for start in &changes.starts {
            tx.execute(
                "INSERT OR REPLACE INTO machine_starts (machine, started_ms, first_seen_ms)
                 VALUES (?1, ?2, ?3)",
                params![
                    start.machine.to_string(),
                    start.started_ms,
                    start.first_seen_ms
                ],
            )?;
        }
        for machine in &changes.starts_removed {
            tx.execute(
                "DELETE FROM machine_starts WHERE machine = ?1",
                params![machine.to_string()],
            )?;
        }
        if let Some(dials) = &changes.dials {
            tx.execute("DELETE FROM machine_dials", [])?;
            for dial in dials {
                tx.execute(
                    "INSERT INTO machine_dials (at_ms, less_heard, greeted_back)
                     VALUES (?1, ?2, ?3)",
                    params![dial.at_ms, dial.less_heard, dial.greeted_back],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Forgets every machine known, for a new machine name.
    pub fn forget_machines(&self) -> Result<()> {
        self.conn().execute_batch(
            "DELETE FROM machines; DELETE FROM machine_dials; DELETE FROM machine_starts;",
        )?;
        Ok(())
    }

    /// When the machines seen started. A row that doesn't read is left out.
    pub fn machine_starts(&self) -> Result<Vec<meet::Start>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare("SELECT machine, started_ms, first_seen_ms FROM machine_starts")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get(1)?, row.get(2)?))
        })?;
        let mut starts = Vec::new();
        for row in rows {
            let (machine, started_ms, first_seen_ms) = row?;
            match machine.parse() {
                Ok(machine) => starts.push(meet::Start {
                    machine,
                    started_ms,
                    first_seen_ms,
                }),
                Err(e) => tracing::warn!("leaving out a machine's start that doesn't read: {e}"),
            }
        }
        Ok(starts)
    }

    // ---- what came from directories (ADR 0015) ----

    pub fn is_following(&self, actor: &PublicKey) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM follows WHERE actor = ?1)",
            params![actor.to_string()],
            |row| row.get(0),
        )?)
    }

    /// How far this node has read a directory's lists: 0 if only a reader
    /// before `reader` got that far, as it passed over entries this one takes.
    pub fn directory_cursor(&self, directory: &EndpointId, reader: u32) -> Result<u64> {
        let cursor: Option<i64> = self
            .conn()
            .query_row(
                "SELECT cursor FROM directories_read WHERE directory = ?1 AND reader >= ?2",
                params![directory.to_string(), reader],
                |row| row.get(0),
            )
            .optional()?;
        Ok(cursor.unwrap_or(0) as u64)
    }

    pub fn set_directory_cursor(
        &self,
        directory: &EndpointId,
        cursor: u64,
        reader: u32,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO directories_read (directory, cursor, reader)
             VALUES (?1, ?2, ?3)",
            params![directory.to_string(), cursor as i64, reader],
        )?;
        Ok(())
    }

    /// Keeps someone found through `directory`: `posts`, in place of those it
    /// brought before, and `profile` unless the one stored is newer. The caller
    /// has checked them. A post that's here for another reason stays as it is.
    #[cfg(test)]
    pub fn keep_found(
        &self,
        directory: &EndpointId,
        person: &Person,
        profile: &SignedObject,
        posts: &[(SignedObject, Payload)],
        now: i64,
    ) -> Result<bool> {
        self.keep_found_with(directory, person, profile, posts, &[], now)
    }

    /// The same, with their reshares (ADR 0025): each reshare and the post it
    /// points at are kept as found, and one the directory marked hosting
    /// names its resharer as a source of that post's media. Returns whether
    /// they're new here: the node held no profile of theirs.
    pub fn keep_found_with(
        &self,
        directory: &EndpointId,
        person: &Person,
        profile: &SignedObject,
        posts: &[(SignedObject, Payload)],
        reshares: &[FoundReshare],
        now: i64,
    ) -> Result<bool> {
        let actor = person.actor.to_string();
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let held: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM profiles WHERE actor = ?1)",
            params![actor],
            |row| row.get(0),
        )?;
        let earlier: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id FROM found_posts WHERE actor = ?1")?;
            let rows = stmt.query_map(params![actor], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let ids: Vec<String> = posts
            .iter()
            .map(|(obj, _)| obj.id().to_string())
            .chain(
                reshares
                    .iter()
                    .flat_map(|r| [r.announce.id().to_string(), r.post.id().to_string()]),
            )
            .collect();
        for id in earlier.iter().filter(|id| !ids.contains(id)) {
            drop_found_post(&tx, id)?;
        }
        let mut bytes = serde_json::to_vec(profile)?.len();
        for (obj, payload) in posts {
            bytes += serde_json::to_vec(obj)?.len();
            let id = obj.id().to_string();
            if insert_object(&tx, obj, payload, now, None)? {
                tx.execute(
                    "INSERT INTO found_posts (id, actor) VALUES (?1, ?2)",
                    params![id, actor],
                )?;
            }
            let found: Option<i64> = tx
                .query_row(
                    "SELECT 1 FROM found_posts WHERE id = ?1",
                    params![id],
                    |row| row.get(0),
                )
                .optional()?;
            if let (Some(_), Payload::Note(note)) = (found, payload) {
                for (blob, size) in note.sized_blobs() {
                    tx.execute(
                        "INSERT OR IGNORE INTO found_blobs (blob, post, size) VALUES (?1, ?2, ?3)",
                        params![blob.to_string(), id, size as i64],
                    )?;
                }
            }
        }
        for r in reshares {
            bytes += serde_json::to_vec(&r.announce)?.len() + serde_json::to_vec(&r.post)?.len();
            keep_found_reshare(&tx, r, &actor, now)?;
        }
        if profile_is_newer(&tx, person)? {
            upsert_profile(&tx, person, profile)?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO found_people (actor, directory, read_ms, bytes)
             VALUES (?1, ?2, ?3, ?4)",
            params![actor, directory.to_string(), now, bytes as i64],
        )?;
        tx.commit()?;
        Ok(!held)
    }

    /// Someone's own profile, dated `published_ms`, says they may not be
    /// listed: whatever directory brought them, what was found of them goes,
    /// and the date is kept, so an older profile a directory still lists
    /// can't bring them back. The caller has checked this node holds no later
    /// profile of theirs. Only the newest `MAX_WITHDRAWN` are kept.
    pub fn found_person_withdrew(&self, actor: &PublicKey, published_ms: i64) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let actor_text = actor.to_string();
        tx.execute(
            "INSERT INTO withdrawn_people (actor, published_ms, noted_ms) VALUES (?1, ?2, ?3)
             ON CONFLICT (actor) DO UPDATE SET
                 published_ms = MAX(published_ms, excluded.published_ms),
                 noted_ms = excluded.noted_ms",
            params![actor_text, published_ms, now_ms()],
        )?;
        tx.execute(
            "DELETE FROM withdrawn_people WHERE actor IN (
                 SELECT actor FROM withdrawn_people ORDER BY noted_ms DESC, actor
                 LIMIT -1 OFFSET ?1)",
            params![MAX_WITHDRAWN as i64],
        )?;
        let found: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM found_people WHERE actor = ?1)",
            params![actor_text],
            |row| row.get(0),
        )?;
        if found {
            drop_found_person(&tx, actor)?;
        }
        // Kept evidence outlives a listing, not a withdrawal (ADR 0046 §3.2a).
        evidence::remove_person(&tx, &actor_text)?;
        tx.commit()?;
        Ok(())
    }

    /// The date of the latest profile in which someone said they may not be
    /// listed, as `found_person_withdrew` kept it.
    pub fn withdrawn_at(&self, actor: &PublicKey) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT published_ms FROM withdrawn_people WHERE actor = ?1",
                params![actor.to_string()],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// A later profile lets someone be listed again.
    pub fn forget_withdrawal(&self, actor: &PublicKey) -> Result<()> {
        self.conn().execute(
            "DELETE FROM withdrawn_people WHERE actor = ?1",
            params![actor.to_string()],
        )?;
        Ok(())
    }

    /// Drops what `directory` brought of someone, if that's where they came
    /// from. A directory can't take away what another brought.
    pub fn forget_found(&self, directory: &EndpointId, actor: &PublicKey) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let from_it: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM found_people WHERE actor = ?1 AND directory = ?2)",
            params![actor.to_string(), directory.to_string()],
            |row| row.get(0),
        )?;
        if from_it {
            drop_found_person(&tx, actor)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Drops all that `directory` brought, to read it again from the start.
    pub fn forget_directory(&self, directory: &EndpointId) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let people: Vec<String> = {
            let mut stmt = tx.prepare("SELECT actor FROM found_people WHERE directory = ?1")?;
            let rows = stmt.query_map(params![directory.to_string()], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for actor in &people {
            drop_found_person(&tx, &actor.parse()?)?;
        }
        tx.execute(
            "DELETE FROM directories_read WHERE directory = ?1",
            params![directory.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Someone found is followed now: what came of them stays, as any follow's
    /// posts do, and no longer counts as found.
    pub fn found_person_is_followed(&self, actor: &PublicKey) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let ids: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id FROM found_posts WHERE actor = ?1")?;
            let rows = stmt.query_map(params![actor.to_string()], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for id in &ids {
            found_post_is_kept(&tx, id)?;
        }
        opened::opened_author_is_followed(&tx, actor)?;
        tx.execute(
            "DELETE FROM found_people WHERE actor = ?1",
            params![actor.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The found post `blob` belongs to, when that's all it belongs to here:
    /// its author's, found through a directory, not followed, and not shared
    /// by this node's owner, which takes it off the found posts (ADR 0024).
    /// Its media is fetched only through viewing endpoints. None for any
    /// other blob, which is fetched the usual way.
    pub fn found_only_post(&self, blob: &BlobHash) -> Result<Option<(ObjectId, Note)>> {
        // A post kept here for good says so: it's fetched the usual way.
        let kept: Option<i64> = self
            .conn()
            .query_row(
                "SELECT 1 FROM declared_sizes WHERE blob = ?1",
                params![blob.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        if kept.is_some() {
            return Ok(None);
        }
        let posts: Vec<String> = {
            let conn = self.conn();
            let mut stmt =
                conn.prepare("SELECT COALESCE(note, post) FROM found_blobs WHERE blob = ?1")?;
            let rows = stmt.query_map(params![blob.to_string()], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for id in posts {
            let id: ObjectId = id.parse()?;
            let Some(obj) = self.get_object(&id)? else {
                continue;
            };
            if let Ok(Payload::Note(note)) = obj.verify()
                && note.blobs().any(|b| b == *blob)
                && !self.is_following(&note.actor)?
            {
                return Ok(Some((id, note)));
            }
        }
        Ok(None)
    }

    /// Whether `blob` is named here only by posts a directory brought, whatever
    /// became of them: such a blob is never fetched the usual way (ADR 0024).
    pub fn only_found_names(&self, blob: &BlobHash) -> Result<bool> {
        let conn = self.conn();
        let found: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM found_blobs WHERE blob = ?1 LIMIT 1",
                params![blob.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        let kept: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM declared_sizes WHERE blob = ?1",
                params![blob.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some() && kept.is_none())
    }

    /// The resharers a directory marked as hosting `post` (ADR 0025), from
    /// the listings this node holds.
    pub fn found_hosts_of(&self, post: &ObjectId) -> Result<Vec<PublicKey>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT DISTINCT actor FROM found_hosts WHERE note = ?1")?;
        let rows = stmt.query_map(params![post.to_string()], |row| row.get::<_, String>(0))?;
        rows.map(|actor| Ok(actor?.parse()?)).collect()
    }

    /// The reshares of `post` that came with it through directories: those
    /// marked hosting, and those of a post with files. A reshare of a post
    /// with only words, not hosting, isn't linked to it here. Newest first,
    /// at most `MAX_FOUND_RESHARES_SHOWN`.
    pub fn found_reshares_of(&self, post: &ObjectId) -> Result<Vec<SignedObject>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT signed FROM objects WHERE id IN (
                 SELECT via FROM found_hosts WHERE note = ?1
                 UNION SELECT post FROM found_blobs WHERE note = ?1)
             ORDER BY published_ms DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![post.to_string(), MAX_FOUND_RESHARES_SHOWN], |row| {
            row.get::<_, String>(0)
        })?;
        rows.map(|r| serde_json::from_str(&r?).context("corrupt stored object"))
            .collect()
    }

    // ---- a directory's checks of listed reshares (ADR 0025) ----

    pub fn reshare_check(&self, announce: &ObjectId) -> Result<Option<ReshareCheck>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT passed, fails, checked_ms FROM reshare_checks WHERE announce = ?1",
                params![announce.to_string()],
                |row| {
                    Ok(ReshareCheck {
                        passed: row.get::<_, i64>(0)? != 0,
                        fails: row.get::<_, i64>(1)? as u32,
                        checked_ms: row.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    /// Notes how a check of `actor`'s reshare `announce` of `post` went.
    pub fn note_reshare_check(
        &self,
        announce: &ObjectId,
        actor: &PublicKey,
        post: &ObjectId,
        passed: bool,
        now: i64,
    ) -> Result<ReshareCheck> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO reshare_checks (announce, actor, post, passed, fails, checked_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(announce) DO UPDATE SET
                 passed = MAX(passed, excluded.passed),
                 fails = CASE WHEN excluded.passed = 1 THEN 0 ELSE fails + 1 END,
                 checked_ms = excluded.checked_ms",
            params![
                announce.to_string(),
                actor.to_string(),
                post.to_string(),
                passed as i64,
                (!passed) as i64,
                now
            ],
        )?;
        drop(conn);
        self.reshare_check(announce)?
            .context("a reshare check just noted is missing")
    }

    /// Notes a listed reshare that doesn't claim to host, so a `Delete` of its
    /// post finds it. It's never checked.
    pub fn note_plain_reshare(
        &self,
        announce: &ObjectId,
        actor: &PublicKey,
        post: &ObjectId,
        now: i64,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT OR IGNORE INTO reshare_checks (announce, actor, post, checked_ms, claims)
             VALUES (?1, ?2, ?3, ?4, 0)",
            params![
                announce.to_string(),
                actor.to_string(),
                post.to_string(),
                now
            ],
        )?;
        Ok(())
    }

    /// Puts `item` in place of someone's listing, as it is, for readers.
    pub fn replace_listed_item(&self, actor: &PublicKey, item: &ListingItem) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        put_listing(&tx, &person_listing_key(actor), item)?;
        tx.commit()?;
        Ok(())
    }

    /// Says whether `announce` is listed as hosting, for counting a post's.
    pub fn set_reshare_hosting(&self, announce: &ObjectId, hosting: bool) -> Result<()> {
        self.conn().execute(
            "UPDATE reshare_checks SET hosting = ?2 WHERE announce = ?1",
            params![announce.to_string(), hosting as i64],
        )?;
        Ok(())
    }

    /// The listed reshares of `post` that say they host it (ADR 0025), each
    /// with when its resharer first asked to be listed, whether its checks
    /// pass (one passed, and not `fails_unmark` failed in a row since), and
    /// whether it's listed as hosting now.
    pub fn hosting_claims(&self, post: &ObjectId, fails_unmark: u32) -> Result<Vec<HostingClaim>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT reshare_checks.announce, reshare_checks.actor, listed.asked_ms,
                    reshare_checks.passed = 1 AND reshare_checks.fails < ?2,
                    reshare_checks.hosting
             FROM reshare_checks LEFT JOIN listed ON listed.actor = reshare_checks.actor
             WHERE reshare_checks.post = ?1 AND reshare_checks.claims = 1",
        )?;
        let rows = stmt.query_map(params![post.to_string(), fails_unmark], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<i64>>(2)?,
                row.get::<_, bool>(3)?,
                row.get::<_, bool>(4)?,
            ))
        })?;
        rows.map(|row| {
            let (announce, actor, listed_ms, passing, hosting) = row?;
            Ok(HostingClaim {
                announce: announce.parse()?,
                actor: actor.parse()?,
                listed_ms,
                passing,
                hosting,
            })
        })
        .collect()
    }

    /// The posts with a listed reshare that says it hosts them.
    pub fn posts_with_hosting_claims(&self) -> Result<Vec<ObjectId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT DISTINCT post FROM reshare_checks WHERE claims = 1")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        rows.map(|post| post?.parse()).collect()
    }

    /// Forgets the checks of `actor`'s reshares that aren't listed any more.
    pub fn forget_reshare_checks(&self, actor: &PublicKey, keep: &[ObjectId]) -> Result<()> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT announce FROM reshare_checks WHERE actor = ?1")?;
        let ids: Vec<String> = stmt
            .query_map(params![actor.to_string()], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let keep: Vec<String> = keep.iter().map(|id| id.to_string()).collect();
        for id in ids.iter().filter(|id| !keep.contains(id)) {
            conn.execute(
                "DELETE FROM reshare_checks WHERE announce = ?1",
                params![id],
            )?;
        }
        Ok(())
    }

    /// Whether any of `actor`'s listed reshares was last checked before
    /// `before_ms`.
    pub fn reshare_checks_due(&self, actor: &PublicKey, before_ms: i64) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT 1 FROM reshare_checks
                 WHERE actor = ?1 AND claims = 1 AND checked_ms < ?2 LIMIT 1",
                params![actor.to_string(), before_ms],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .is_some())
    }

    /// Who has a reshare of `post` listed. Their checks of it go.
    pub fn take_reshares_of(&self, post: &ObjectId) -> Result<Vec<PublicKey>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT DISTINCT actor FROM reshare_checks WHERE post = ?1")?;
        let actors: Vec<String> = stmt
            .query_map(params![post.to_string()], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        conn.execute(
            "DELETE FROM reshare_checks WHERE post = ?1",
            params![post.to_string()],
        )?;
        actors.iter().map(|a| Ok(a.parse()?)).collect()
    }

    /// The owner keeps a post that came from a directory, as by resharing it.
    pub fn found_post_stays(&self, id: &ObjectId) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        found_post_is_kept(&tx, &id.to_string())?;
        tx.commit()?;
        Ok(())
    }

    /// Drops those read longest ago until what's left is within the limits.
    /// Returns how many went.
    pub fn trim_found(&self, max_people: usize, max_bytes: u64) -> Result<usize> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let (mut people, mut bytes): (i64, i64) = tx.query_row(
            "SELECT COUNT(*), COALESCE(SUM(bytes), 0) FROM found_people",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let mut dropped = 0;
        if people as usize > max_people || bytes as u64 > max_bytes {
            let oldest: Vec<(String, i64)> = {
                let mut stmt =
                    tx.prepare("SELECT actor, bytes FROM found_people ORDER BY read_ms")?;
                let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            for (actor, size) in oldest {
                if people as usize <= max_people && bytes as u64 <= max_bytes {
                    break;
                }
                drop_found_person(&tx, &actor.parse()?)?;
                people -= 1;
                bytes -= size;
                dropped += 1;
            }
        }
        tx.commit()?;
        Ok(dropped)
    }

    /// The directory someone was found through, if they were.
    pub fn found_through(&self, actor: &PublicKey) -> Result<Option<EndpointId>> {
        let directory: Option<String> = self
            .conn()
            .query_row(
                "SELECT directory FROM found_people WHERE actor = ?1",
                params![actor.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(directory.map(|directory| directory.parse()).transpose()?)
    }

    /// The directory a post came from, if it's here only because of one.
    pub fn post_found_through(&self, id: &ObjectId) -> Result<Option<EndpointId>> {
        let directory: Option<String> = self
            .conn()
            .query_row(
                "SELECT directory FROM found_posts
                 JOIN found_people ON found_people.actor = found_posts.actor
                 WHERE found_posts.id = ?1",
                params![id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(directory.map(|directory| directory.parse()).transpose()?)
    }

    pub fn found_count(&self) -> Result<u64> {
        let n: i64 = self
            .conn()
            .query_row("SELECT COUNT(*) FROM found_people", [], |row| row.get(0))?;
        Ok(n as u64)
    }

    /// Notes `blob` as a file of `post`, which this node reshared with
    /// hosting, so what it serves of it is counted.
    pub fn note_shared(&self, blob: &BlobHash, post: &ObjectId) -> Result<()> {
        self.conn().execute(
            "INSERT OR IGNORE INTO shared_served (blob, post) VALUES (?1, ?2)",
            params![blob.to_string(), post.to_string()],
        )?;
        Ok(())
    }

    /// Adds `bytes` sent of `blob` to its count, if it's a file of a post
    /// this node reshared with hosting.
    pub fn count_shared_served(&self, blob: &BlobHash, bytes: u64) -> Result<()> {
        self.conn().execute(
            "UPDATE shared_served SET bytes = bytes + ?2 WHERE blob = ?1",
            params![blob.to_string(), bytes as i64],
        )?;
        Ok(())
    }

    /// How many posts this node reshared with hosting, and the bytes it has
    /// sent others of their files.
    pub fn shared_served(&self) -> Result<(u64, u64)> {
        let (posts, bytes): (i64, i64) = self.conn().query_row(
            "SELECT COUNT(DISTINCT post), COALESCE(SUM(bytes), 0) FROM shared_served",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok((posts as u64, bytes as u64))
    }

    // ---- search (ADR 0014) ----

    /// Stored posts matching what a person typed: the best match first, and
    /// among equals the newest.
    ///
    ///
    /// Every other request waits while it runs, and a common word can match
    /// most posts, so it ranks the matches by what the index holds (their
    /// words and dates), and reads only the best from `objects`.
    pub fn search_posts(&self, words: &str, limit: u32) -> Result<Vec<SignedObject>> {
        self.search(
            words,
            limit,
            "SELECT objects.signed FROM (
               SELECT search_items.key AS key, bm25(search_text) AS rank,
                      search_items.published_ms AS published_ms
               FROM search_text
               JOIN search_items ON search_items.id = search_text.rowid
               WHERE search_text MATCH ?1 AND search_items.published_ms IS NOT NULL
               ORDER BY rank, published_ms DESC LIMIT ?2
             ) AS best
             JOIN objects ON objects.id = best.key
             ORDER BY best.rank, best.published_ms DESC",
        )
    }

    /// Stored profiles other than `me`'s, with when their newest post or
    /// reshare here was published: newest first, then those with none, by
    /// name.
    pub fn people(&self, me: &PublicKey, limit: u32) -> Result<Vec<(SignedObject, Option<u64>)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "SELECT profiles.signed,
                        (SELECT MAX(published_ms) FROM objects
                         WHERE objects.actor = profiles.actor
                           AND objects.kind IN ('Note', 'Announce') AND {NOT_OPENED}) AS newest
                 FROM profiles WHERE profiles.actor != ?1
                   AND profiles.actor NOT IN (SELECT actor FROM opened_people)
                 ORDER BY newest IS NULL, newest DESC, profiles.name LIMIT ?2"
        ))?;
        let rows = stmt.query_map(params![me.to_string(), limit], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<i64>>(1)?))
        })?;
        rows.map(|r| {
            let (json, newest) = r?;
            let obj = serde_json::from_str(&json).context("corrupt stored profile")?;
            Ok((obj, newest.map(|ms| ms.max(0) as u64)))
        })
        .collect()
    }

    /// When `actor`'s newest post or reshare here was published.
    pub fn newest_ms(&self, actor: &PublicKey) -> Result<Option<u64>> {
        let newest: Option<i64> = self.conn().query_row(
            &format!(
                "SELECT MAX(published_ms) FROM objects
                 WHERE actor = ?1 AND kind IN ('Note', 'Announce') AND {NOT_OPENED}"
            ),
            params![actor.to_string()],
            |row| row.get(0),
        )?;
        Ok(newest.map(|ms| ms.max(0) as u64))
    }

    /// Stored profiles matching what a person typed: the best match first.
    pub fn search_profiles(&self, words: &str, limit: u32) -> Result<Vec<SignedObject>> {
        self.search(
            words,
            limit,
            "SELECT profiles.signed FROM search_text
             JOIN search_items ON search_items.id = search_text.rowid
             JOIN profiles ON profiles.actor = search_items.key
             WHERE search_text MATCH ?1
             ORDER BY bm25(search_text), profiles.name LIMIT ?2",
        )
    }

    fn search(&self, words: &str, limit: u32, sql: &str) -> Result<Vec<SignedObject>> {
        let Some(query) = search_query(words) else {
            return Ok(vec![]);
        };
        let conn = self.conn();
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(params![query, limit], |row| row.get::<_, String>(0))?;
        rows.map(|r| serde_json::from_str(&r?).context("corrupt stored object"))
            .collect()
    }

    // ---- blobs ----

    pub fn blob_class(&self, hash: &BlobHash) -> Result<Option<BlobClass>> {
        Ok(self.blob(hash)?.map(|(class, _)| class))
    }

    /// A blob's class and size, if we hold it.
    pub fn blob(&self, hash: &BlobHash) -> Result<Option<(BlobClass, u64)>> {
        let row: Option<(String, i64)> = self
            .conn()
            .query_row(
                "SELECT class, size FROM blobs WHERE hash = ?1",
                params![hash.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        row.map(|(class, size)| Ok((BlobClass::parse(&class)?, size as u64)))
            .transpose()
    }

    /// The kinds a blob is held under, strongest first, and its size, if
    /// we hold it (ADR 0026).
    pub fn holds(&self, hash: &BlobHash) -> Result<Option<(Vec<BlobClass>, u64)>> {
        let conn = self.conn();
        let hex = hash.to_string();
        let size: Option<i64> = conn
            .query_row(
                "SELECT size FROM blobs WHERE hash = ?1",
                params![hex],
                |row| row.get(0),
            )
            .optional()?;
        let Some(size) = size else {
            return Ok(None);
        };
        let held = held_kinds(&conn, &hex)?;
        Ok((!held.is_empty()).then_some((held, size as u64)))
    }

    /// Records that we hold a blob, for one more reason (ADR 0026). A blob
    /// kept for something else takes no cache room for being opened too,
    /// and has at most one of cache and prefetch, which share a quota: the
    /// stronger. So its class, its strongest hold, only moves up here.
    pub fn put_blob(&self, hash: &BlobHash, hold: impl Into<BlobHold>, size: u64) -> Result<()> {
        let hold = hold.into();
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let hex = hash.to_string();
        tx.execute(
            "INSERT INTO blobs (hash, class, size, added_ms, accessed_ms) VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(hash) DO UPDATE SET accessed_ms = excluded.accessed_ms",
            params![hex, hold.class.as_str(), size as i64, now_ms()],
        )?;
        add_hold(&tx, &hex, hold)?;
        refresh_class(&tx, &hex)?;
        tx.commit()?;
        Ok(())
    }

    /// Drops one reason to keep a blob. Returns whether it was the last, so
    /// the blob is forgotten and its bytes may go; the others stay as they
    /// were. Withdrawing from distributing uses it (ADR 0026 step 2); a
    /// deleted reshare goes through `stop_hosting`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn drop_hold(&self, hash: &BlobHash, hold: impl Into<BlobHold>) -> Result<bool> {
        let hold = hold.into();
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let hex = hash.to_string();
        tx.execute(
            "DELETE FROM holds WHERE hash = ?1 AND kind = ?2 AND post = ?3",
            params![hex, hold.class.as_str(), hold.post_key()],
        )?;
        let gone = !refresh_class(&tx, &hex)?;
        tx.commit()?;
        Ok(gone)
    }

    /// Forgets a blob, whatever it's held for.
    pub fn remove_blob(&self, hash: &BlobHash) -> Result<()> {
        let conn = self.conn();
        for table in ["holds", "blobs"] {
            conn.execute(
                &format!("DELETE FROM {table} WHERE hash = ?1"),
                params![hash.to_string()],
            )?;
        }
        Ok(())
    }

    /// Every blob we hold, with its class.
    pub fn blobs(&self) -> Result<Vec<(BlobHash, BlobClass)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT hash, class FROM blobs")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.map(|r| {
            let (hash, class) = r?;
            Ok((hash.parse()?, BlobClass::parse(&class)?))
        })
        .collect()
    }

    /// Total size of the blobs held under `class`, whatever else holds
    /// them: each quota counts its own holds (ADR 0026).
    pub fn class_bytes(&self, class: BlobClass) -> Result<u64> {
        let n: i64 = self.conn().query_row(
            "SELECT COALESCE(SUM(size), 0) FROM blobs WHERE EXISTS
                 (SELECT 1 FROM holds WHERE holds.hash = blobs.hash AND kind = ?1)",
            params![class.as_str()],
            |row| row.get(0),
        )?;
        Ok(n as u64)
    }

    /// Total size of the blobs under the cache quota: cached and
    /// prefetched, whatever else holds them.
    pub fn evictable_bytes(&self) -> Result<u64> {
        let n: i64 = self.conn().query_row(
            "SELECT COALESCE(SUM(size), 0) FROM blobs WHERE EXISTS
                 (SELECT 1 FROM holds WHERE holds.hash = blobs.hash
                  AND kind IN ('cache', 'prefetch'))",
            [],
            |row| row.get(0),
        )?;
        Ok(n as u64)
    }

    /// Notes that one of my devices just used a blob, so the cache keeps
    /// it longer.
    pub fn touch_blob(&self, hash: &BlobHash) -> Result<()> {
        let now = now_ms();
        self.conn().execute(
            "UPDATE blobs SET accessed_ms = ?2 WHERE hash = ?1 AND accessed_ms < ?3",
            params![hash.to_string(), now, now - TOUCH_EVERY_MS],
        )?;
        Ok(())
    }

    /// Forgets cached blobs, then prefetched ones, each in the order they
    /// were used, longest ago first, until at least `bytes` are freed or
    /// none are left (doc 13). That frees their room in the cache quota.
    /// Returns those held for nothing else, so their data can be released:
    /// one also held for another reason stays, as that holds it.
    pub fn evict_cache(&self, bytes: u64) -> Result<Vec<BlobHash>> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let mut picked = Vec::new();
        let mut freed = 0;
        {
            let mut stmt = tx.prepare(
                "SELECT blobs.hash, size FROM blobs JOIN holds ON holds.hash = blobs.hash
                 WHERE kind IN ('cache', 'prefetch')
                 ORDER BY kind = 'prefetch', accessed_ms, blobs.added_ms",
            )?;
            let mut rows = stmt.query([])?;
            while freed < bytes
                && let Some(row) = rows.next()?
            {
                picked.push(row.get::<_, String>(0)?);
                freed += row.get::<_, i64>(1)? as u64;
            }
        }
        let mut evicted = Vec::new();
        for hex in picked {
            tx.execute(
                "DELETE FROM holds WHERE hash = ?1 AND kind IN ('cache', 'prefetch')",
                params![hex],
            )?;
            if !refresh_class(&tx, &hex)? {
                evicted.push(hex.parse::<BlobHash>()?);
            }
        }
        tx.commit()?;
        Ok(evicted)
    }

    /// The largest size any stored post declares for a blob. The blob's
    /// real size is fixed by its hash, so a smaller claim elsewhere is
    /// simply wrong, and it mustn't stop the honest post's media loading.
    /// The size the posts here declare for `blob`: those kept, or else those
    /// a directory brought, which may be watched (ADR 0024).
    pub fn declared_size(&self, blob: &BlobHash) -> Result<Option<u64>> {
        let conn = self.conn();
        let size: Option<i64> = conn
            .query_row(
                "SELECT size FROM declared_sizes WHERE blob = ?1",
                params![blob.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        let size = match size {
            Some(size) => Some(size),
            None => conn.query_row(
                "SELECT COALESCE(
                     (SELECT MAX(size) FROM found_blobs WHERE blob = ?1),
                     (SELECT MAX(size) FROM icons WHERE blob = ?1))",
                params![blob.to_string()],
                |row| row.get(0),
            )?,
        };
        Ok(size.map(|s| s as u64))
    }

    /// Who posted `blob`, from the posts we have, or whose picture it is.
    pub fn blob_author(&self, blob: &BlobHash) -> Result<Option<PublicKey>> {
        let author: Option<Option<String>> = self
            .conn()
            .query_row(
                "SELECT COALESCE(
                     (SELECT author FROM declared_sizes WHERE blob = ?1),
                     (SELECT actor FROM icons WHERE blob = ?1 LIMIT 1))",
                params![blob.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(author.flatten().map(|a| a.parse()).transpose()?)
    }

    /// Counts media bytes sent to another node on `day`, and drops days past
    /// `SERVED_DAYS`.
    pub fn count_served(&self, day: i64, bytes: u64) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO served_days (day, bytes) VALUES (?1, ?2)
             ON CONFLICT(day) DO UPDATE SET bytes = bytes + excluded.bytes",
            params![day, bytes as i64],
        )?;
        conn.execute(
            "DELETE FROM served_days WHERE day <= ?1",
            params![day - SERVED_DAYS],
        )?;
        Ok(())
    }

    /// Whose media `blob` is, and the first post stored that includes it,
    /// for an event: a profile picture has no post.
    pub fn media_names(&self, blob: &BlobHash) -> Result<(Option<PublicKey>, Option<ObjectId>)> {
        let Some(author) = self.blob_author(blob)? else {
            return Ok((None, None));
        };
        let post: Option<Option<String>> = self
            .conn()
            .query_row(
                "SELECT COALESCE(
                     (SELECT post FROM declared_sizes WHERE blob = ?1),
                     (SELECT post FROM found_blobs WHERE blob = ?1 LIMIT 1))",
                params![blob.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok((Some(author), post.flatten().map(|p| p.parse()).transpose()?))
    }

    /// The resharer whose node `node` is noted as hosting `blob` (ADR 0025),
    /// by their own signed reshare.
    pub fn hosting_resharer(
        &self,
        blob: &BlobHash,
        node: &EndpointId,
    ) -> Result<Option<PublicKey>> {
        let actor: Option<String> = self
            .conn()
            .query_row(
                "SELECT actor FROM resharer_hosts WHERE blob = ?1 AND node = ?2 LIMIT 1",
                params![blob.to_string(), node.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(actor.map(|a| a.parse()).transpose()?)
    }

    /// The nodes `actor`'s profile here names.
    pub fn nodes_of(&self, actor: &PublicKey) -> Result<Vec<EndpointId>> {
        Ok(match self.profile(actor)?.map(|p| p.verify()) {
            Some(Ok(Payload::Person(person))) => person.nodes,
            _ => Vec::new(),
        })
    }

    /// Whether the last sync with `actor`, someone followed, failed.
    pub fn last_sync_failed(&self, actor: &PublicKey) -> Result<bool> {
        let failed: Option<bool> = self
            .conn()
            .query_row(
                "SELECT last_error IS NOT NULL FROM follows WHERE actor = ?1",
                params![actor.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(failed.unwrap_or(false))
    }

    /// Adds an event that just happened (ADR 0036 §1).
    pub fn add_event(&self, what: EventWhat) -> Result<()> {
        self.add_event_at(what, now_ms())
    }

    pub fn add_event_at(&self, what: EventWhat, now: i64) -> Result<()> {
        self.add_fetch_event_at(what, None, now)
    }

    /// Adds an event with who sent its bytes, for a fetch.
    pub(crate) fn add_fetch_event_at(
        &self,
        what: EventWhat,
        sources: Option<events::Sources>,
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        events::add(&tx, what, sources, now)?;
        tx.commit()?;
        Ok(())
    }

    /// The events after `since`, oldest first.
    pub fn events(&self, since: Option<u64>) -> Result<Vec<Event>> {
        self.events_at(since, now_ms())
    }

    pub fn events_at(&self, since: Option<u64>, now: i64) -> Result<Vec<Event>> {
        events::since(&self.conn(), since, now)
    }

    /// The media bytes sent to other nodes over the 30 days up to `today`.
    pub fn served_lately(&self, today: i64) -> Result<u64> {
        let bytes: i64 = self.conn().query_row(
            "SELECT COALESCE(SUM(bytes), 0) FROM served_days WHERE day > ?1 AND day <= ?2",
            params![today - 30, today],
            |row| row.get(0),
        )?;
        Ok(bytes as u64)
    }

    /// The database's own size, in bytes.
    pub fn size_bytes(&self) -> Result<u64> {
        let size: i64 = self.conn().query_row(
            "SELECT page_count * page_size FROM pragma_page_count, pragma_page_size",
            [],
            |row| row.get(0),
        )?;
        Ok(size as u64)
    }

    pub fn storage_summary(&self) -> Result<Vec<StorageInfo>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT class, COUNT(*), COALESCE(SUM(size), 0) FROM blobs GROUP BY class ORDER BY class",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(StorageInfo {
                class: row.get(0)?,
                blobs: row.get::<_, i64>(1)? as u64,
                bytes: row.get::<_, i64>(2)? as u64,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ---- hosts ----

    /// Records a host of a blob, keeping only the most recently seen few.
    /// Forgets `node` as a host of each of `blobs`.
    pub fn forget_hosts(&self, blobs: &[BlobHash], node: &EndpointId) -> Result<()> {
        let conn = self.conn();
        for blob in blobs {
            conn.execute(
                "DELETE FROM hosts WHERE blob = ?1 AND node = ?2",
                params![blob.to_string(), node.to_string()],
            )?;
        }
        Ok(())
    }

    pub fn add_host(&self, blob: &BlobHash, addr: &EndpointAddr) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO hosts (blob, node, node_addr, seen_ms) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(blob, node) DO UPDATE SET node_addr = excluded.node_addr, seen_ms = excluded.seen_ms",
            params![
                blob.to_string(),
                addr.id.to_string(),
                serde_json::to_string(addr)?,
                now_ms()
            ],
        )?;
        conn.execute(
            "DELETE FROM hosts WHERE blob = ?1 AND node NOT IN
             (SELECT node FROM hosts WHERE blob = ?1 ORDER BY seen_ms DESC LIMIT ?2)",
            params![blob.to_string(), MAX_HOSTS_PER_BLOB],
        )?;
        Ok(())
    }

    /// Every node known to host some blob.
    pub fn host_nodes(&self) -> Result<Vec<EndpointId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT DISTINCT node FROM hosts")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        rows.map(|r| Ok(r?.parse()?)).collect()
    }

    /// Known hosts of a blob, most recently seen first.
    pub fn hosts(&self, blob: &BlobHash) -> Result<Vec<EndpointAddr>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT node_addr FROM hosts WHERE blob = ?1 ORDER BY seen_ms DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![blob.to_string(), MAX_HOSTS_PER_BLOB], |row| {
            row.get::<_, String>(0)
        })?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }

    // ---- the follower swarm (doc 13) ----

    /// Whether `node` is noted as holding a copy of `blob`.
    pub fn in_swarm(&self, blob: &BlobHash, node: &EndpointId) -> Result<bool> {
        let found: Option<i64> = self
            .conn()
            .query_row(
                "SELECT 1 FROM swarm WHERE blob = ?1 AND node = ?2",
                params![blob.to_string(), node.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    /// Notes that a follower holds a copy of `blob`. Noting it again
    /// changes nothing. Only so many are kept for each blob: up to
    /// `MAX_TRUSTED_SWARM_PER_BLOB` trusted followers that share, those
    /// that have followed us longest (ADR 0013); then, of the others, those
    /// that still share first, half the followers that have followed us
    /// longest, so a crowd of new followers can't push them out, and half
    /// those noted last, so followers that got it later, with their uploads
    /// free, are named too. A new one is always kept, as the last noted.
    pub fn add_swarm_member(&self, blob: &BlobHash, node: &EndpointId) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO swarm (blob, node, seen_ms) VALUES (?1, ?2, ?3)
             ON CONFLICT(blob, node) DO NOTHING",
            params![blob.to_string(), node.to_string(), now_ms()],
        )?;
        conn.execute(
            "WITH members AS (
                 SELECT s.node, f.shares IS 1 AS sharing, f.since, s.seen_ms,
                     t.node IS NOT NULL AS trusted
                 FROM swarm s LEFT JOIN followers f ON f.node = s.node
                     LEFT JOIN trust t ON t.node = s.node AND t.state = 'allowed'
                 WHERE s.blob = ?1),
             trusted AS (
                 SELECT node FROM members WHERE trusted AND sharing
                 ORDER BY since, seen_ms LIMIT ?2),
             others AS (
                 SELECT * FROM members WHERE node NOT IN (SELECT node FROM trusted)),
             longest AS (
                 SELECT node FROM others ORDER BY sharing DESC, since, seen_ms
                 LIMIT (?3 - (SELECT COUNT(*) FROM trusted)) / 2),
             latest AS (
                 SELECT node FROM others WHERE node NOT IN (SELECT node FROM longest)
                 ORDER BY sharing DESC, seen_ms DESC
                 LIMIT ?3 - (SELECT COUNT(*) FROM trusted) - (SELECT COUNT(*) FROM longest))
             DELETE FROM swarm WHERE blob = ?1
                 AND node NOT IN (SELECT node FROM trusted)
                 AND node NOT IN (SELECT node FROM longest)
                 AND node NOT IN (SELECT node FROM latest)",
            params![
                blob.to_string(),
                MAX_TRUSTED_SWARM_PER_BLOB,
                MAX_SWARM_PER_BLOB
            ],
        )?;
        Ok(())
    }

    /// The followers, other than `except`, that hold a copy of `blob` and
    /// still say they share, in random order.
    pub fn swarm_members(&self, blob: &BlobHash, except: &EndpointId) -> Result<Vec<SwarmMember>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT f.node_addr, t.node IS NOT NULL, f.host, s.seen_ms
             FROM swarm s JOIN followers f ON f.node = s.node
                 LEFT JOIN trust t ON t.node = s.node AND t.state = 'allowed'
             WHERE s.blob = ?1 AND f.shares = 1 AND s.node != ?2
             ORDER BY RANDOM()",
        )?;
        let rows = stmt.query_map(params![blob.to_string(), except.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, bool>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })?;
        rows.map(|r| {
            let (addr, trusted, host, verified_ms) = r?;
            Ok(SwarmMember {
                addr: serde_json::from_str(&addr)?,
                trusted,
                host: host.map(|h| serde_json::from_str(&h)).transpose()?,
                verified_ms,
            })
        })
        .collect()
    }

    // ---- hosting resharers, for an author's node (ADR 0025) ----

    /// Notes a resharer whose copy of `host.post` passed its check, for each
    /// of `blobs`, the post's files. One noted before keeps its checks, and
    /// gets the endpoint and listing choice of its newest profile.
    pub fn note_resharer_host(&self, host: &ResharerHost, blobs: &[BlobHash]) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let media = serde_json::to_string(&host.media)?;
        for blob in blobs {
            tx.execute(
                "INSERT INTO resharer_hosts
                     (blob, node, post, actor, announce, media, discoverable, fails, checked_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(blob, node) DO UPDATE SET
                     actor = excluded.actor, announce = excluded.announce,
                     media = excluded.media, discoverable = excluded.discoverable",
                params![
                    blob.to_string(),
                    host.node.to_string(),
                    host.post.to_string(),
                    host.actor.to_string(),
                    host.announce.to_string(),
                    media,
                    host.discoverable as i64,
                    host.fails as i64,
                    host.checked_ms,
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Whether `node` is noted as a hosting resharer of `post`.
    pub fn is_resharer_host(&self, post: &ObjectId, node: &EndpointId) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT 1 FROM resharer_hosts WHERE post = ?1 AND node = ?2 LIMIT 1",
                params![post.to_string(), node.to_string()],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .is_some())
    }

    /// How many resharers are noted as hosting `post`.
    pub fn resharer_hosts_of(&self, post: &ObjectId) -> Result<usize> {
        let n: i64 = self.conn().query_row(
            "SELECT COUNT(DISTINCT node) FROM resharer_hosts WHERE post = ?1",
            params![post.to_string()],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }

    /// The resharers to name as hosts of `blob` to anyone: they may be
    /// listed, and fewer than `max_fails` checks in a row failed.
    pub fn named_resharers(&self, blob: &BlobHash, max_fails: u32) -> Result<Vec<ResharerHost>> {
        self.resharer_rows(
            "WHERE blob = ?1 AND discoverable = 1 AND fails < ?2",
            params![blob.to_string(), max_fails as i64],
        )
    }

    /// Hosting resharers last checked before `before_ms`, one row per post.
    pub fn resharer_rechecks_due(&self, before_ms: i64) -> Result<Vec<(ResharerHost, BlobHash)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT post, node, MIN(blob) FROM resharer_hosts
             WHERE checked_ms < ?1 GROUP BY post, node",
        )?;
        let due: Vec<(String, String, String)> = stmt
            .query_map(params![before_ms], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        drop(stmt);
        drop(conn);
        let mut out = Vec::new();
        for (post, node, blob) in due {
            let rows = self.resharer_rows(
                "WHERE post = ?1 AND node = ?2 AND blob = ?3",
                params![post, node, blob],
            )?;
            if let Some(row) = rows.into_iter().next() {
                out.push((row, blob.parse()?));
            }
        }
        Ok(out)
    }

    /// Notes how a recheck of `node`'s copy of `post` went.
    pub fn note_resharer_check(
        &self,
        post: &ObjectId,
        node: &EndpointId,
        passed: bool,
        now: i64,
    ) -> Result<()> {
        self.conn().execute(
            "UPDATE resharer_hosts SET checked_ms = ?3,
                 fails = CASE WHEN ?4 = 1 THEN 0 ELSE fails + 1 END
             WHERE post = ?1 AND node = ?2",
            params![post.to_string(), node.to_string(), now, passed as i64],
        )?;
        Ok(())
    }

    /// Forgets `node` as a hosting resharer of `post`, or with no node, every
    /// resharer of it.
    pub fn forget_resharer_hosts(&self, post: &ObjectId, node: Option<&EndpointId>) -> Result<()> {
        let conn = self.conn();
        match node {
            Some(node) => conn.execute(
                "DELETE FROM resharer_hosts WHERE post = ?1 AND node = ?2",
                params![post.to_string(), node.to_string()],
            )?,
            None => conn.execute(
                "DELETE FROM resharer_hosts WHERE post = ?1",
                params![post.to_string()],
            )?,
        };
        Ok(())
    }

    fn resharer_rows(
        &self,
        filter: &str,
        args: impl rusqlite::Params,
    ) -> Result<Vec<ResharerHost>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "SELECT node, post, actor, announce, media, discoverable, fails, checked_ms
             FROM resharer_hosts {filter} ORDER BY node"
        ))?;
        let rows = stmt.query_map(args, |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, i64>(7)?,
            ))
        })?;
        rows.map(|r| {
            let (node, post, actor, announce, media, discoverable, fails, checked_ms) = r?;
            Ok(ResharerHost {
                node: node.parse()?,
                post: post.parse()?,
                actor: actor.parse()?,
                announce: announce.parse()?,
                media: serde_json::from_str(&media)?,
                discoverable: discoverable != 0,
                fails: fails as u32,
                checked_ms,
            })
        })
        .collect()
    }

    /// How many blobs `node` is noted as holding a copy of.
    pub fn swarm_copies(&self, node: &EndpointId) -> Result<usize> {
        let n: i64 = self.conn().query_row(
            "SELECT COUNT(*) FROM swarm WHERE node = ?1",
            params![node.to_string()],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }

    // ---- trusted followers (ADR 0013) ----

    /// Records a request from `ask.node` to be a trusted follower, within
    /// the limits: one per node, a repeat replacing the note; none from a
    /// node allowed, or declined in the last `trust::DECLINED_IGNORED`; at
    /// most `per_hour` new ones an hour; and `trust::MAX_WAITING` waiting,
    /// the oldest going to make room. `ask.at_ms` is when it came. Returns
    /// whether it was kept.
    pub fn add_trust_request(&self, ask: &TrustRow, per_hour: usize) -> Result<bool> {
        let now = ask.at_ms;
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        forget_old_trust_requests(&tx, now)?;
        let node = ask.node.to_string();
        let state: Option<String> = tx
            .query_row(
                "SELECT state FROM trust WHERE node = ?1",
                params![node],
                |row| row.get(0),
            )
            .optional()?;
        let kept = match state.as_deref() {
            Some("waiting") => {
                tx.execute(
                    "UPDATE trust SET actor = ?2, name = ?3, note = ?4 WHERE node = ?1",
                    params![node, ask.actor.to_string(), ask.name, ask.note],
                )?;
                true
            }
            Some(_) => false,
            None => {
                let this_hour: i64 = tx.query_row(
                    "SELECT COUNT(*) FROM trust WHERE asked_ms >= ?1",
                    params![now - HOUR_MS],
                    |row| row.get(0),
                )?;
                let fits = (this_hour as usize) < per_hour;
                if fits {
                    tx.execute(
                        "DELETE FROM trust WHERE state = 'waiting' AND node NOT IN
                         (SELECT node FROM trust WHERE state = 'waiting'
                          ORDER BY asked_ms DESC LIMIT ?1)",
                        params![trust::MAX_WAITING as i64 - 1],
                    )?;
                    tx.execute(
                        "INSERT INTO trust (node, actor, name, note, state, asked_ms)
                         VALUES (?1, ?2, ?3, ?4, 'waiting', ?5)",
                        params![node, ask.actor.to_string(), ask.name, ask.note, now],
                    )?;
                }
                fits
            }
        };
        tx.commit()?;
        Ok(kept)
    }

    /// Requests to be a trusted follower still waiting, newest first.
    pub fn trust_requests(&self, now: i64) -> Result<Vec<TrustRow>> {
        let conn = self.conn();
        forget_old_trust_requests(&conn, now)?;
        trust_rows(
            &conn,
            "SELECT node, actor, name, note, asked_ms FROM trust
             WHERE state = 'waiting' ORDER BY asked_ms DESC",
        )
    }

    /// How many requests to be a trusted follower are waiting.
    pub fn trust_request_count(&self, now: i64) -> Result<usize> {
        let conn = self.conn();
        forget_old_trust_requests(&conn, now)?;
        let n: i64 = conn.query_row(
            "SELECT COUNT(*) FROM trust WHERE state = 'waiting'",
            [],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }

    /// What `node` said when it asked to be trusted, or was trusted, in any
    /// state: whose node it is, and the note.
    pub fn trust_row(&self, node: &EndpointId) -> Result<Option<TrustRow>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT node, actor, name, note, COALESCE(asked_ms, answered_ms, 0) FROM trust
             WHERE node = ?1",
        )?;
        let row = stmt
            .query_row(params![node.to_string()], |row| {
                Ok((
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            })
            .optional()?;
        row.map(|(actor, name, note, at_ms)| {
            Ok(TrustRow {
                node: *node,
                actor: actor.parse()?,
                name,
                note,
                at_ms,
            })
        })
        .transpose()
    }

    /// The nodes trusted, the most recently trusted first.
    pub fn trusted(&self) -> Result<Vec<TrustRow>> {
        trust_rows(
            &self.conn(),
            "SELECT node, actor, name, note, answered_ms FROM trust
             WHERE state = 'allowed' ORDER BY answered_ms DESC",
        )
    }

    /// Allows or declines the request waiting from `node`. False if none is.
    pub fn answer_trust(&self, node: &EndpointId, allow: bool, now: i64) -> Result<bool> {
        let state = if allow { "allowed" } else { "declined" };
        let n = self.conn().execute(
            "UPDATE trust SET state = ?2, answered_ms = ?3 WHERE node = ?1 AND state = 'waiting'",
            params![node.to_string(), state, now],
        )?;
        Ok(n > 0)
    }

    /// Trusts `nodes` as `actor`'s, whether or not they asked, or were declined.
    pub fn trust_nodes(
        &self,
        actor: &PublicKey,
        name: &str,
        nodes: &[EndpointId],
        now: i64,
    ) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        for node in nodes {
            tx.execute(
                "INSERT INTO trust (node, actor, name, note, state, answered_ms)
                 VALUES (?1, ?2, ?3, '', 'allowed', ?4)
                 ON CONFLICT(node) DO UPDATE SET actor = excluded.actor, name = excluded.name,
                     state = 'allowed', answered_ms = excluded.answered_ms",
                params![node.to_string(), actor.to_string(), name, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Takes trust back from `actor` on every node. Returns on how many.
    pub fn untrust(&self, actor: &PublicKey) -> Result<usize> {
        Ok(self.conn().execute(
            "DELETE FROM trust WHERE actor = ?1 AND state = 'allowed'",
            params![actor.to_string()],
        )?)
    }

    /// When `node` first followed us, if it does.
    pub fn follower_since(&self, node: &EndpointId) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT since FROM followers WHERE node = ?1",
                params![node.to_string()],
                |row| row.get(0),
            )
            .optional()?)
    }

    // ---- other nodes' endpoints (ADR 0014) ----

    /// Keeps a checked endpoint of another node, in place of what it had of
    /// that kind, unless what it had is dated later. Says whether it did.
    pub fn keep_endpoint(&self, bound: &BoundEndpoint) -> Result<bool> {
        let binding = &bound.binding;
        let (public, kind) = (binding.public.to_string(), kind_name(binding.kind));
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let later: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM endpoints WHERE public = ?1 AND kind = ?2 AND since_ms > ?3",
                params![public, kind, binding.since_ms as i64],
                |row| row.get(0),
            )
            .optional()?;
        if later.is_some() {
            return Ok(false);
        }
        tx.execute(
            "DELETE FROM endpoints WHERE public = ?1 AND kind = ?2",
            params![public, kind],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO endpoints (endpoint, public, kind, since_ms, bound)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                binding.endpoint.to_string(),
                public,
                kind,
                binding.since_ms as i64,
                serde_json::to_string(bound)?
            ],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// The node a direct endpoint serves for, if one of them told us.
    pub fn direct_endpoint_owner(&self, endpoint: &EndpointId) -> Result<Option<EndpointId>> {
        let public: Option<String> = self
            .conn()
            .query_row(
                "SELECT public FROM endpoints WHERE endpoint = ?1 AND kind = ?2",
                params![endpoint.to_string(), kind_name(EndpointKind::Direct)],
                |row| row.get(0),
            )
            .optional()?;
        Ok(public.map(|p| p.parse()).transpose()?)
    }

    /// The node any endpoint we know of serves for: what's measured of the
    /// endpoint, and what it may do, is that node's.
    pub fn endpoint_owner(&self, endpoint: &EndpointId) -> Result<Option<EndpointId>> {
        let public: Option<String> = self
            .conn()
            .query_row(
                "SELECT public FROM endpoints WHERE endpoint = ?1",
                params![endpoint.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(public.map(|p| p.parse()).transpose()?)
    }

    /// A node's endpoint of `kind`, and how to reach it, as it told us.
    pub fn endpoint_of(
        &self,
        public: &EndpointId,
        kind: EndpointKind,
    ) -> Result<Option<BoundEndpoint>> {
        let bound: Option<String> = self
            .conn()
            .query_row(
                "SELECT bound FROM endpoints WHERE public = ?1 AND kind = ?2",
                params![public.to_string(), kind_name(kind)],
                |row| row.get(0),
            )
            .optional()?;
        Ok(bound.map(|b| serde_json::from_str(&b)).transpose()?)
    }

    /// Forgets a node's endpoint of `kind`, once the node stops offering it.
    pub fn forget_endpoint(&self, public: &EndpointId, kind: EndpointKind) -> Result<()> {
        self.conn().execute(
            "DELETE FROM endpoints WHERE public = ?1 AND kind = ?2",
            params![public.to_string(), kind_name(kind)],
        )?;
        Ok(())
    }

    /// Every endpoint we know of, to find them again after a restart.
    pub fn endpoints(&self) -> Result<Vec<BoundEndpoint>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT bound FROM endpoints")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        rows.map(|bound| Ok(serde_json::from_str(&bound?)?))
            .collect()
    }

    // ---- nodes allowed a direct connection by the rule `approved` ----

    pub fn add_direct_contact(&self, node: &EndpointId) -> Result<()> {
        self.conn().execute(
            "INSERT OR IGNORE INTO direct_contacts (node, added_ms) VALUES (?1, ?2)",
            params![node.to_string(), now_ms()],
        )?;
        Ok(())
    }

    pub fn remove_direct_contact(&self, node: &EndpointId) -> Result<bool> {
        let n = self.conn().execute(
            "DELETE FROM direct_contacts WHERE node = ?1",
            params![node.to_string()],
        )?;
        Ok(n > 0)
    }

    pub fn is_direct_contact(&self, node: &EndpointId) -> Result<bool> {
        let found: Option<i64> = self
            .conn()
            .query_row(
                "SELECT 1 FROM direct_contacts WHERE node = ?1",
                params![node.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    /// Oldest first.
    pub fn direct_contacts(&self) -> Result<Vec<EndpointId>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT node FROM direct_contacts ORDER BY added_ms")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        rows.map(|node| Ok(node?.parse()?)).collect()
    }

    /// The direct endpoint a node told us of, to close connections with it.
    pub fn direct_endpoint_of(&self, public: &EndpointId) -> Result<Option<EndpointId>> {
        let endpoint: Option<String> = self
            .conn()
            .query_row(
                "SELECT endpoint FROM endpoints WHERE public = ?1 AND kind = ?2",
                params![public.to_string(), kind_name(EndpointKind::Direct)],
                |row| row.get(0),
            )
            .optional()?;
        Ok(endpoint.map(|e| e.parse()).transpose()?)
    }

    // ---- devices ----

    /// Records a paired device, or for one paired before, its name and the
    /// new pairing time. A device
    /// paired with the review code is marked as the reviewer's; pairing again
    /// with an ordinary code makes it the owner's.
    pub fn add_device(&self, node: &EndpointId, name: &str, review: bool) -> Result<()> {
        self.conn().execute(
            // A device pairing again, say after its app forgot the node, was
            // paired now: `osp pair` sees it by the time.
            "INSERT INTO devices (node, name, paired_ms, review) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(node) DO UPDATE SET name = excluded.name, review = excluded.review,
                 paired_ms = excluded.paired_ms",
            params![node.to_string(), name, now_ms(), review],
        )?;
        Ok(())
    }

    /// Makes `secret_hash` the review code, replacing any before it.
    pub fn set_review_pairing(
        &self,
        secret_hash: &blake3::Hash,
        expires_ms: i64,
        devices: u32,
    ) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM review_pairing", [])?;
        tx.execute(
            "INSERT INTO review_pairing (secret_hash, expires_ms, devices_left) VALUES (?1, ?2, ?3)",
            params![secret_hash.to_hex().as_str(), expires_ms, devices],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The review code, if one is still usable at `now_ms`: its secret's
    /// hash, when it expires and how many more devices it pairs. One that
    /// expired is forgotten.
    pub fn review_pairing(&self, now_ms: i64) -> Result<Option<(blake3::Hash, i64, u32)>> {
        let conn = self.conn();
        conn.execute(
            "DELETE FROM review_pairing WHERE expires_ms <= ?1 OR devices_left <= 0",
            params![now_ms],
        )?;
        let row = conn
            .query_row(
                "SELECT secret_hash, expires_ms, devices_left FROM review_pairing",
                [],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, u32>(2)?,
                    ))
                },
            )
            .optional()?;
        row.map(|(hash, expires, left)| Ok((blake3::Hash::from_hex(&hash)?, expires, left)))
            .transpose()
    }

    /// One more device paired with the review code; it's forgotten once it
    /// has paired as many as it was made for.
    pub fn use_review_pairing(&self, secret_hash: &blake3::Hash) -> Result<()> {
        let conn = self.conn();
        let hash = secret_hash.to_hex();
        conn.execute(
            "UPDATE review_pairing SET devices_left = devices_left - 1 WHERE secret_hash = ?1",
            params![hash.as_str()],
        )?;
        conn.execute("DELETE FROM review_pairing WHERE devices_left <= 0", [])?;
        Ok(())
    }

    /// Ends a review: forgets the review code, and returns whether there was
    /// one and the devices paired with it, for unpairing.
    pub fn end_review(&self) -> Result<(bool, Vec<EndpointId>)> {
        let conn = self.conn();
        let code = conn.execute("DELETE FROM review_pairing", [])? > 0;
        let mut stmt = conn.prepare("SELECT node FROM devices WHERE review = 1")?;
        let devices = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .map(|node| Ok(node?.parse()?))
            .collect::<Result<_>>()?;
        Ok((code, devices))
    }

    pub fn remove_device(&self, node: &EndpointId) -> Result<bool> {
        let n = self.conn().execute(
            "DELETE FROM devices WHERE node = ?1",
            params![node.to_string()],
        )?;
        Ok(n > 0)
    }

    /// Paired devices with their names, pairing times and whether the
    /// review code paired them, oldest first.
    pub fn devices(&self) -> Result<Vec<DeviceRow>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare("SELECT node, name, paired_ms, review FROM devices ORDER BY paired_ms")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, bool>(3)?,
            ))
        })?;
        rows.map(|r| {
            let (node, name, paired, review) = r?;
            Ok((node.parse()?, name, format_ms(paired), review))
        })
        .collect()
    }

    pub fn is_device(&self, node: &EndpointId) -> Result<bool> {
        let found: Option<i64> = self
            .conn()
            .query_row(
                "SELECT 1 FROM devices WHERE node = ?1",
                params![node.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    // ---- uploads from devices ----

    /// Records a new upload as receiving. False if the device already has
    /// one with this ID.
    pub fn add_upload(
        &self,
        device: &EndpointId,
        id: &UploadId,
        content: &str,
        files: &[Upload],
        communities: &[CommunityId],
        now: i64,
    ) -> Result<bool> {
        let communities = match communities {
            [] => None,
            some => Some(serde_json::to_string(some)?),
        };
        let n = self.conn().execute(
            "INSERT OR IGNORE INTO uploads
                 (device, id, content, files, state, updated_ms, communities)
             VALUES (?1, ?2, ?3, ?4, 'receiving', ?5, ?6)",
            params![
                device.to_string(),
                id.to_string(),
                content,
                serde_json::to_string(files)?,
                now,
                communities
            ],
        )?;
        Ok(n > 0)
    }

    pub fn upload(&self, device: &EndpointId, id: &UploadId) -> Result<Option<UploadRow>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT device, id, content, files, state, outcome, updated_ms, communities FROM uploads
             WHERE device = ?1 AND id = ?2",
        )?;
        stmt.query_row(params![device.to_string(), id.to_string()], upload_columns)
            .optional()?
            .map(parse_upload)
            .transpose()
    }

    /// Every upload, oldest change first.
    pub fn uploads(&self) -> Result<Vec<UploadRow>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT device, id, content, files, state, outcome, updated_ms, communities FROM uploads
             ORDER BY updated_ms, rowid",
        )?;
        let rows = stmt.query_map([], upload_columns)?;
        rows.map(|r| parse_upload(r?)).collect()
    }

    /// Changes an upload's state, and when it last changed. Once it's
    /// finished what the post says isn't kept here: the post has it, until
    /// its owner deletes that.
    pub fn set_upload_state(
        &self,
        device: &EndpointId,
        id: &UploadId,
        state: &UploadState,
        now: i64,
    ) -> Result<()> {
        set_upload_state(&self.conn(), device, id, state, now)
    }

    /// The owner discarded the upload `id` of `device`'s, which this node may
    /// never have heard of: what comes of it after this, as from a request
    /// that was overtaken on the way, is refused.
    pub fn discard_upload(&self, device: &EndpointId, id: &UploadId, now: i64) -> Result<()> {
        self.conn().execute(
            "INSERT INTO uploads (device, id, content, files, state, outcome, updated_ms)
             VALUES (?1, ?2, '', '[]', 'failed', ?3, ?4)
             ON CONFLICT (device, id) DO UPDATE SET
                 content = '', state = 'failed', outcome = excluded.outcome,
                 updated_ms = excluded.updated_ms",
            params![device.to_string(), id.to_string(), DISCARDED, now],
        )?;
        Ok(())
    }

    pub fn remove_upload(&self, device: &EndpointId, id: &UploadId) -> Result<bool> {
        let n = self.conn().execute(
            "DELETE FROM uploads WHERE device = ?1 AND id = ?2",
            params![device.to_string(), id.to_string()],
        )?;
        Ok(n > 0)
    }

    /// Forgets finished uploads that last changed before `before_ms`.
    pub fn forget_finished_uploads(&self, before_ms: i64) -> Result<usize> {
        Ok(self.conn().execute(
            "DELETE FROM uploads WHERE state IN ('posted', 'failed') AND updated_ms < ?1",
            params![before_ms],
        )?)
    }

    /// The nodes each stored profile lists, with the profile's identity and name.
    pub fn profile_nodes(&self) -> Result<Vec<(PublicKey, String, Vec<EndpointId>)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT name, signed FROM profiles")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (name, json) = row?;
            let obj: SignedObject =
                serde_json::from_str(&json).context("corrupt stored profile")?;
            if let Ok(Payload::Person(person)) = obj.verify() {
                found.push((person.actor, name, person.nodes));
            }
        }
        Ok(found)
    }

    // ---- peers (ADR 0011) ----

    /// Adds to what this node measured about a peer node, after fading what
    /// was there to `now`. `ours` says this node made the contact. Paired
    /// devices are the owner's own, not peers, and aren't recorded. A new
    /// row, or one joining the group of nodes this node contacted, makes
    /// room by dropping the row in its group with the oldest contact; rows
    /// with no contact for `peers::FORGET_AFTER` go too. Whether the row
    /// is new.
    pub fn update_peer(
        &self,
        node: &EndpointId,
        ours: bool,
        now: i64,
        update: impl FnOnce(&mut PeerCounts),
    ) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let id = node.to_string();
        let device: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM devices WHERE node = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        if device.is_some() {
            return Ok(false);
        }
        let known: Option<(bool, i64, String)> = tx
            .query_row(
                "SELECT ours, last_ms, counts FROM peers WHERE node = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let (was_ours, mut counts) = match known {
            Some((was_ours, last_ms, json)) => (
                Some(was_ours),
                peers::fade(serde_json::from_str(&json)?, now - last_ms),
            ),
            None => (None, PeerCounts::default()),
        };
        update(&mut counts);
        let ours = ours || was_ours == Some(true);
        if was_ours != Some(ours) {
            // New to this group.
            tx.execute(
                "DELETE FROM peers WHERE last_ms < ?1",
                params![now - peers::FORGET_AFTER.as_millis() as i64],
            )?;
            let in_group: i64 = tx.query_row(
                "SELECT COUNT(*) FROM peers WHERE ours = ?1",
                params![ours],
                |row| row.get(0),
            )?;
            if in_group >= peers::MAX_PER_GROUP as i64 {
                tx.execute(
                    "DELETE FROM peers WHERE node =
                     (SELECT node FROM peers WHERE ours = ?1 ORDER BY last_ms LIMIT 1)",
                    params![ours],
                )?;
            }
        }
        tx.execute(
            "INSERT INTO peers (node, ours, first_ms, last_ms, counts) VALUES (?1, ?2, ?3, ?3, ?4)
             ON CONFLICT(node) DO UPDATE SET
                 ours = excluded.ours, last_ms = excluded.last_ms, counts = excluded.counts",
            params![id, ours, now, serde_json::to_string(&counts)?],
        )?;
        tx.commit()?;
        Ok(was_ours.is_none())
    }

    /// What this node measured about each peer node, faded to `now`, most
    /// recent contact first. Forgets peers not in contact for `peers::FORGET_AFTER`.
    pub fn peers(&self, now: i64) -> Result<Vec<PeerRow>> {
        let conn = self.conn();
        conn.execute(
            "DELETE FROM peers WHERE last_ms < ?1",
            params![now - peers::FORGET_AFTER.as_millis() as i64],
        )?;
        let mut stmt = conn.prepare(
            "SELECT node, ours, first_ms, last_ms, counts FROM peers ORDER BY last_ms DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, bool>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?;
        rows.map(|r| {
            let (node, ours, first_ms, last_ms, json) = r?;
            Ok(PeerRow {
                node: node.parse()?,
                ours,
                first_ms,
                last_ms,
                counts: peers::fade(serde_json::from_str(&json)?, now - last_ms),
            })
        })
        .collect()
    }

    pub fn follower_count(&self) -> Result<usize> {
        let n: i64 = self
            .conn()
            .query_row("SELECT COUNT(*) FROM followers", [], |row| row.get(0))?;
        Ok(n as usize)
    }
}

/// Changes an upload's state (`Db::set_upload_state`), also as part of
/// something larger.
fn set_upload_state(
    conn: &Connection,
    device: &EndpointId,
    id: &UploadId,
    state: &UploadState,
    now: i64,
) -> Result<()> {
    let finished = state.is_finished();
    let (state, outcome) = state.to_columns();
    conn.execute(
        "UPDATE uploads SET state = ?3, outcome = ?4, updated_ms = ?5,
             content = CASE WHEN ?6 THEN '' ELSE content END
         WHERE device = ?1 AND id = ?2",
        params![
            device.to_string(),
            id.to_string(),
            state,
            outcome,
            now,
            finished
        ],
    )?;
    Ok(())
}

/// An `uploads` row as stored: device, id, content, files, state, outcome, updated_ms.
type UploadColumns = (
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    i64,
    Option<String>,
);

fn upload_columns(row: &rusqlite::Row<'_>) -> rusqlite::Result<UploadColumns> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
    ))
}

fn parse_upload(columns: UploadColumns) -> Result<UploadRow> {
    let (device, id, content, files, state, outcome, updated_ms, communities) = columns;
    Ok(UploadRow {
        device: device.parse()?,
        id: id.parse()?,
        content,
        files: serde_json::from_str(&files)?,
        state: UploadState::from_columns(&state, outcome)?,
        updated_ms,
        communities: match communities {
            Some(list) => serde_json::from_str(&list)?,
            None => Vec::new(),
        },
    })
}

/// Forgets requests to be a trusted follower waiting since before
/// `trust::WAITING_KEPT`, or from a node that no longer follows us, and
/// declines older than `trust::DECLINED_IGNORED`, so that node may ask again.
fn forget_old_trust_requests(conn: &Connection, now: i64) -> Result<()> {
    conn.execute(
        "DELETE FROM trust WHERE (state = 'waiting'
             AND (asked_ms < ?1 OR node NOT IN (SELECT node FROM followers)))
             OR (state = 'declined' AND answered_ms < ?2)",
        params![
            now - trust::WAITING_KEPT.as_millis() as i64,
            now - trust::DECLINED_IGNORED.as_millis() as i64
        ],
    )?;
    Ok(())
}

/// `trust` rows from `sql`, which selects node, actor, name, note and a time.
fn trust_rows(conn: &Connection, sql: &str) -> Result<Vec<TrustRow>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, i64>(4)?,
        ))
    })?;
    rows.map(|r| {
        let (node, actor, name, note, at_ms) = r?;
        Ok(TrustRow {
            node: node.parse()?,
            actor: actor.parse()?,
            name,
            note,
            at_ms,
        })
    })
    .collect()
}

/// Whether `person` is dated after the profile stored for them, or none is.
fn profile_is_newer(conn: &Connection, person: &Person) -> Result<bool> {
    let stored: Option<String> = conn
        .query_row(
            "SELECT signed FROM profiles WHERE actor = ?1",
            params![person.actor.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    let Some(stored) = stored else {
        return Ok(true);
    };
    let stored: SignedObject = serde_json::from_str(&stored).context("corrupt stored profile")?;
    Ok(match stored.verify() {
        Ok(known) => {
            osp_proto::parse_rfc3339_ms(&person.published)
                > osp_proto::parse_rfc3339_ms(known.published())
        }
        Err(_) => true,
    })
}

fn upsert_profile(conn: &Connection, person: &Person, obj: &SignedObject) -> Result<()> {
    let actor = person.actor.to_string();
    // Someone the owner blocked isn't kept, so no list shows them.
    if blocks::blocks_account(conn, &actor)? {
        return Ok(());
    }
    // Held for another reason now, not only for an opened post. Opening
    // one marks them again after this.
    opened::opened_person_is_kept(conn, &actor)?;
    let signed = serde_json::to_string(obj)?;
    let stored: Option<String> = conn
        .query_row(
            "SELECT signed FROM profiles WHERE actor = ?1",
            params![actor],
            |row| row.get(0),
        )
        .optional()?;
    if stored.as_ref() == Some(&signed) {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO profiles (actor, name, signed) VALUES (?1, ?2, ?3)
         ON CONFLICT(actor) DO UPDATE SET name = excluded.name, signed = excluded.signed",
        params![actor, person.name, signed],
    )?;
    profiles::record_icon(conn, person)?;
    index_for_search(conn, &actor, &profile_text(person), None)
}

/// Stores a signed object, and its words for a search. Returns false if it was
/// already here.
fn insert_object(
    conn: &Connection,
    obj: &SignedObject,
    payload: &Payload,
    received: i64,
    held_until: Option<i64>,
) -> Result<bool> {
    // Its author deleted it, or the post it reshares: an old copy stays out.
    if is_deleted(conn, &obj.id(), payload)? {
        return Ok(false);
    }
    // The owner blocked it, its author or a file it names (ADR 0042 §5).
    if blocks::blocks_object(conn, &obj.id(), payload)? {
        return Ok(false);
    }
    // Replies are kept apart (ADR 0028), never where a feed, an outbox, search
    // or a directory's lists would find them.
    ensure!(
        !matches!(payload, Payload::Note(note) if note.is_reply()),
        "a reply isn't stored as a post"
    );
    // The project's hide list holds it (ADR 0042 §6): kept aside, for a
    // retraction to bring back. After the check above, so a reply, which a
    // retraction couldn't put back here, is never kept aside.
    if hide::hides_object(conn, &obj.id(), payload)? {
        hide::keep_aside(conn, obj, payload, received)?;
        return Ok(false);
    }
    // Clamp author-claimed time so a future-dated post can't pin itself to the top.
    let published = osp_proto::parse_rfc3339_ms(payload.published())
        .unwrap_or(received)
        .min(received);
    let id = obj.id().to_string();
    let n = conn.execute(
        "INSERT OR IGNORE INTO objects
             (id, actor, kind, published_ms, received_ms, signed, feed_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id,
            payload.actor().to_string(),
            payload.kind(),
            published,
            received,
            serde_json::to_string(obj)?,
            held_until.unwrap_or(published)
        ],
    )?;
    if n > 0 {
        add_refs(conn, &id, payload)?;
        match payload {
            Payload::Note(note) => index_post(conn, &id, note, published)?,
            Payload::Announce(_) => evidence::record_reshare(conn, &id)?,
            _ => {}
        }
        // A reshare's refs marked its original's tags (ADR 0046 §3.2).
        tags::stamp_due(conn)?;
    }
    Ok(n > 0)
}

/// Takes the objects `gone` from objects, the outbox, the feed, search and
/// found posts, with replies to them, then each of `blobs` no post kept here
/// names any more, adding those to `files`: the caller lets them go from the
/// store. Used by a delete (ADR 0019) and a block (ADR 0042 §5).
fn drop_objects(
    tx: &Connection,
    gone: &[String],
    blobs: impl IntoIterator<Item = BlobHash>,
    files: &mut Vec<BlobHash>,
) -> Result<()> {
    for id in gone {
        tx.execute("DELETE FROM objects WHERE id = ?1", params![id])?;
        tx.execute("DELETE FROM outbox WHERE id = ?1", params![id])?;
        tx.execute("DELETE FROM found_posts WHERE id = ?1", params![id])?;
        tx.execute("DELETE FROM found_blobs WHERE post = ?1", params![id])?;
        tx.execute("DELETE FROM opened_posts WHERE id = ?1", params![id])?;
        tx.execute("DELETE FROM refetch WHERE id = ?1", params![id])?;
        remove_from_search(tx, id)?;
        replies::forget_replies_to(tx, id)?;
    }
    for blob in blobs {
        let blob_hex = blob.to_string();
        let named: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM refs WHERE ref = ?1 LIMIT 1",
                params![blob_hex],
                |row| row.get(0),
            )
            .optional()?;
        if named.is_some() || files.contains(&blob) {
            continue;
        }
        forget_blob(tx, &blob_hex)?;
        files.push(blob);
    }
    Ok(())
}

/// Whether the hide list holds `obj`, which a directory is about to give
/// out. One that doesn't verify is left to the reader to refuse.
fn hide_held_object(conn: &Connection, obj: &SignedObject) -> bool {
    obj.verify()
        .is_ok_and(|p| hide::hides_object(conn, &obj.id(), &p).unwrap_or(false))
}

/// The kinds `hash` is held under, strongest first.
fn held_kinds(conn: &Connection, hash: &str) -> Result<Vec<BlobClass>> {
    let mut stmt = conn.prepare_cached("SELECT DISTINCT kind FROM holds WHERE hash = ?1")?;
    let rows = stmt.query_map(params![hash], |row| row.get::<_, String>(0))?;
    let mut held = rows
        .map(|r| BlobClass::parse(&r?))
        .collect::<Result<Vec<_>>>()?;
    held.sort_by(|a, b| b.cmp(a));
    Ok(held)
}

/// Adds a hold to a blob already recorded. Being opened or fetched ahead
/// adds nothing to a blob kept for something else, and of cache and
/// prefetch, which share a quota, a blob keeps only the stronger.
fn add_hold(tx: &Connection, hash: &str, hold: BlobHold) -> Result<()> {
    if hold.class.is_evictable() {
        let held = held_kinds(tx, hash)?;
        if held.iter().any(|c| !c.is_evictable() || *c >= hold.class) {
            return Ok(());
        }
        tx.execute(
            "DELETE FROM holds WHERE hash = ?1 AND kind IN ('cache', 'prefetch')",
            params![hash],
        )?;
    }
    // A hold already there stays as it is, but for a file imported to post
    // once more, whose day starts again.
    tx.execute(
        "INSERT INTO holds (hash, kind, post, added_ms) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(hash, kind, post) DO UPDATE SET added_ms = excluded.added_ms
         WHERE holds.kind = 'to_post'",
        params![hash, hold.class.as_str(), hold.post_key(), now_ms()],
    )?;
    Ok(())
}

/// Sets a blob's class to its strongest hold, or forgets it when nothing
/// holds it any more. Returns whether it's still held.
fn refresh_class(tx: &Connection, hash: &str) -> Result<bool> {
    match held_kinds(tx, hash)?.first() {
        Some(strongest) => {
            tx.execute(
                "UPDATE blobs SET class = ?2 WHERE hash = ?1",
                params![hash, strongest.as_str()],
            )?;
            Ok(true)
        }
        None => {
            tx.execute("DELETE FROM blobs WHERE hash = ?1", params![hash])?;
            Ok(false)
        }
    }
}

/// Forgets a file: its record and holds, who hosts it, its swarm and
/// declared size.
fn forget_blob(tx: &Connection, blob_hex: &str) -> Result<()> {
    for table in ["blobs", "holds", "hosts", "swarm", "declared_sizes"] {
        let column = if matches!(table, "blobs" | "holds") {
            "hash"
        } else {
            "blob"
        };
        tx.execute(
            &format!("DELETE FROM {table} WHERE {column} = ?1"),
            params![blob_hex],
        )?;
    }
    Ok(())
}

/// Whether `id`'s author deleted it, or, for a reshare, the post it points at.
fn is_deleted(conn: &Connection, id: &ObjectId, payload: &Payload) -> Result<bool> {
    let tombstoned = |id: &ObjectId| -> Result<bool> {
        Ok(conn
            .query_row(
                "SELECT 1 FROM tombstones WHERE id = ?1",
                params![id.to_string()],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    };
    Ok(tombstoned(id)? || matches!(payload, Payload::Announce(a) if tombstoned(&a.object)?))
}

/// Notes what a stored object refers to: the files a post names, and the post
/// a reshare points at.
fn add_refs(conn: &Connection, id: &str, payload: &Payload) -> Result<()> {
    let refs: Vec<String> = match payload {
        Payload::Note(note) => note.blobs().map(|blob| blob.to_string()).collect(),
        Payload::Announce(a) => vec![a.object.to_string()],
        _ => Vec::new(),
    };
    for r in refs {
        conn.execute(
            "INSERT OR IGNORE INTO refs (ref, id) VALUES (?1, ?2)",
            params![r, id],
        )?;
    }
    Ok(())
}

/// Fills in `refs` from the posts and reshares stored before it existed.
fn backfill_refs(conn: &Connection) -> Result<()> {
    let mut stmt =
        conn.prepare("SELECT id, signed FROM objects WHERE kind IN ('Note', 'Announce')")?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (id, json) = row?;
        let obj: SignedObject = serde_json::from_str(&json).context("corrupt stored object")?;
        // Checked when it arrived; one that fails today's checks names nothing.
        if let Ok(payload) = obj.verify() {
            add_refs(conn, &id, &payload)?;
        }
    }
    Ok(())
}

/// A post that came from a directory is kept for another reason now, so it's
/// no longer capped or dropped with those. Only now does this node say what
/// media it includes: with no node to fetch it from, there's no use saying so
/// before, and these come and go.
fn found_post_is_kept(conn: &Connection, id: &str) -> Result<()> {
    opened::opened_post_is_kept(conn, id)?;
    let n = conn.execute("DELETE FROM found_posts WHERE id = ?1", params![id])?;
    conn.execute("DELETE FROM found_blobs WHERE post = ?1", params![id])?;
    if n > 0 {
        let signed: String = conn.query_row(
            "SELECT signed FROM objects WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )?;
        let obj: SignedObject = serde_json::from_str(&signed).context("corrupt stored object")?;
        if let Payload::Note(note) = obj.verify()? {
            declare_sizes(conn, &note, Some(&obj.id()))?;
        }
    }
    Ok(())
}

/// Removes a post that came from a directory and has no other reason to be here.
fn drop_found_post(conn: &Connection, id: &str) -> Result<()> {
    // A post a found reshare still points at stays, as that reshare's.
    let pointed_at: Option<String> = conn
        .query_row(
            "SELECT found_posts.actor FROM refs
             JOIN found_posts ON found_posts.id = refs.id
             WHERE refs.ref = ?1 AND refs.id != ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(owner) = pointed_at {
        conn.execute(
            "UPDATE found_posts SET actor = ?2 WHERE id = ?1",
            params![id, owner],
        )?;
        return Ok(());
    }
    let owner: Option<String> = conn
        .query_row(
            "SELECT actor FROM found_posts WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()?;
    // What a reshare points at, before its refs go with it.
    let reshared: Vec<String> = {
        let mut stmt = conn.prepare("SELECT ref FROM refs WHERE id = ?1")?;
        let rows = stmt.query_map(params![id], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    conn.execute("DELETE FROM found_posts WHERE id = ?1", params![id])?;
    conn.execute("DELETE FROM found_blobs WHERE post = ?1", params![id])?;
    conn.execute("DELETE FROM found_hosts WHERE via = ?1", params![id])?;
    conn.execute("DELETE FROM objects WHERE id = ?1", params![id])?;
    remove_from_search(conn, id)?;
    // The post a found reshare brought goes with it, unless something else
    // here holds it.
    for post in reshared {
        let same_owner: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM found_posts WHERE id = ?1 AND actor IS ?2",
                params![post, owner],
                |row| row.get(0),
            )
            .optional()?;
        if same_owner.is_some() {
            drop_found_post(conn, &post)?;
        }
    }
    Ok(())
}

/// Keeps a reshare a directory listed, and the post it points at, as found
/// under `actor`, the resharer's listing.
fn keep_found_reshare(conn: &Connection, r: &FoundReshare, actor: &str, now: i64) -> Result<()> {
    let (announce, note) = (r.announce.id().to_string(), r.post.id().to_string());
    for (obj, payload, id) in [
        (&r.post, &r.post_payload, &note),
        (&r.announce, &r.announce_payload, &announce),
    ] {
        if insert_object(conn, obj, payload, now, None)? {
            conn.execute(
                "INSERT INTO found_posts (id, actor) VALUES (?1, ?2)",
                params![id, actor],
            )?;
        }
    }
    let found: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM found_posts WHERE id = ?1",
            params![announce],
            |row| row.get(0),
        )
        .optional()?;
    if found.is_none() {
        return Ok(());
    }
    if let Payload::Note(post) = &r.post_payload {
        for (blob, size) in post.sized_blobs() {
            conn.execute(
                "INSERT OR IGNORE INTO found_blobs (blob, post, size, note)
                 VALUES (?1, ?2, ?3, ?4)",
                params![blob.to_string(), announce, size as i64, note],
            )?;
        }
    }
    match r.hosting {
        true => conn.execute(
            "INSERT OR REPLACE INTO found_hosts (via, note, actor) VALUES (?1, ?2, ?3)",
            params![announce, note, actor],
        )?,
        false => conn.execute("DELETE FROM found_hosts WHERE via = ?1", params![announce])?,
    };
    Ok(())
}

/// Removes everything a directory brought of someone. Their profile goes unless
/// something else here needs it: they're followed, or a reshare holds their post.
fn drop_found_person(conn: &Connection, actor: &PublicKey) -> Result<()> {
    let actor_text = actor.to_string();
    let ids: Vec<String> = {
        let mut stmt = conn.prepare("SELECT id FROM found_posts WHERE actor = ?1")?;
        let rows = stmt.query_map(params![actor_text], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for id in &ids {
        drop_found_post(conn, id)?;
    }
    conn.execute(
        "DELETE FROM found_people WHERE actor = ?1",
        params![actor_text],
    )?;
    let n = conn.execute(
        "DELETE FROM profiles WHERE actor = ?1
             AND NOT EXISTS (SELECT 1 FROM follows WHERE actor = ?1)
             AND NOT EXISTS (SELECT 1 FROM objects WHERE actor = ?1)",
        params![actor_text],
    )?;
    if n > 0 {
        profiles::forget_icon(conn, &actor_text)?;
        remove_from_search(conn, &actor_text)?;
    } else {
        opened::profile_only_for_opened(conn, &actor_text)?;
    }
    forget_key_if_unused(conn, actor)
}

fn person_listing_key(actor: &PublicKey) -> String {
    format!("person:{actor}")
}

fn machine_listing_key(machine: &EndpointId) -> String {
    format!("machine:{machine}")
}

/// Puts `item` in the lists under `key`, in place of what was there, with a new
/// number. An item that hasn't changed keeps its number.
fn put_listing(conn: &Connection, key: &str, item: &ListingItem) -> Result<()> {
    let item = serde_json::to_string(item)?;
    let stored: Option<String> = conn
        .query_row(
            "SELECT item FROM listing WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()?;
    if stored.as_ref() != Some(&item) {
        conn.execute(
            "INSERT OR REPLACE INTO listing (key, item) VALUES (?1, ?2)",
            params![key, item],
        )?;
    }
    Ok(())
}

fn drop_listed(conn: &Connection, actor: &PublicKey) -> Result<bool> {
    conn.execute(
        "DELETE FROM reshare_checks WHERE actor = ?1",
        params![actor.to_string()],
    )?;
    let n = conn.execute(
        "DELETE FROM listed WHERE actor = ?1",
        params![actor.to_string()],
    )?;
    if n > 0 {
        put_listing(
            conn,
            &person_listing_key(actor),
            &ListingItem::Gone { actor: *actor },
        )?;
        forget_key_if_unused(conn, actor)?;
    }
    Ok(n > 0)
}

fn forget_machine(conn: &Connection, machine: &str) -> Result<()> {
    conn.execute("DELETE FROM map WHERE machine = ?1", params![machine])?;
    conn.execute(
        "DELETE FROM listing WHERE key = ?1",
        params![format!("machine:{machine}")],
    )?;
    Ok(())
}

/// Forgets what's known of a stranger's keys, once nothing here needs it, so
/// strangers coming and going can't fill the table (`verify_received`).
fn forget_key_if_unused(conn: &Connection, actor: &PublicKey) -> Result<()> {
    conn.execute(
        "DELETE FROM identity_keys WHERE actor = ?1
             AND NOT EXISTS (SELECT 1 FROM listed WHERE actor = ?1)
             AND NOT EXISTS (SELECT 1 FROM found_people WHERE actor = ?1)
             AND NOT EXISTS (SELECT 1 FROM follows WHERE actor = ?1)
             AND NOT EXISTS (SELECT 1 FROM profiles WHERE actor = ?1)
             AND NOT EXISTS (SELECT 1 FROM objects WHERE actor = ?1)",
        params![actor.to_string()],
    )?;
    Ok(())
}

/// Runs the migrations this database hasn't had yet, each in one transaction.
/// How the `endpoints` table names a kind of endpoint.
fn kind_name(kind: EndpointKind) -> &'static str {
    match kind {
        EndpointKind::Media => "media",
        EndpointKind::Direct => "direct",
    }
}

/// Refuses a database that a newer build updated, before anything is
/// written to it: this build doesn't know its schema, and would run on it
/// as if it did.
fn refuse_newer(conn: &Connection) -> Result<()> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let known = MIGRATIONS.len() as i64;
    ensure!(
        version <= known,
        "a newer build of the node updated this database: its schema is version {version}, \
         and this build knows versions up to {known}. Run that build, or restore a copy of \
         the database made before it"
    );
    Ok(())
}

fn migrate(conn: &Connection) -> Result<()> {
    run_migrations(conn, MIGRATIONS, migration_step)
}

/// What migration `version` does once its SQL ran, in its transaction.
fn migration_step(tx: &rusqlite::Transaction<'_>, version: i64) -> Result<()> {
    // `declared_sizes` has had all its columns since 9, and every
    // database gets there in the same call.
    if version == 9 {
        backfill_declared_sizes(tx)?;
    }
    if version == 17 {
        backfill_refs(tx)?;
    }
    if version == 32 {
        profiles::backfill_icons(tx)?;
    }
    if version == 35 {
        backfill_declared_posts(tx)?;
    }
    if version == 72 {
        community_standing::backfill_recognitions(tx)?;
    }
    if MIGRATIONS.get(version as usize - 1) == Some(&community_asking::ASKING_STEP) {
        community_asking::backfill_sponsored(tx)?;
    }
    // Found by what it is, not by its number: a database without the tag
    // index gets it, built from the posts stored.
    if MIGRATIONS.get(version as usize - 1) == Some(&tags::TAG_INDEX_STEP) {
        tags::make_tag_index(tx)?;
    }
    Ok(())
}

/// Runs the migrations of `list` the database hasn't had, each with what
/// `after` does once its SQL ran, in one transaction with the version it
/// reaches: one that fails leaves the database as the one before left it.
fn run_migrations(
    conn: &Connection,
    list: &[&str],
    after: impl Fn(&rusqlite::Transaction<'_>, i64) -> Result<()>,
) -> Result<()> {
    let done: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    for (i, sql) in list.iter().enumerate().skip(done as usize) {
        let version = i as i64 + 1;
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        after(&tx, version)?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
    }
    Ok(())
}

/// Whether a key certified before `before_ms` signed `obj`. Never true of
/// an object the identity key signed itself: that key is never revoked.
fn signed_before(obj: &SignedObject, before_ms: i64) -> bool {
    let Some(cert) = obj.certificate() else {
        return false;
    };
    match cert.verify() {
        Ok(Payload::Key(key)) => {
            osp_proto::parse_rfc3339_ms(&key.published).is_some_and(|cert_ms| cert_ms < before_ms)
        }
        _ => false,
    }
}

/// Records the sizes a post declares for its media and thumbnails, and who
/// posted them. If two people post the same file, the first is kept.
/// Notes the sizes `note` declares for its blobs, and `post`, its ID, as
/// the first post to declare each: none before migration 35.
fn declare_sizes(conn: &Connection, note: &Note, post: Option<&ObjectId>) -> Result<()> {
    for (blob, size) in note.sized_blobs() {
        let (blob, size, author) = (blob.to_string(), size as i64, note.actor.to_string());
        match post {
            Some(post) => conn.execute(
                "INSERT INTO declared_sizes (blob, size, author, post) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(blob) DO UPDATE SET size = MAX(size, excluded.size),
                     author = COALESCE(author, excluded.author),
                     post = COALESCE(post, excluded.post)",
                params![blob, size, author, post.to_string()],
            )?,
            None => conn.execute(
                "INSERT INTO declared_sizes (blob, size, author) VALUES (?1, ?2, ?3)
                 ON CONFLICT(blob) DO UPDATE SET size = MAX(size, excluded.size),
                     author = COALESCE(author, excluded.author)",
                params![blob, size, author],
            )?,
        };
    }
    Ok(())
}

/// Names the first post stored that declares each blob, for the posts
/// stored before `declared_sizes` had them.
fn backfill_declared_posts(conn: &Connection) -> Result<()> {
    let mut stmt =
        conn.prepare("SELECT signed FROM objects WHERE kind = 'Note' ORDER BY received_ms")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    for json in rows {
        let obj: SignedObject = serde_json::from_str(&json?).context("corrupt stored object")?;
        if let Ok(Payload::Note(note)) = obj.verify() {
            for (blob, _) in note.sized_blobs() {
                conn.execute(
                    "UPDATE declared_sizes SET post = ?2 WHERE blob = ?1 AND post IS NULL",
                    params![blob.to_string(), obj.id().to_string()],
                )?;
            }
        }
    }
    Ok(())
}

/// A reshare that just arrived is an event (ADR 0036 §1) if it was made in
/// the last day, of a post this node holds: a follow or a restore that
/// brings old reshares isn't someone resharing now.
fn note_reshare(tx: &Connection, a: &Announce, now: i64) -> Result<()> {
    let day = (EVENT_HOURS * 60 * 60 * 1000) as i64;
    let recent = osp_proto::parse_rfc3339_ms(&a.published)
        .is_some_and(|at| at > now - day && at <= now + day);
    let held: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM objects WHERE id = ?1)",
        params![a.object.to_string()],
        |row| row.get(0),
    )?;
    if recent && held {
        let what = EventWhat::Reshared {
            from: a.actor,
            author: a.object_actor,
            post: a.object,
        };
        events::add(tx, what, None, now)?;
    }
    Ok(())
}

/// Fills in `declared_sizes` from the posts stored before it existed.
fn backfill_declared_sizes(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare("SELECT signed FROM objects WHERE kind = 'Note'")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    for json in rows {
        let obj: SignedObject = serde_json::from_str(&json?).context("corrupt stored object")?;
        // Checked when it arrived; one that fails today's checks gets no sizes.
        if let Ok(Payload::Note(note)) = obj.verify() {
            declare_sizes(conn, &note, None)?;
        }
    }
    Ok(())
}

/// The words of a profile that a search looks through.
fn profile_text(person: &Person) -> String {
    match &person.summary {
        Some(summary) => format!("{}\n{summary}", person.name),
        None => person.name.clone(),
    }
}

/// Puts `text` in the search index for one post or profile, in place of what
/// the index held for it. `published_ms` is a post's date, `None` for a
/// profile.
fn index_for_search(
    conn: &Connection,
    key: &str,
    text: &str,
    published_ms: Option<i64>,
) -> Result<()> {
    let id: i64 = conn.query_row(
        "INSERT INTO search_items (key, published_ms) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET published_ms = excluded.published_ms
         RETURNING id",
        params![key, published_ms],
        |row| row.get(0),
    )?;
    conn.execute(
        "INSERT OR REPLACE INTO search_text (rowid, text) VALUES (?1, ?2)",
        params![id, text],
    )?;
    Ok(())
}

/// Puts a post in the search index and its tags in the tag index (ADR
/// 0046 §3.1), so the two always hold the same posts.
fn index_post(conn: &Connection, id: &str, note: &Note, published_ms: i64) -> Result<()> {
    index_for_search(conn, id, &note.content, Some(published_ms))?;
    tags::index_tags(conn, id, note, published_ms)?;
    tags::stamp_due(conn)
}

/// Takes a post or profile out of the search index, and a post's tags out
/// of the tag index with it. Every way a post or reshare goes ends here, so
/// it also dates the tags their going marked (ADR 0046 §3.2).
fn remove_from_search(conn: &Connection, key: &str) -> Result<()> {
    tags::remove_tags(conn, key)?;
    tags::stamp_due(conn)?;
    let id: Option<i64> = conn
        .query_row(
            "DELETE FROM search_items WHERE key = ?1 RETURNING id",
            params![key],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = id {
        conn.execute("DELETE FROM search_text WHERE rowid = ?1", params![id])?;
    }
    Ok(())
}

/// Builds the search index if it's missing, from the posts and profiles
/// stored: on a database from before it, or one it was dropped from.
fn build_search_index(conn: &Connection) -> Result<()> {
    let built: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name = 'search_text')",
        [],
        |row| row.get(0),
    )?;
    if built {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(SEARCH_SCHEMA)?;
    let mut indexed = 0;
    {
        let mut stmt = tx.prepare(
            "SELECT signed, published_ms FROM objects
             WHERE kind = 'Note' AND id NOT IN (SELECT id FROM opened_posts)
             UNION ALL SELECT signed, NULL FROM profiles
             WHERE actor NOT IN (SELECT actor FROM opened_people)",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<i64>>(1)?))
        })?;
        for row in rows {
            let (json, published_ms) = row?;
            let obj: SignedObject = serde_json::from_str(&json).context("corrupt stored object")?;
            // Checked when it arrived; one that fails today's checks can't be
            // shown, so it isn't indexed.
            match obj.verify() {
                Ok(Payload::Note(note)) => {
                    index_for_search(&tx, &obj.id().to_string(), &note.content, published_ms)?;
                }
                Ok(Payload::Person(person)) => {
                    index_for_search(&tx, &person.actor.to_string(), &profile_text(&person), None)?;
                }
                _ => continue,
            }
            indexed += 1;
        }
    }
    tx.commit()?;
    if indexed > 0 {
        info!(indexed, "built the search index");
    }
    Ok(())
}

/// What a person typed, as an FTS5 query: every word has to start a word in
/// the text, so `table` finds "tables". FTS5 has a query syntax of its own,
/// so each word goes in quotes, which leaves `OR`, `NEAR(`, `text:` and `*`
/// plain words. `None` if nothing was typed.
fn search_query(words: &str) -> Option<String> {
    let words: Vec<String> = words
        .split_whitespace()
        .take(MAX_SEARCH_WORDS)
        // SQLite reads a NUL as the end of the query, leaving a quote open.
        .map(|word| word.replace(char::is_control, ""))
        .filter(|word| !word.is_empty())
        .map(|word| format!("\"{}\"*", word.replace('"', "\"\"")))
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

fn format_ms(ms: i64) -> String {
    let t = UNIX_EPOCH + std::time::Duration::from_millis(ms.max(0) as u64);
    humantime::format_rfc3339_seconds(t).to_string()
}

#[cfg(test)]
pub(crate) mod tests {
    use iroh::SecretKey;
    use osp_proto::{Attachment, EndpointBinding};

    use super::*;

    /// Likes and community records have stores of their own: an outbox or a
    /// feed, which read objects, never hold one (ADR 0038, ADR 0045).
    #[test]
    fn likes_and_community_records_arent_kept_among_objects() {
        use osp_proto::community::{CommunityDelete, CommunityId};

        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let alice = SecretKey::from_bytes(&[1; 32]);
        let target = ObjectId::from_bytes([3; 32]);
        let published = "2026-12-01T12:00:00.000Z".to_string();
        let like = Payload::Like(osp_proto::Like {
            actor: alice.public(),
            object: target,
            published: published.clone(),
        });
        let record = Payload::Community(osp_proto::CommunityRecord {
            actor: alice.public(),
            published,
            community: Some(CommunityId::from_bytes([7; 32])),
            body: osp_proto::CommunityBody::Delete(CommunityDelete::own(target)),
        });
        for payload in [like, record] {
            let obj = SignedObject::sign(&alice, &payload).unwrap();
            assert!(db.insert_object(&obj, &payload).is_err(), "{payload:?}");
            assert!(db.get_object(&obj.id()).unwrap().is_none());
        }
    }

    #[test]
    fn blob_class_only_moves_up() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let h = BlobHash::from_bytes([7; 32]);
        db.put_blob(&h, BlobClass::Cache, 10).unwrap();
        assert_eq!(db.blob_class(&h).unwrap(), Some(BlobClass::Cache));
        db.put_blob(&h, BlobClass::Prefetch, 10).unwrap();
        assert_eq!(db.blob_class(&h).unwrap(), Some(BlobClass::Prefetch));
        db.put_blob(&h, BlobClass::Cache, 10).unwrap();
        assert_eq!(db.blob_class(&h).unwrap(), Some(BlobClass::Prefetch));
        db.put_blob(&h, BlobClass::Replica, 10).unwrap();
        assert_eq!(db.blob_class(&h).unwrap(), Some(BlobClass::Replica));
        db.put_blob(&h, BlobClass::Prefetch, 10).unwrap();
        assert_eq!(db.blob_class(&h).unwrap(), Some(BlobClass::Replica));
    }

    /// Jimmy watched Kim's video, shared it with hosting, and helps
    /// distribute it: three holds on one file (ADR 0026). Each goes on its
    /// own, and the bytes go only with the last.
    #[test]
    fn a_file_held_for_several_reasons_stays_until_the_last_goes() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let h = BlobHash::from_bytes([7; 32]);
        let post = ObjectId::from_bytes([8; 32]);
        db.put_blob(&h, BlobClass::Cache, 10).unwrap();
        db.put_blob(&h, BlobHold::replica(post), 10).unwrap();
        db.put_blob(&h, BlobHold::distribute(post), 10).unwrap();
        assert_eq!(
            db.holds(&h).unwrap(),
            Some((
                vec![BlobClass::Replica, BlobClass::Distribute, BlobClass::Cache],
                10
            ))
        );

        assert!(!db.drop_hold(&h, BlobHold::distribute(post)).unwrap());
        assert_eq!(db.blob_class(&h).unwrap(), Some(BlobClass::Replica));
        // Deleting the reshare leaves the cache's hold, which was there.
        db.stop_hosting(&post, &[h], &[]).unwrap();
        assert_eq!(db.holds(&h).unwrap(), Some((vec![BlobClass::Cache], 10)));
        assert!(db.drop_hold(&h, BlobClass::Cache).unwrap());
        assert_eq!(db.blob(&h).unwrap(), None);
        assert_eq!(db.holds(&h).unwrap(), None);
    }

    /// Each quota counts its own holds, so withdrawing one commitment never
    /// pushes another over its quota (ADR 0026, the maintainer's decision of
    /// 2026-11-29: the cache counts a hosted file it holds too).
    #[test]
    fn withdrawing_one_hold_never_pushes_another_over_its_quota() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let [watched, distributed] = [1u8, 2].map(|b| BlobHash::from_bytes([b; 32]));
        let post = ObjectId::from_bytes([8; 32]);
        db.put_blob(&watched, BlobClass::Cache, 100).unwrap();
        db.put_blob(&watched, BlobHold::replica(post), 100).unwrap();
        db.put_blob(&distributed, BlobHold::replica(post), 50)
            .unwrap();
        db.put_blob(&distributed, BlobHold::distribute(post), 50)
            .unwrap();
        assert_eq!(db.evictable_bytes().unwrap(), 100);
        assert_eq!(db.class_bytes(BlobClass::Replica).unwrap(), 150);
        assert_eq!(db.class_bytes(BlobClass::Distribute).unwrap(), 50);

        db.stop_hosting(&post, &[watched, distributed], &[])
            .unwrap();
        assert_eq!(db.class_bytes(BlobClass::Replica).unwrap(), 0);
        // The cache counted the watched file already, and gains nothing
        // from the one still held for distribution.
        assert_eq!(db.evictable_bytes().unwrap(), 100);
        assert_eq!(db.class_bytes(BlobClass::Distribute).unwrap(), 50);
        assert_eq!(
            db.blob_class(&distributed).unwrap(),
            Some(BlobClass::Distribute)
        );
    }

    /// Files kept before holds each get the one they had, a replica for the
    /// post this node reshared; deleting that reshare then frees it.
    #[test]
    fn files_kept_before_holds_move_over() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let [own, hosted] = [1u8, 2].map(|b| BlobHash::from_bytes([b; 32]));
        let post = ObjectId::from_bytes([8; 32]);
        {
            let db = Db::open(&path).unwrap();
            db.put_blob(&own, BlobClass::Own, 10).unwrap();
            db.put_blob(&hosted, BlobClass::Replica, 20).unwrap();
            db.note_shared(&hosted, &post).unwrap();
            // Back to just before the holds migration, dropping it and
            // every table added after it.
            let holds = MIGRATIONS
                .iter()
                .position(|m| m.contains("CREATE TABLE holds"))
                .unwrap();
            let mut later = String::new();
            for what in ["TABLE", "TRIGGER"] {
                let create = format!("CREATE {what} ");
                for rest in MIGRATIONS[holds..]
                    .iter()
                    .flat_map(|m| m.split(create.as_str()).skip(1))
                {
                    let name = rest.split_whitespace().next().unwrap();
                    later.push_str(&format!("DROP {what} IF EXISTS {name}; "));
                }
            }
            // Columns later migrations added to tables from before: dropped
            // too, unless their table already went.
            for rest in MIGRATIONS[holds..]
                .iter()
                .flat_map(|m| m.split("ALTER TABLE ").skip(1))
            {
                let mut words = rest.split_whitespace();
                let (table, add, column, name) =
                    (words.next(), words.next(), words.next(), words.next());
                if let (Some(table), Some("ADD"), Some("COLUMN"), Some(name)) =
                    (table, add, column, name)
                    && !later.contains(&format!("DROP TABLE IF EXISTS {table};"))
                {
                    later.push_str(&format!("ALTER TABLE {table} DROP COLUMN {name}; "));
                }
            }
            db.conn()
                .execute_batch(&format!(
                    "DROP TABLE community_founding; DROP TABLE community_members;
                     DROP TABLE community_live; DROP TABLE community_media;
                     {later}PRAGMA user_version = {holds};"
                ))
                .unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.holds(&own).unwrap(), Some((vec![BlobClass::Own], 10)));
        assert_eq!(
            db.holds(&hosted).unwrap(),
            Some((vec![BlobClass::Replica], 20))
        );
        assert!(db.drop_hold(&hosted, BlobHold::replica(post)).unwrap());
        assert_eq!(db.blob(&hosted).unwrap(), None);
    }

    /// A file kept for something else takes no cache room for being opened
    /// as well, and the cache letting go of one it shares keeps the file.
    #[test]
    fn the_cache_lets_go_of_its_hold_only() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let [hosted, watched] = [1u8, 2].map(|b| BlobHash::from_bytes([b; 32]));
        let post = ObjectId::from_bytes([8; 32]);
        db.put_blob(&hosted, BlobHold::replica(post), 100).unwrap();
        db.put_blob(&hosted, BlobClass::Cache, 100).unwrap();
        assert_eq!(db.evictable_bytes().unwrap(), 0);

        db.put_blob(&watched, BlobClass::Cache, 100).unwrap();
        db.put_blob(&watched, BlobHold::replica(post), 100).unwrap();
        assert_eq!(db.evictable_bytes().unwrap(), 100);
        // Room is made, but the file stays: the reshare holds it.
        assert_eq!(db.evict_cache(1).unwrap(), vec![]);
        assert_eq!(db.evictable_bytes().unwrap(), 0);
        assert_eq!(
            db.holds(&watched).unwrap(),
            Some((vec![BlobClass::Replica], 100))
        );
    }

    #[test]
    fn the_swarm_lists_followers_that_share_in_random_order_and_is_capped() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let blob = BlobHash::from_bytes([5; 32]);
        let sharing: Vec<EndpointAddr> = (0..3).map(|_| some_addr()).collect();
        for addr in &sharing {
            db.add_follower(addr, true).unwrap();
            db.add_swarm_member(&blob, &addr.id).unwrap();
        }
        // One that doesn't share, and one that isn't a follower any more.
        let quiet = some_addr();
        db.add_follower(&quiet, false).unwrap();
        let gone = some_addr();
        for node in [quiet.id, gone.id] {
            db.add_swarm_member(&blob, &node).unwrap();
        }
        assert!(db.follower_shares(&sharing[0].id).unwrap());
        assert!(!db.follower_shares(&quiet.id).unwrap());
        assert!(!db.follower_shares(&gone.id).unwrap());

        let members = |except: &EndpointId| -> Vec<EndpointId> {
            let members = db.swarm_members(&blob, except).unwrap();
            members.into_iter().map(|m| m.addr.id).collect()
        };
        let listed = members(&sharing[0].id);
        assert_eq!(listed.len(), 2, "{listed:?}");
        assert!(listed.contains(&sharing[1].id) && listed.contains(&sharing[2].id));
        assert_eq!(members(&quiet.id).len(), 3);
        let other = BlobHash::from_bytes([6; 32]);
        assert!(db.swarm_members(&other, &quiet.id).unwrap().is_empty());
        // Not always in the same order, so the same ones aren't always named.
        let first = members(&quiet.id)[0];
        assert!((0..50).any(|_| members(&quiet.id)[0] != first));

        for _ in 0..MAX_SWARM_PER_BLOB + 5 {
            let addr = some_addr();
            db.add_follower(&addr, true).unwrap();
            db.add_swarm_member(&blob, &addr.id).unwrap();
        }
        let kept: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM swarm", [], |row| row.get(0))
            .unwrap();
        assert_eq!(kept, MAX_SWARM_PER_BLOB);
    }

    #[test]
    fn a_full_swarm_keeps_the_longest_followers_and_those_noted_last() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let blob = BlobHash::from_bytes([5; 32]);
        // A follower that shares, following us since `day`.
        let follower = |day: i64| {
            let addr = some_addr();
            db.add_follower(&addr, true).unwrap();
            let since = params![addr.id.to_string(), day * DAY_MS];
            let sql = "UPDATE followers SET since = ?2 WHERE node = ?1";
            db.conn().execute(sql, since).unwrap();
            addr
        };
        // Notes a follower now, then dates it `order`, so those noted
        // later are noted after it. Says whether it was kept.
        let add = |addr: &EndpointAddr, order: i64| {
            db.add_swarm_member(&blob, &addr.id).unwrap();
            let sql = "UPDATE swarm SET seen_ms = ?2 WHERE node = ?1";
            let seen = params![addr.id.to_string(), order];
            db.conn().execute(sql, seen).unwrap();
            db.in_swarm(&blob, &addr.id).unwrap()
        };
        let kept = |addrs: &[EndpointAddr]| -> Vec<bool> {
            addrs
                .iter()
                .map(|a| db.in_swarm(&blob, &a.id).unwrap())
                .collect()
        };
        let count = || -> i64 {
            let sql = "SELECT COUNT(*) FROM swarm WHERE blob = ?1";
            let key = params![blob.to_string()];
            db.conn().query_row(sql, key, |row| row.get(0)).unwrap()
        };
        // Full, noted in the order they followed.
        let members: Vec<EndpointAddr> = (1..=MAX_SWARM_PER_BLOB).map(follower).collect();
        for (i, member) in members.iter().enumerate() {
            assert!(add(member, i as i64 + 1));
        }

        // A follower following for less time than all of them is kept, as
        // the last noted, in place of the one noted longest ago of the
        // half kept for that.
        let half = (MAX_SWARM_PER_BLOB / 2) as usize;
        let late = follower(MAX_SWARM_PER_BLOB + 1);
        assert!(add(&late, 1_000));
        assert_eq!(kept(&members[half..half + 1]), [false]);
        // One following for longer than all of them takes a place among
        // those that have followed longest; the newest of those moves to
        // the other half, in place of the one noted longest ago there.
        let early = follower(0);
        assert!(add(&early, 1_001));
        assert_eq!(kept(&members[half - 1..half]), [false]);
        assert_eq!(count(), MAX_SWARM_PER_BLOB);

        // A crowd of new followers takes only the half noted last.
        let crowd: Vec<EndpointAddr> = (0..60).map(|d| follower(1_000 + d)).collect();
        for (i, newcomer) in crowd.iter().enumerate() {
            assert!(add(newcomer, 2_000 + i as i64));
        }
        assert!(db.in_swarm(&blob, &early.id).unwrap());
        assert!(kept(&members[..half - 1]).iter().all(|&k| k));
        assert!(kept(&crowd[..10]).iter().all(|&k| !k));
        assert!(kept(&crowd[10..]).iter().all(|&k| k));
        assert_eq!(count(), MAX_SWARM_PER_BLOB);

        // A member that stopped sharing gives up its place to anyone, in
        // either half.
        db.add_follower(&members[0], false).unwrap();
        assert!(add(&follower(2_000), 3_000));
        assert!(!db.in_swarm(&blob, &members[0].id).unwrap());
        db.add_follower(&crowd[59], false).unwrap();
        assert!(add(&follower(2_001), 3_001));
        assert_eq!(kept(&crowd[58..]), [true, false]);
        assert_eq!(count(), MAX_SWARM_PER_BLOB);

        // Noted again, a member keeps the time it was first noted.
        let seen = |node: &EndpointId| -> i64 {
            let sql = "SELECT seen_ms FROM swarm WHERE blob = ?1 AND node = ?2";
            let keys = params![blob.to_string(), node.to_string()];
            db.conn().query_row(sql, keys, |row| row.get(0)).unwrap()
        };
        let sql = "UPDATE swarm SET seen_ms = 1 WHERE node = ?1";
        db.conn()
            .execute(sql, params![early.id.to_string()])
            .unwrap();
        db.add_swarm_member(&blob, &early.id).unwrap();
        assert_eq!(seen(&early.id), 1);
    }

    #[test]
    fn a_full_swarm_keeps_up_to_a_quarter_for_trusted_followers() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let blob = BlobHash::from_bytes([5; 32]);
        // A follower that shares, following us since `day`, noted as
        // holding a copy at `order`, and trusted or not.
        let member = |day: i64, order: i64, trusted: bool| {
            let addr = some_addr();
            db.add_follower(&addr, true).unwrap();
            let sql = "UPDATE followers SET since = ?2 WHERE node = ?1";
            let since = params![addr.id.to_string(), day * DAY_MS];
            db.conn().execute(sql, since).unwrap();
            if trusted {
                let actor = iroh::SecretKey::generate().public();
                db.trust_nodes(&actor, "a friend", &[addr.id], 0).unwrap();
            }
            db.add_swarm_member(&blob, &addr.id).unwrap();
            let sql = "UPDATE swarm SET seen_ms = ?2 WHERE node = ?1";
            let seen = params![addr.id.to_string(), order];
            db.conn().execute(sql, seen).unwrap();
            addr
        };
        let kept = |addrs: &[EndpointAddr]| -> usize {
            addrs
                .iter()
                .filter(|a| db.in_swarm(&blob, &a.id).unwrap())
                .count()
        };
        let members: Vec<EndpointAddr> = (1..=MAX_SWARM_PER_BLOB)
            .map(|day| member(day, day, false))
            .collect();
        // Trusted followers that followed later than all of them, and then
        // a crowd of new followers.
        let trusted: Vec<EndpointAddr> =
            (0..30).map(|i| member(200 + i, 1_000 + i, true)).collect();
        let crowd: Vec<EndpointAddr> = (0..60).map(|i| member(300 + i, 2_000 + i, false)).collect();

        // A quarter for the trusted followers that have followed longest;
        // of the rest, half for followers that have followed longest, and
        // half for the crowd, noted last. Trusted ones past the quarter
        // took their chances there, and the crowd came later.
        let longest = (MAX_SWARM_PER_BLOB - MAX_TRUSTED_SWARM_PER_BLOB) as usize / 2;
        let quarter = MAX_TRUSTED_SWARM_PER_BLOB as usize;
        assert_eq!(kept(&trusted[..quarter]), quarter);
        assert_eq!(kept(&trusted[quarter..]), 0);
        assert_eq!(kept(&members[..longest]), longest);
        assert_eq!(kept(&members[longest..]), 0);
        assert_eq!(
            kept(&crowd),
            MAX_SWARM_PER_BLOB as usize - quarter - longest
        );
        let in_swarm = db.swarm_members(&blob, &crowd[0].id).unwrap();
        assert_eq!(in_swarm.iter().filter(|m| m.trusted).count(), quarter);
    }

    #[test]
    fn requests_to_be_trusted_are_limited() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let follower = || {
            let addr = some_addr();
            db.add_follower(&addr, true).unwrap();
            addr.id
        };
        let ask = |node: EndpointId, note: &str, at_ms: i64| {
            let row = TrustRow {
                node,
                actor: iroh::SecretKey::generate().public(),
                name: "Sam".to_string(),
                note: note.to_string(),
                at_ms,
            };
            db.add_trust_request(&row, trust::MAX_NEW_REQUESTS_PER_HOUR)
                .unwrap()
        };
        let waiting = |now: i64| -> Vec<EndpointId> {
            db.trust_requests(now)
                .unwrap()
                .iter()
                .map(|r| r.node)
                .collect()
        };
        let start = 100 * DAY_MS;

        // One per node: asking again replaces the note, and keeps its place.
        let sam = follower();
        assert!(ask(sam, "hi", start));
        assert!(ask(sam, "Sam, from the climbing club", start + 1));
        let requests = db.trust_requests(start + 1).unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].note, "Sam, from the climbing club");
        assert_eq!(requests[0].at_ms, start);

        // Ten new ones an hour; a repeat isn't new.
        for i in 1..10 {
            assert!(ask(follower(), "", start + i));
        }
        assert!(!ask(follower(), "", start + 10));
        assert!(ask(sam, "again", start + 11));
        assert_eq!(db.trust_request_count(start + 11).unwrap(), 10);

        // Fifty waiting: the oldest go, and the newest come first.
        let mut last = sam;
        for hour in 1..=5 {
            for i in 0..9 {
                last = follower();
                assert!(ask(last, "", start + hour * HOUR_MS + 10 + i));
            }
        }
        let now = start + 6 * HOUR_MS;
        assert_eq!(db.trust_request_count(now).unwrap(), trust::MAX_WAITING);
        assert!(!waiting(now).contains(&sam));
        assert_eq!(waiting(now)[0], last);

        // Declined, a node's requests are dropped for 30 days.
        let carol = waiting(now)[1];
        assert!(db.answer_trust(&carol, false, now).unwrap());
        assert!(!db.answer_trust(&carol, true, now).unwrap());
        let later = now + 6 * HOUR_MS;
        assert!(!ask(carol, "please", later));
        assert!(!waiting(later).contains(&carol));
        // Allowed, its requests change nothing.
        let dave = waiting(later)[0];
        assert!(db.answer_trust(&dave, true, later).unwrap());
        assert!(!ask(dave, "me again", later));
        assert_eq!(db.trusted().unwrap()[0].node, dave);
        assert!(!waiting(later).contains(&dave));

        // A request waiting 30 days goes; a node declined then may ask again.
        let month = later + trust::WAITING_KEPT.as_millis() as i64;
        assert!(waiting(month).is_empty());
        assert!(ask(carol, "please", month));
        assert_eq!(waiting(month), [carol]);
        // So does one from a node that no longer follows us, forgotten as silent.
        db.drop_silent_followers(i64::MAX).unwrap();
        assert!(waiting(month).is_empty());
    }

    fn some_addr() -> EndpointAddr {
        EndpointAddr::new(iroh::SecretKey::generate().public())
    }

    const DAY_MS: i64 = 24 * 60 * 60 * 1000;

    /// Adds `n` peers to one group, the first with the oldest contact.
    fn add_peers(db: &Db, ours: bool, n: usize, from_ms: i64) -> Vec<EndpointId> {
        let conn = db.conn();
        let tx = conn.unchecked_transaction().unwrap();
        let mut nodes = Vec::new();
        for i in 0..n {
            let node = some_addr().id;
            tx.execute(
                "INSERT INTO peers (node, ours, first_ms, last_ms, counts) VALUES (?1, ?2, ?3, ?3, '{}')",
                params![node.to_string(), ours, from_ms + i as i64],
            )
            .unwrap();
            nodes.push(node);
        }
        tx.commit().unwrap();
        nodes
    }

    fn peer(db: &Db, node: &EndpointId, now: i64) -> Option<PeerRow> {
        db.peers(now).unwrap().into_iter().find(|p| p.node == *node)
    }

    fn count(c: &mut PeerCounts) {
        c.requests += 1.0;
    }

    #[test]
    fn peers_are_kept_in_two_groups_of_limited_size() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let now = now_ms();
        let max = peers::MAX_PER_GROUP;
        let ours = add_peers(&db, true, max, now - 1000 * max as i64);
        let theirs = add_peers(&db, false, max, now - 2000 * max as i64);

        // A new node this node contacted takes the place of the one in its
        // group with the oldest contact, however old the other group's are.
        let new = some_addr().id;
        db.update_peer(&new, true, now, count).unwrap();
        let rows = db.peers(now).unwrap();
        assert_eq!(rows.iter().filter(|p| p.ours).count(), max);
        assert_eq!(rows.iter().filter(|p| !p.ours).count(), max);
        assert!(peer(&db, &ours[0], now).is_none());
        assert!(peer(&db, &ours[1], now).is_some());
        assert!(peer(&db, &theirs[0], now).is_some());

        // A stranger the node then contacts moves into that group, and
        // makes room there too.
        db.update_peer(&theirs[5], true, now, count).unwrap();
        assert!(peer(&db, &theirs[5], now).unwrap().ours);
        assert!(peer(&db, &ours[1], now).is_none());
        let rows = db.peers(now).unwrap();
        assert_eq!(rows.iter().filter(|p| p.ours).count(), max);
        assert_eq!(rows.iter().filter(|p| !p.ours).count(), max - 1);

        // A node contacting us later doesn't leave that group, and a known
        // node doesn't push anyone out.
        db.update_peer(&theirs[5], false, now, count).unwrap();
        assert!(peer(&db, &theirs[5], now).unwrap().ours);
        assert!(peer(&db, &ours[2], now).is_some());

        // A new stranger fills the free place without pushing anyone out,
        // and the next one pushes out the stranger with the oldest contact.
        db.update_peer(&some_addr().id, false, now, count).unwrap();
        assert!(peer(&db, &theirs[0], now).is_some());
        db.update_peer(&some_addr().id, false, now, count).unwrap();
        assert!(peer(&db, &theirs[0], now).is_none());
        assert!(peer(&db, &ours[2], now).is_some());
    }

    #[test]
    fn a_nodes_later_endpoint_replaces_the_earlier_one() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let public = SecretKey::generate();
        let bound = |endpoint: &SecretKey, kind, since_ms| BoundEndpoint {
            binding: EndpointBinding::new(&public, endpoint, kind, since_ms),
            addr: EndpointAddr::new(endpoint.public()),
        };
        let (first, second) = (SecretKey::generate(), SecretKey::generate());

        assert!(
            db.keep_endpoint(&bound(&first, EndpointKind::Direct, 100))
                .unwrap()
        );
        let owner = db.direct_endpoint_owner(&first.public()).unwrap();
        assert_eq!(owner, Some(public.public()));
        assert_eq!(
            db.direct_endpoint_of(&public.public()).unwrap(),
            Some(first.public())
        );

        // An older one, resent, changes nothing.
        assert!(
            !db.keep_endpoint(&bound(&second, EndpointKind::Direct, 99))
                .unwrap()
        );
        assert_eq!(db.direct_endpoint_owner(&second.public()).unwrap(), None);

        // A later one takes its place, so the old one is let in no more.
        assert!(
            db.keep_endpoint(&bound(&second, EndpointKind::Direct, 101))
                .unwrap()
        );
        assert_eq!(db.direct_endpoint_owner(&first.public()).unwrap(), None);
        assert_eq!(
            db.direct_endpoint_of(&public.public()).unwrap(),
            Some(second.public())
        );

        // A media endpoint is never taken for a direct one, nor replaces it.
        let media = SecretKey::generate();
        assert!(
            db.keep_endpoint(&bound(&media, EndpointKind::Media, 200))
                .unwrap()
        );
        assert_eq!(db.direct_endpoint_owner(&media.public()).unwrap(), None);
        assert_eq!(
            db.direct_endpoint_of(&public.public()).unwrap(),
            Some(second.public())
        );
    }

    #[test]
    fn direct_contacts_are_kept_oldest_first() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let node = SecretKey::generate().public();
        assert!(!db.is_direct_contact(&node).unwrap());
        assert!(!db.remove_direct_contact(&node).unwrap());
        db.add_direct_contact(&node).unwrap();
        db.add_direct_contact(&node).unwrap();
        assert!(db.is_direct_contact(&node).unwrap());
        assert_eq!(db.direct_contacts().unwrap(), [node]);
        assert!(db.remove_direct_contact(&node).unwrap());
        assert!(!db.is_direct_contact(&node).unwrap());
    }

    #[test]
    fn devices_and_long_silent_peers_arent_kept() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let now = now_ms();
        let phone = some_addr().id;
        db.add_device(&phone, "phone", false).unwrap();
        db.update_peer(&phone, true, now, count).unwrap();
        assert!(db.peers(now).unwrap().is_empty());

        let forget = peers::FORGET_AFTER.as_millis() as i64;
        let silent = add_peers(&db, true, 2, now - forget - 1);
        let recent = add_peers(&db, true, 1, now - forget + DAY_MS);
        // Listing forgets the silent ones...
        assert!(peer(&db, &silent[0], now).is_none());
        assert!(peer(&db, &recent[0], now).is_some());
        // ...and so does a new row.
        let silent = add_peers(&db, false, 1, now - forget - 1);
        db.update_peer(&some_addr().id, false, now, count).unwrap();
        let left: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM peers WHERE node = ?1",
                params![silent[0].to_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);
    }

    /// A phone that forgot its node and paired again with the same key
    /// (seen 2026-11-23): one device, paired at the new time.
    #[test]
    fn a_device_pairing_again_is_paired_at_the_new_time() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let phone = some_addr().id;
        db.add_device(&phone, "phone", false).unwrap();
        db.conn()
            .execute("UPDATE devices SET paired_ms = paired_ms - ?1", [DAY_MS])
            .unwrap();
        let first = db.devices().unwrap();
        db.add_device(&phone, "phone", false).unwrap();
        let again = db.devices().unwrap();
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].0, phone);
        assert_ne!(again[0].2, first[0].2);
    }

    #[test]
    fn peer_counts_fade_before_they_are_added_to_and_when_read() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let start = now_ms() - 28 * DAY_MS;
        let node = some_addr().id;
        db.update_peer(&node, true, start, |c| c.requests += 4.0)
            .unwrap();
        db.update_peer(&node, false, start + 14 * DAY_MS, count)
            .unwrap();
        let row = peer(&db, &node, start + 28 * DAY_MS).unwrap();
        // 4 faded to 2, plus 1, all faded by half again.
        assert!((row.counts.requests - 1.5).abs() < 1e-9, "{row:?}");
        assert_eq!(row.first_ms, start);
        assert_eq!(row.last_ms, start + 14 * DAY_MS);
        assert!(row.ours);
    }

    #[test]
    fn a_database_from_before_migrations_is_updated_and_keeps_its_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");
        let old = some_addr();
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            conn.execute(
                "INSERT INTO followers (node, node_addr, since) VALUES (?1, ?2, 1)",
                params![old.id.to_string(), serde_json::to_string(&old).unwrap()],
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert!(db.is_follower(&old.id).unwrap());
        db.follower_seen(&old.id).unwrap();
        drop(db);
        // Opening again doesn't run the migrations twice.
        let db = Db::open(&path).unwrap();
        assert_eq!(db.follower_count().unwrap(), 1);
    }

    #[test]
    fn silent_followers_are_dropped_and_new_ones_counted() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (quiet, chatty) = (some_addr(), some_addr());
        db.add_follower(&quiet, false).unwrap();
        db.add_follower(&chatty, false).unwrap();
        let start = now_ms();
        assert_eq!(db.new_followers_since(start - 60_000).unwrap(), 2);
        // Only the quiet one was last heard from long ago.
        db.conn()
            .execute(
                "UPDATE followers SET since = 1, seen_ms = 1 WHERE node = ?1",
                params![quiet.id.to_string()],
            )
            .unwrap();
        assert_eq!(db.new_followers_since(start - 60_000).unwrap(), 1);
        assert_eq!(db.drop_silent_followers(start - 60_000).unwrap(), 1);
        assert!(!db.is_follower(&quiet.id).unwrap());
        assert!(db.is_follower(&chatty.id).unwrap());
    }

    #[test]
    fn followers_are_told_of_a_move_until_they_hear_or_subscribe() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (a, b, c) = (some_addr(), some_addr(), some_addr());
        for f in [&a, &b, &c] {
            db.add_follower(f, false).unwrap();
        }
        assert!(db.followers_to_tell_moved().unwrap().is_empty());
        assert_eq!(db.mark_followers_to_tell_moved().unwrap(), 3);
        db.told_moved(&a.id).unwrap();
        // Subscribing to this node means b already knows where we are.
        db.add_follower(&b, false).unwrap();
        let left: Vec<_> = db.followers_to_tell_moved().unwrap();
        assert_eq!(left.iter().map(|f| f.id).collect::<Vec<_>>(), [c.id]);
    }

    #[test]
    fn a_follow_that_moves_to_another_node_starts_over() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let actor = iroh::SecretKey::generate().public();
        let node = some_addr();
        db.upsert_follow(&actor, &node).unwrap();
        db.set_follow_synced(&actor, 50).unwrap();
        db.set_follow_error(&actor, "unreachable").unwrap();

        // The same node at a new address keeps its place.
        let relay: iroh::RelayUrl = "https://relay.example.org".parse().unwrap();
        db.upsert_follow(&actor, &node.clone().with_relay_url(relay))
            .unwrap();
        let [follow] = &db.follows().unwrap()[..] else {
            panic!("one follow expected")
        };
        assert_eq!((follow.cursor, follow.synced), (50, true));

        // Another node starts again from the latest entries.
        let other = some_addr();
        db.upsert_follow(&actor, &other).unwrap();
        let [follow] = &db.follows().unwrap()[..] else {
            panic!("one follow expected")
        };
        assert_eq!(follow.addr.id, other.id);
        assert_eq!((follow.cursor, follow.synced), (0, false));
        assert_eq!(db.follow_infos().unwrap()[0].last_error, None);
    }

    pub(crate) fn note_with_media(
        key: &iroh::SecretKey,
        media: &[(BlobHash, u64)],
    ) -> (SignedObject, Payload) {
        let attachment = media
            .iter()
            .map(|&(blob, size)| osp_proto::Attachment {
                kind: osp_proto::MediaKind::Video,
                media_type: "video/mp4".into(),
                blob,
                size,
                width: 1,
                height: 1,
                duration_ms: None,
                name: None,
                thumbnail: None,
                profile: "v1-720p".into(),
            })
            .collect();
        let payload = Payload::Note(Note {
            actor: key.public(),
            content: "media".into(),
            published: osp_proto::now_rfc3339(),
            attachment,
            in_reply_to: None,
        });
        (SignedObject::sign(key, &payload).unwrap(), payload)
    }

    #[test]
    fn declared_sizes_come_from_new_posts_and_posts_stored_before() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");
        let key = iroh::SecretKey::generate();
        let (old, new) = (BlobHash::from_bytes([1; 32]), BlobHash::from_bytes([2; 32]));
        {
            // A database from before migration 2, holding a post with media.
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            conn.execute_batch(MIGRATIONS[0]).unwrap();
            conn.pragma_update(None, "user_version", 1).unwrap();
            let (obj, _) = note_with_media(&key, &[(old, 500)]);
            conn.execute(
                "INSERT INTO objects (id, actor, kind, published_ms, received_ms, signed)
                 VALUES (?1, ?2, 'Note', 1, 1, ?3)",
                params![
                    obj.id().to_string(),
                    key.public().to_string(),
                    serde_json::to_string(&obj).unwrap()
                ],
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.declared_size(&old).unwrap(), Some(500));
        assert_eq!(db.declared_size(&new).unwrap(), None);
        assert_eq!(db.blob_author(&old).unwrap(), Some(key.public()));

        let (obj, payload) = note_with_media(&key, &[(new, 300)]);
        db.insert_object(&obj, &payload).unwrap();
        assert_eq!(db.declared_size(&new).unwrap(), Some(300));
        // Another post can't shrink it, only raise it.
        let (obj, payload) = note_with_media(&key, &[(new, 10), (old, 900)]);
        db.insert_object(&obj, &payload).unwrap();
        assert_eq!(db.declared_size(&new).unwrap(), Some(300));
        assert_eq!(db.declared_size(&old).unwrap(), Some(900));
        // The first to post it stays its author.
        let other = iroh::SecretKey::generate();
        let (obj, payload) = note_with_media(&other, &[(new, 300)]);
        db.insert_object(&obj, &payload).unwrap();
        assert_eq!(db.blob_author(&new).unwrap(), Some(key.public()));
        assert_eq!(
            db.blob_author(&BlobHash::from_bytes([3; 32])).unwrap(),
            None
        );
    }

    #[test]
    fn a_database_from_before_authors_learns_who_posted_each_blob() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");
        let key = iroh::SecretKey::generate();
        let blob = BlobHash::from_bytes([1; 32]);
        {
            // A database from before migration 9, holding a post with media.
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            for sql in &MIGRATIONS[..8] {
                conn.execute_batch(sql).unwrap();
            }
            conn.pragma_update(None, "user_version", 8).unwrap();
            let (obj, _) = note_with_media(&key, &[(blob, 500)]);
            conn.execute(
                "INSERT INTO objects (id, actor, kind, published_ms, received_ms, signed)
                 VALUES (?1, ?2, 'Note', 1, 1, ?3)",
                params![
                    obj.id().to_string(),
                    key.public().to_string(),
                    serde_json::to_string(&obj).unwrap()
                ],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO declared_sizes (blob, size) VALUES (?1, 500)",
                params![blob.to_string()],
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.declared_size(&blob).unwrap(), Some(500));
        assert_eq!(db.blob_author(&blob).unwrap(), Some(key.public()));
    }

    #[test]
    fn held_posts_join_the_feed_on_top_when_shown_or_when_their_time_is_up() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let key = iroh::SecretKey::generate();
        let ids = |db: &Db| -> Vec<ObjectId> {
            let feed = db.feed(&[key.public()], 10).unwrap();
            feed.iter().map(|o| o.id()).collect()
        };
        let post = |text: &str| {
            let payload = Payload::Note(Note {
                actor: key.public(),
                content: text.into(),
                published: osp_proto::now_rfc3339(),
                attachment: vec![],
                in_reply_to: None,
            });
            (SignedObject::sign(&key, &payload).unwrap(), payload)
        };
        // Times are in milliseconds; keep steps that must be ordered apart.
        let pause = || std::thread::sleep(std::time::Duration::from_millis(5));
        let far = now_ms() + DAY_MS;
        let (first, payload) = post("first");
        assert!(db.insert_object_held(&first, &payload, far).unwrap());
        let (second, payload) = post("second");
        db.insert_object(&second, &payload).unwrap();
        assert_eq!(ids(&db), vec![second.id()]);

        // Shown above the post that came after it, and only moved once.
        pause();
        db.show_held(&[first.id()]).unwrap();
        assert_eq!(ids(&db), vec![first.id(), second.id()]);
        pause();
        let (third, payload) = post("third");
        db.insert_object(&third, &payload).unwrap();
        db.show_held(&[first.id()]).unwrap();
        assert_eq!(ids(&db), vec![third.id(), first.id(), second.id()]);

        // One whose time is up is shown without being asked. It's held for
        // 2 seconds of the real clock: the feed must be read before they
        // pass, and a slow machine took over 50 ms to store the post.
        let (fourth, payload) = post("fourth");
        let until = now_ms() + 2_000;
        db.insert_object_held(&fourth, &payload, until).unwrap();
        assert_eq!(ids(&db).len(), 3);
        while now_ms() <= until {
            pause();
        }
        assert_eq!(ids(&db)[0], fourth.id());

        // And a restart shows them all.
        let (fifth, payload) = post("fifth");
        db.insert_object_held(&fifth, &payload, far).unwrap();
        assert_eq!(db.show_all_held().unwrap(), 1);
        assert_eq!(ids(&db)[0], fifth.id());
    }

    #[test]
    fn eviction_takes_cache_blobs_used_longest_ago_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let [own, replica, stale, recent, prefetched, prefetched_later] =
            [1u8, 2, 3, 4, 5, 6].map(|b| BlobHash::from_bytes([b; 32]));
        db.put_blob(&own, BlobClass::Own, 100).unwrap();
        db.put_blob(&replica, BlobClass::Replica, 100).unwrap();
        db.put_blob(&stale, BlobClass::Cache, 100).unwrap();
        db.put_blob(&recent, BlobClass::Cache, 100).unwrap();
        db.put_blob(&prefetched, BlobClass::Prefetch, 100).unwrap();
        db.put_blob(&prefetched_later, BlobClass::Prefetch, 100)
            .unwrap();
        db.conn()
            .execute("UPDATE blobs SET accessed_ms = 1", [])
            .unwrap();
        // Used longest ago, but prefetched copies go after cached ones.
        db.conn()
            .execute(
                "UPDATE blobs SET accessed_ms = 0 WHERE class = 'prefetch'",
                [],
            )
            .unwrap();
        db.touch_blob(&recent).unwrap();
        db.touch_blob(&prefetched_later).unwrap();
        assert_eq!(db.class_bytes(BlobClass::Cache).unwrap(), 200);
        assert_eq!(db.evictable_bytes().unwrap(), 400);

        assert_eq!(db.evict_cache(0).unwrap(), vec![]);
        assert_eq!(db.evict_cache(1).unwrap(), vec![stale]);
        assert_eq!(db.blob_class(&stale).unwrap(), None);
        assert_eq!(db.evict_cache(1).unwrap(), vec![recent]);
        assert_eq!(db.evict_cache(1).unwrap(), vec![prefetched]);
        // Asking for more than the cache holds empties the cache, no more.
        assert_eq!(db.evict_cache(1 << 30).unwrap(), vec![prefetched_later]);
        assert_eq!(db.evictable_bytes().unwrap(), 0);
        assert_eq!(db.blob_class(&own).unwrap(), Some(BlobClass::Own));
        assert_eq!(db.blob_class(&replica).unwrap(), Some(BlobClass::Replica));
    }

    fn signed_reshare(
        key: &SecretKey,
        post: &SignedObject,
        author: PublicKey,
    ) -> (SignedObject, Payload) {
        let payload = Payload::Announce(osp_proto::Announce {
            actor: key.public(),
            object: post.id(),
            object_actor: author,
            published: osp_proto::now_rfc3339(),
            hosting: false,
        });
        (SignedObject::sign(key, &payload).unwrap(), payload)
    }

    fn signed_delete(key: &SecretKey, object: ObjectId) -> (SignedObject, Delete) {
        let d = Delete {
            actor: key.public(),
            object,
            published: osp_proto::now_rfc3339(),
        };
        let obj = SignedObject::sign(key, &Payload::Delete(d.clone())).unwrap();
        (obj, d)
    }

    #[test]
    fn a_delete_takes_the_post_its_reshares_and_the_files_nothing_else_names() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (alice, bob, carol, dave) = (
            SecretKey::generate(),
            SecretKey::generate(),
            SecretKey::generate(),
            SecretKey::generate(),
        );
        let (only, shared) = (BlobHash::from_bytes([1; 32]), BlobHash::from_bytes([2; 32]));
        let (post, payload) = note_with_media(&alice, &[(only, 10), (shared, 10)]);
        assert!(db.insert_object(&post, &payload).unwrap());
        let (other, other_payload) = note_with_media(&dave, &[(shared, 10)]);
        db.insert_object(&other, &other_payload).unwrap();
        for blob in [only, shared] {
            db.put_blob(&blob, BlobClass::Prefetch, 10).unwrap();
        }
        let (bobs, bobs_payload) = signed_reshare(&bob, &post, alice.public());
        db.insert_object(&bobs, &bobs_payload).unwrap();
        let (mine, my_payload) = signed_reshare(&carol, &post, alice.public());
        db.insert_object(&mine, &my_payload).unwrap();
        assert!(db.is_named(&only).unwrap());

        // Carol's node hears Alice deleted it.
        let (delete, d) = signed_delete(&alice, post.id());
        let deleted = db
            .apply_delete(&delete, &d, false, &carol.public())
            .unwrap();
        assert_eq!(
            deleted,
            Some(Deleted {
                removed: true,
                files: vec![only],
                ours: true,
                unhosted: Vec::new(),
            })
        );
        for id in [post.id(), bobs.id(), mine.id()] {
            assert_eq!(db.get_object(&id).unwrap(), None);
        }
        assert_eq!(db.blob_class(&only).unwrap(), None);
        assert!(!db.is_named(&only).unwrap());
        // Dave's post names the other file, so it stays.
        assert_eq!(db.blob_class(&shared).unwrap(), Some(BlobClass::Prefetch));
        assert!(db.get_object(&other.id()).unwrap().is_some());
        assert!(
            db.search_posts("media", 10)
                .unwrap()
                .iter()
                .all(|o| o.id() != post.id())
        );

        // Once is enough, and an old copy, or a reshare of it, stays out.
        assert_eq!(
            db.apply_delete(&delete, &d, false, &carol.public())
                .unwrap(),
            None
        );
        assert!(!db.insert_object(&post, &payload).unwrap());
        assert!(!db.insert_object(&bobs, &bobs_payload).unwrap());
        assert_eq!(db.get_object(&post.id()).unwrap(), None);
        assert_eq!(db.delete_by_id(&delete.id()).unwrap(), Some(delete.clone()));
        assert_eq!(
            db.delete_of(&post.id(), &alice.public()).unwrap(),
            Some(delete)
        );
        assert_eq!(db.delete_of(&post.id(), &bob.public()).unwrap(), None);
    }

    #[test]
    fn blocking_a_person_drops_what_is_held_of_them_and_keeps_them_out() {
        use osp_proto::rpc::BlockTarget;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let db = Db::open(&path).unwrap();
        // Alice's node; Kim is blocked; Bob reshared Kim's post, and so
        // did Alice.
        let (alice, kim, bob) = (
            SecretKey::generate(),
            SecretKey::generate(),
            SecretKey::generate(),
        );
        let file = BlobHash::from_bytes([7; 32]);
        let (post, payload) = note_with_media(&kim, &[(file, 10)]);
        db.insert_object(&post, &payload).unwrap();
        db.put_blob(&file, BlobClass::Prefetch, 10).unwrap();
        let (bobs, bobs_payload) = signed_reshare(&bob, &post, kim.public());
        db.insert_object(&bobs, &bobs_payload).unwrap();
        let (hers, her_payload) = signed_reshare(&alice, &post, kim.public());
        db.insert_object(&hers, &her_payload).unwrap();
        let bobs_own = store_note(&db, &bob, "oak", EARLIER);
        let (person, profile) = signed_person(&kim, "Kim", None);
        db.upsert_profile(&person, &profile).unwrap();
        db.upsert_follow(&kim.public(), &some_addr()).unwrap();

        let kim_block = BlockTarget::Account {
            actor: kim.public(),
        };
        let dropped = db.block(&kim_block, &alice.public()).unwrap();
        assert_eq!(dropped.posts, 2);
        assert_eq!(dropped.files, vec![file]);
        assert_eq!(db.get_object(&post.id()).unwrap(), None);
        assert_eq!(db.get_object(&bobs.id()).unwrap(), None);
        assert_eq!(db.blob_class(&file).unwrap(), None);
        // Alice's own reshare goes only if she deletes it; Bob's own post stays.
        assert!(db.get_object(&hers.id()).unwrap().is_some());
        assert!(db.get_object(&bobs_own).unwrap().is_some());
        assert_eq!(db.profile(&kim.public()).unwrap(), None);
        assert!(db.follows().unwrap().is_empty());
        assert_eq!(
            db.replier_choice(&kim.public()).unwrap(),
            Some(Choice::Blocked)
        );
        let listed = db.blocks().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].target, kim_block);
        assert_eq!(listed[0].name.as_deref(), Some("Kim"));

        // Kept out, after a restart too: posts, reshares and the profile.
        drop(db);
        let db = Db::open(&path).unwrap();
        assert!(!db.insert_object(&post, &payload).unwrap());
        assert!(!db.insert_object(&bobs, &bobs_payload).unwrap());
        db.upsert_profile(&person, &profile).unwrap();
        assert_eq!(db.profile(&kim.public()).unwrap(), None);
        // Blocking again drops nothing more.
        assert_eq!(
            db.block(&kim_block, &alice.public()).unwrap(),
            blocks::Dropped::default()
        );

        assert!(db.unblock(&kim_block).unwrap());
        assert!(!db.unblock(&kim_block).unwrap());
        assert_eq!(db.replier_choice(&kim.public()).unwrap(), None);
        assert!(db.insert_object(&post, &payload).unwrap());
        assert!(db.blocks().unwrap().is_empty());
    }

    #[test]
    fn blocking_a_post_or_a_file_drops_the_posts_it_names() {
        use osp_proto::rpc::BlockTarget;
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (alice, kim, bob) = (
            SecretKey::generate(),
            SecretKey::generate(),
            SecretKey::generate(),
        );
        let me = alice.public();

        // A post, and a reshare of it; Kim's other post stays.
        let (post, payload) = signed_note(&kim, "oak", EARLIER);
        db.insert_object(&post, &payload).unwrap();
        let (bobs, bobs_payload) = signed_reshare(&bob, &post, kim.public());
        db.insert_object(&bobs, &bobs_payload).unwrap();
        let other = store_note(&db, &kim, "ash", EARLIER);
        let dropped = db.block(&BlockTarget::Post { id: post.id() }, &me).unwrap();
        assert_eq!(dropped.posts, 2);
        assert_eq!(db.get_object(&post.id()).unwrap(), None);
        assert!(db.get_object(&other).unwrap().is_some());
        assert!(!db.insert_object(&bobs, &bobs_payload).unwrap());

        // A file: Kim's post naming it goes, and the file with it, even
        // though Alice's own post names it too, which stays.
        let file = BlobHash::from_bytes([9; 32]);
        let (kims, kims_payload) = note_with_media(&kim, &[(file, 10)]);
        db.insert_object(&kims, &kims_payload).unwrap();
        let (own, own_payload) = note_with_media(&alice, &[(file, 10)]);
        db.insert_object(&own, &own_payload).unwrap();
        db.put_blob(&file, BlobClass::Own, 10).unwrap();
        let target = BlockTarget::File { hash: file };
        let dropped = db.block(&target, &me).unwrap();
        assert_eq!(dropped.posts, 1);
        assert_eq!(dropped.files, vec![file]);
        assert_eq!(db.get_object(&kims.id()).unwrap(), None);
        assert!(db.get_object(&own.id()).unwrap().is_some());
        assert_eq!(db.blob_class(&file).unwrap(), None);
        assert!(db.is_blocked(&target).unwrap());
        assert!(!db.insert_object(&kims, &kims_payload).unwrap());
    }

    #[test]
    fn unblocking_a_post_or_a_file_asks_for_what_it_dropped_again() {
        use osp_proto::rpc::BlockTarget;
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (alice, kim) = (SecretKey::generate(), SecretKey::generate());
        let me = alice.public();

        // Kim's post with a file; Alice blocks the file, then unblocks it.
        let file = BlobHash::from_bytes([7; 32]);
        let (post, payload) = note_with_media(&kim, &[(file, 10)]);
        db.insert_object(&post, &payload).unwrap();
        let target = BlockTarget::File { hash: file };
        assert_eq!(db.block(&target, &me).unwrap().posts, 1);
        assert!(db.refetch_due(&kim.public(), 10).unwrap().is_empty());
        assert!(db.unblock(&target).unwrap());
        let due = db.refetch_due(&kim.public(), 10).unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].0, post.id());
        // Kim's node sends it back, and it's kept.
        assert!(db.insert_object(&post, &payload).unwrap());
        db.refetch_done(&[post.id()]).unwrap();

        // Blocked twice over, by itself and by its file: undoing one block
        // leaves the other keeping it out if a copy comes.
        db.block(&BlockTarget::Post { id: post.id() }, &me).unwrap();
        db.block(&target, &me).unwrap();
        assert!(db.unblock(&target).unwrap());
        assert!(!db.insert_object(&post, &payload).unwrap());

        // A person's block asks for nothing again: following them does.
        let other = store_note(&db, &kim, "ash", EARLIER);
        db.refetch_done(&[post.id()]).unwrap();
        let account = BlockTarget::Account {
            actor: kim.public(),
        };
        db.block(&account, &me).unwrap();
        assert!(db.unblock(&account).unwrap());
        assert!(db.refetch_due(&kim.public(), 10).unwrap().is_empty());
        assert_eq!(db.get_object(&other).unwrap(), None);
    }

    #[test]
    fn only_a_posts_author_can_delete_it_and_a_reshares_only_the_resharer() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (alice, bob) = (SecretKey::generate(), SecretKey::generate());
        let me = SecretKey::generate().public();
        let (post, payload) = signed_note(&alice, "oak", EARLIER);
        db.insert_object(&post, &payload).unwrap();
        let (reshare, reshare_payload) = signed_reshare(&bob, &post, alice.public());
        db.insert_object(&reshare, &reshare_payload).unwrap();

        let (forged, d) = signed_delete(&bob, post.id());
        assert!(db.apply_delete(&forged, &d, true, &me).is_err());
        assert!(db.get_object(&post.id()).unwrap().is_some());
        assert!(!db.is_tombstoned(&post.id()).unwrap());

        // Bob deleting his reshare takes only that.
        let (delete, d) = signed_delete(&bob, reshare.id());
        let deleted = db.apply_delete(&delete, &d, false, &me).unwrap().unwrap();
        assert!(deleted.removed && !deleted.ours && deleted.files.is_empty());
        assert_eq!(db.get_object(&reshare.id()).unwrap(), None);
        assert!(db.get_object(&post.id()).unwrap().is_some());
    }

    #[test]
    fn a_delete_in_an_outbox_is_kept_for_a_post_never_held() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let alice = SecretKey::generate();
        let me = SecretKey::generate().public();
        let (post, payload) = signed_note(&alice, "oak", EARLIER);
        let (delete, d) = signed_delete(&alice, post.id());

        // Through a forward, one for a post not held is let pass.
        assert_eq!(db.apply_delete(&delete, &d, false, &me).unwrap(), None);
        assert!(!db.is_tombstoned(&post.id()).unwrap());
        // From the author's outbox, it's kept, and a stale copy later is refused.
        let before = now_ms();
        let kept = db.apply_delete(&delete, &d, true, &me).unwrap().unwrap();
        assert!(!kept.removed);
        assert!(db.is_tombstoned(&post.id()).unwrap());
        // When it came is noted here, whatever date it gives itself.
        let at = db.deleted_at(&post.id()).unwrap().unwrap();
        assert!(at >= before && at <= now_ms());
        assert!(!db.insert_object(&post, &payload).unwrap());
    }

    #[test]
    fn a_database_from_before_deletes_learns_what_each_post_names() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");
        let key = SecretKey::generate();
        let blob = BlobHash::from_bytes([1; 32]);
        {
            // A database from before migration 17, holding a post with media.
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            for sql in &MIGRATIONS[..16] {
                conn.execute_batch(sql).unwrap();
            }
            conn.pragma_update(None, "user_version", 16).unwrap();
            let (obj, _) = note_with_media(&key, &[(blob, 500)]);
            conn.execute(
                "INSERT INTO objects (id, actor, kind, published_ms, received_ms, signed)
                 VALUES (?1, ?2, 'Note', 1, 1, ?3)",
                params![
                    obj.id().to_string(),
                    key.public().to_string(),
                    serde_json::to_string(&obj).unwrap()
                ],
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert!(db.is_named(&blob).unwrap());
    }

    #[test]
    fn hosts_per_blob_are_capped() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let blob = BlobHash::from_bytes([3; 32]);
        for _ in 0..MAX_HOSTS_PER_BLOB + 5 {
            db.add_host(&blob, &some_addr()).unwrap();
        }
        // Inserts can share a millisecond; make the order unambiguous.
        db.conn()
            .execute("UPDATE hosts SET seen_ms = 1", [])
            .unwrap();
        let latest = some_addr();
        db.add_host(&blob, &latest).unwrap();
        let hosts = db.hosts(&blob).unwrap();
        assert_eq!(hosts.len(), MAX_HOSTS_PER_BLOB as usize);
        assert!(hosts.contains(&latest));
        let stored: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM hosts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(stored, MAX_HOSTS_PER_BLOB);
    }

    fn signed_note(key: &SecretKey, content: &str, published: &str) -> (SignedObject, Payload) {
        let payload = Payload::Note(Note {
            actor: key.public(),
            content: content.into(),
            published: published.into(),
            attachment: vec![],
            in_reply_to: None,
        });
        (SignedObject::sign(key, &payload).unwrap(), payload)
    }

    fn store_note(db: &Db, key: &SecretKey, content: &str, published: &str) -> ObjectId {
        let (obj, payload) = signed_note(key, content, published);
        assert!(db.insert_object(&obj, &payload).unwrap());
        obj.id()
    }

    fn signed_person(key: &SecretKey, name: &str, summary: Option<&str>) -> (Person, SignedObject) {
        let person = Person {
            actor: key.public(),
            name: name.into(),
            summary: summary.map(String::from),
            discoverable: false,
            nodes: vec![],
            media_endpoints: vec![],
            published: osp_proto::now_rfc3339(),
            icon: None,
            attachment: Vec::new(),
        };
        let obj = SignedObject::sign(key, &Payload::Person(person.clone())).unwrap();
        (person, obj)
    }

    fn a_machine_record(byte: u8) -> (EndpointId, MachineRecord) {
        let key = SecretKey::from_bytes(&[byte; 32]);
        let record = MachineRecord::new(&key, vec![], "2026-11-01T00:00:00Z".into()).unwrap();
        (key.public(), record)
    }

    fn map_has(db: &Db, machine: &EndpointId) -> bool {
        db.heard_machine(machine, 0).unwrap().is_some()
    }

    fn numbers(db: &Db, since: u64) -> Vec<u64> {
        let (entries, _) = db.listing_since(since, 100).unwrap();
        entries.iter().map(|entry| entry.seq).collect()
    }

    #[test]
    fn a_page_of_the_lists_stops_at_its_size_with_at_least_one_entry() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        assert_eq!(db.listing_since(0, 10).unwrap().1, 0);
        let key = SecretKey::from_bytes(&[1; 32]);
        let (_, profile) = signed_person(&key, "Alice", None);
        let (note, _) = signed_note(&key, &"x".repeat(9_000), EARLIER);
        let item = ListingItem::Person {
            profile,
            posts: vec![note; 2],
            reshares: vec![],
        };
        for byte in 2..12 {
            let actor = SecretKey::from_bytes(&[byte; 32]).public();
            db.put_listed(&actor, &item, 1, 0).unwrap();
        }

        let (page, latest) = db.listing_since(0, 100).unwrap();
        assert!((1..10).contains(&page.len()), "{} entries", page.len());
        let bytes: usize = page
            .iter()
            .map(|entry| serde_json::to_vec(&entry.item).unwrap().len())
            .sum();
        assert!(bytes <= MAX_LISTING_PAGE_BYTES, "{bytes} bytes");
        assert_eq!(latest, 10);
        assert_eq!(db.listing_since(0, 2).unwrap().0.len(), 2);
        // The rest come with the next page, in order.
        let rest = numbers(&db, page.last().unwrap().seq);
        assert_eq!(rest[0], page.last().unwrap().seq + 1);
    }

    #[test]
    fn an_entry_takes_a_new_number_only_if_it_changed() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let key = SecretKey::from_bytes(&[1; 32]);
        let actor = key.public();
        let (_, profile) = signed_person(&key, "Alice", None);
        let (note, _) = signed_note(&key, "A post", EARLIER);
        db.add_listed(&actor, &actor).unwrap();
        let bare = ListingItem::Person {
            profile: profile.clone(),
            posts: vec![],
            reshares: vec![],
        };
        db.put_listed(&actor, &bare, 1, 0).unwrap();
        assert_eq!(numbers(&db, 0), [1]);
        db.put_listed(&actor, &bare, 2, 0).unwrap();
        assert_eq!(numbers(&db, 0), [1]);
        let with_post = ListingItem::Person {
            profile,
            posts: vec![note],
            reshares: vec![],
        };
        db.put_listed(&actor, &with_post, 3, 0).unwrap();
        assert_eq!(numbers(&db, 0), [2]);
        assert_eq!(db.listed_due(0).unwrap()[0].latest, 3);
    }

    #[test]
    fn the_newest_number_never_goes_down() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (machine, record) = a_machine_record(1);
        db.put_machine(&machine, &record, 100).unwrap();
        db.forget_silent_machines(101).unwrap();
        let (entries, latest) = db.listing_since(0, 10).unwrap();
        assert!(entries.is_empty());
        assert_eq!(latest, 1);
    }

    #[test]
    fn those_silent_too_long_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (answered, asked_lately, never) = (
            SecretKey::from_bytes(&[1; 32]).public(),
            SecretKey::from_bytes(&[2; 32]).public(),
            SecretKey::from_bytes(&[3; 32]).public(),
        );
        for actor in [answered, asked_lately, never] {
            db.add_listed(&actor, &actor).unwrap();
        }
        let now = now_ms();
        db.conn()
            .execute(
                "UPDATE listed SET asked_ms = ?1 WHERE actor != ?2",
                params![now - 1000, asked_lately.to_string()],
            )
            .unwrap();
        db.set_listed_read(&answered, 0, now).unwrap();

        assert_eq!(db.drop_silent_listed(now - 500).unwrap(), 1);
        assert_eq!(db.listed_node(&never).unwrap(), None);
        assert_eq!(db.listed_count().unwrap(), 2);
        let (entries, _) = db.listing_since(0, 10).unwrap();
        assert_eq!(entries[0].item, ListingItem::Gone { actor: never });

        // Nor do those never listed leave a mark.
        assert!(!db.drop_listed(&never).unwrap());
        assert_eq!(db.listing_since(0, 10).unwrap().0.len(), 1);

        let (quiet, record) = a_machine_record(4);
        let (heard, other) = a_machine_record(5);
        db.put_machine(&quiet, &record, now - 1000).unwrap();
        db.put_machine(&heard, &other, now - 1000).unwrap();
        db.heard_machine(&heard, now).unwrap();
        db.forget_silent_machines(now - 500).unwrap();
        assert!(!map_has(&db, &quiet));
        assert!(map_has(&db, &heard));
        let (entries, _) = db.listing_since(0, 10).unwrap();
        assert!(matches!(
            entries.last().unwrap().item,
            ListingItem::Machine { .. }
        ));
        assert_eq!(db.directory_counts().unwrap(), (2, 1));
    }

    #[test]
    fn a_full_map_loses_whichever_was_heard_from_longest_ago() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        {
            let conn = db.conn();
            let tx = conn.unchecked_transaction().unwrap();
            for i in 0..MAX_MAP {
                tx.execute(
                    "INSERT INTO map (machine, heard_ms, greeted_ms) VALUES (?1, ?2, 0)",
                    params![format!("{i:064x}"), 1000 + i],
                )
                .unwrap();
            }
            tx.commit().unwrap();
        }
        let (oldest, record) = a_machine_record(1);
        db.put_machine(&oldest, &record, 10).unwrap();
        assert_eq!(db.directory_counts().unwrap().1 as i64, MAX_MAP);
        assert!(!map_has(&db, &oldest));

        // Something with a real place pushes out the longest quiet.
        let (newer, record) = a_machine_record(2);
        db.put_machine(&newer, &record, 1_000_000).unwrap();
        assert!(map_has(&db, &newer));
        assert_eq!(db.directory_counts().unwrap().1 as i64, MAX_MAP);
    }

    /// Someone found through a directory, with one post, as of `now`.
    fn found(db: &Db, directory: &EndpointId, byte: u8, text: &str, now: i64) -> PublicKey {
        let key = SecretKey::from_bytes(&[byte; 32]);
        let (person, profile) = signed_person(&key, "Someone", None);
        let (note, payload) = signed_note(&key, text, EARLIER);
        db.keep_found(directory, &person, &profile, &[(note, payload)], now)
            .unwrap();
        key.public()
    }

    #[test]
    fn those_found_are_trimmed_oldest_first_and_their_keys_go_with_them() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let directory = SecretKey::from_bytes(&[9; 32]).public();
        let oldest = found(&db, &directory, 1, "maple first", 100);
        let middle = found(&db, &directory, 2, "maple second", 200);
        let newest = found(&db, &directory, 3, "maple third", 300);
        db.conn()
            .execute(
                "INSERT INTO identity_keys (actor, cert, cert_ms) VALUES (?1, '', 0)",
                params![oldest.to_string()],
            )
            .unwrap();
        assert_eq!(db.found_count().unwrap(), 3);

        // Within limits, nothing goes.
        assert_eq!(db.trim_found(3, u64::MAX).unwrap(), 0);
        assert_eq!(found_posts(&db, "maple").len(), 3);

        assert_eq!(db.trim_found(2, u64::MAX).unwrap(), 1);
        assert_eq!(found_posts(&db, "maple").len(), 2);
        assert!(db.profile(&oldest).unwrap().is_none());
        assert!(db.found_through(&oldest).unwrap().is_none());
        let keys: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM identity_keys", [], |row| row.get(0))
            .unwrap();
        assert_eq!(keys, 0);

        // By bytes too: there's room for one of them.
        let (_, one): (i64, i64) = db
            .conn()
            .query_row(
                "SELECT actor, bytes FROM found_people WHERE actor = ?1",
                params![newest.to_string()],
                |row| Ok((0, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(db.trim_found(10, one as u64).unwrap(), 1);
        assert!(db.profile(&middle).unwrap().is_none());
        assert!(db.profile(&newest).unwrap().is_some());

        assert_eq!(db.trim_found(0, 0).unwrap(), 1);
        assert_eq!(db.found_count().unwrap(), 0);
        assert!(found_posts(&db, "maple").is_empty());
        assert!(found_people(&db, "someone").is_empty());
    }

    #[test]
    fn someone_followed_or_a_post_kept_is_no_longer_only_found() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let directory = SecretKey::from_bytes(&[9; 32]).public();

        // Following them: it stays through trimming, and now says its media.
        let key = SecretKey::from_bytes(&[1; 32]);
        let (person, profile) = signed_person(&key, "Followed", None);
        let blob = BlobHash::from_bytes([7; 32]);
        let with_media = Payload::Note(Note {
            actor: key.public(),
            content: "elm with a photo".into(),
            published: EARLIER.into(),
            attachment: vec![Attachment {
                kind: osp_proto::MediaKind::Image,
                media_type: "image/webp".into(),
                blob,
                size: 500,
                width: 1,
                height: 1,
                duration_ms: None,
                name: None,
                thumbnail: None,
                profile: "v1-720p".into(),
            }],
            in_reply_to: None,
        });
        let signed = SignedObject::sign(&key, &with_media).unwrap();
        db.keep_found(
            &directory,
            &person,
            &profile,
            &[(signed.clone(), with_media)],
            100,
        )
        .unwrap();
        // Its media can be watched through a viewing endpoint (ADR 0024), so
        // its size is known, but only as a found post's.
        assert_eq!(db.declared_size(&blob).unwrap(), Some(500));
        assert_eq!(db.blob_author(&blob).unwrap(), None);
        assert!(db.found_only_post(&blob).unwrap().is_some());
        assert_eq!(
            db.post_found_through(&signed.id()).unwrap(),
            Some(directory)
        );
        db.upsert_follow(&key.public(), &EndpointAddr::new(key.public()))
            .unwrap();
        db.found_person_is_followed(&key.public()).unwrap();
        assert_eq!(db.declared_size(&blob).unwrap(), Some(500));
        assert_eq!(db.blob_author(&blob).unwrap(), Some(key.public()));
        assert!(db.found_only_post(&blob).unwrap().is_none());
        assert_eq!(db.post_found_through(&signed.id()).unwrap(), None);
        db.trim_found(0, 0).unwrap();
        assert_eq!(found_posts(&db, "elm").len(), 1);
        assert_eq!(found_people(&db, "followed").len(), 1);

        // A post a reshare brings as well stays when the rest of them goes,
        // and their profile with it, as the reshare shows their name.
        let carried = found(&db, &directory, 2, "ash carried", 100);
        let (note, payload) = signed_note(&SecretKey::from_bytes(&[2; 32]), "ash carried", EARLIER);
        assert!(!db.insert_object(&note, &payload).unwrap());
        db.trim_found(0, 0).unwrap();
        assert_eq!(found_posts(&db, "ash").len(), 1);
        assert!(db.profile(&carried).unwrap().is_some());

        // So does one the owner reshares.
        let kept = SecretKey::from_bytes(&[3; 32]);
        found(&db, &directory, 3, "birch reshared", 100);
        let (note, _) = signed_note(&kept, "birch reshared", EARLIER);
        db.found_post_stays(&note.id()).unwrap();
        db.trim_found(0, 0).unwrap();
        assert_eq!(found_posts(&db, "birch").len(), 1);
    }

    #[test]
    fn a_directory_can_take_back_only_what_it_gave() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (one, other) = (
            SecretKey::from_bytes(&[8; 32]).public(),
            SecretKey::from_bytes(&[9; 32]).public(),
        );
        let actor = found(&db, &one, 1, "cedar", 100);
        db.forget_found(&other, &actor).unwrap();
        assert_eq!(found_posts(&db, "cedar").len(), 1);
        db.forget_found(&one, &actor).unwrap();
        assert!(found_posts(&db, "cedar").is_empty());
        assert!(db.profile(&actor).unwrap().is_none());

        // Starting over drops what it gave, and how far it was read.
        found(&db, &one, 1, "cedar", 100);
        let stays = found(&db, &other, 2, "cedar again", 100);
        db.set_directory_cursor(&one, 40, 1).unwrap();
        db.forget_directory(&one).unwrap();
        assert_eq!(db.directory_cursor(&one, 1).unwrap(), 0);
        assert_eq!(found_posts(&db, "cedar"), ["cedar again"]);
        assert!(db.found_through(&stays).unwrap().is_some());
    }

    #[test]
    fn a_withdrawal_drops_the_found_person_and_only_the_newest_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let directory = SecretKey::from_bytes(&[8; 32]).public();
        let actor = found(&db, &directory, 1, "rowan", 100);
        db.found_person_withdrew(&actor, 500).unwrap();
        assert!(found_posts(&db, "rowan").is_empty());
        assert!(db.found_through(&actor).unwrap().is_none());
        assert_eq!(db.withdrawn_at(&actor).unwrap(), Some(500));
        // An older one doesn't move the date back.
        db.found_person_withdrew(&actor, 400).unwrap();
        assert_eq!(db.withdrawn_at(&actor).unwrap(), Some(500));

        // A full table: one more, and the one noted longest ago goes.
        {
            let conn = db.conn();
            let tx = conn.unchecked_transaction().unwrap();
            for i in 0..MAX_WITHDRAWN as i64 - 1 {
                tx.execute(
                    "INSERT INTO withdrawn_people (actor, published_ms, noted_ms)
                     VALUES (?1, 1, ?2)",
                    params![format!("filler-{i}"), 1_000 + i],
                )
                .unwrap();
            }
            tx.execute(
                "UPDATE withdrawn_people SET noted_ms = 1 WHERE actor = ?1",
                params![actor.to_string()],
            )
            .unwrap();
            tx.commit().unwrap();
        }
        let newest = SecretKey::from_bytes(&[2; 32]).public();
        db.found_person_withdrew(&newest, 600).unwrap();
        assert_eq!(db.withdrawn_at(&actor).unwrap(), None);
        assert_eq!(db.withdrawn_at(&newest).unwrap(), Some(600));
        let kept: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM withdrawn_people", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(kept, MAX_WITHDRAWN as i64);

        db.forget_withdrawal(&newest).unwrap();
        assert_eq!(db.withdrawn_at(&newest).unwrap(), None);
    }

    #[test]
    fn a_later_reader_reads_a_directory_again_from_the_start() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");
        let directory = SecretKey::from_bytes(&[8; 32]).public();
        {
            // A database from before migration 18, which got to 3.
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            for sql in &MIGRATIONS[..17] {
                conn.execute_batch(sql).unwrap();
            }
            conn.pragma_update(None, "user_version", 17).unwrap();
            conn.execute(
                "INSERT INTO directories_read (directory, cursor) VALUES (?1, 3)",
                params![directory.to_string()],
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.directory_cursor(&directory, 0).unwrap(), 3);
        assert_eq!(db.directory_cursor(&directory, 1).unwrap(), 0);
        db.set_directory_cursor(&directory, 3, 1).unwrap();
        assert_eq!(db.directory_cursor(&directory, 1).unwrap(), 3);
        // And the one after that starts over again.
        assert_eq!(db.directory_cursor(&directory, 2).unwrap(), 0);
    }

    #[test]
    fn a_found_persons_older_profile_doesnt_replace_a_newer_one() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let directory = SecretKey::from_bytes(&[9; 32]).public();
        let key = SecretKey::from_bytes(&[1; 32]);
        let dated = |name: &str, published: &str| {
            let person = Person {
                actor: key.public(),
                name: name.into(),
                summary: None,
                discoverable: true,
                nodes: vec![],
                media_endpoints: vec![],
                published: published.into(),
                icon: None,
                attachment: Vec::new(),
            };
            let signed = SignedObject::sign(&key, &Payload::Person(person.clone())).unwrap();
            (person, signed)
        };
        let (later, later_signed) = dated("Later", LATER);
        db.keep_found(&directory, &later, &later_signed, &[], 100)
            .unwrap();
        let (earlier, earlier_signed) = dated("Earlier", EARLIER);
        db.keep_found(&directory, &earlier, &earlier_signed, &[], 200)
            .unwrap();
        assert_eq!(found_people(&db, "later"), ["Later"]);
        assert!(found_people(&db, "earlier").is_empty());
        let (newest, newest_signed) = dated("Newest", "2030-01-01T00:00:00Z");
        db.keep_found(&directory, &newest, &newest_signed, &[], 300)
            .unwrap();
        assert_eq!(found_people(&db, "newest"), ["Newest"]);
    }

    #[test]
    fn a_media_endpoint_from_an_older_profile_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let directory = SecretKey::from_bytes(&[9; 32]).public();
        let key = SecretKey::from_bytes(&[1; 32]);
        let node = SecretKey::from_bytes(&[2; 32]);
        let dated = |media: u8, published: &str| {
            let media = SecretKey::from_bytes(&[media; 32]);
            let person = Person {
                actor: key.public(),
                name: "Kim".into(),
                summary: None,
                discoverable: true,
                nodes: vec![node.public()],
                media_endpoints: vec![EndpointBinding::new(
                    &node,
                    &media,
                    EndpointKind::Media,
                    1_000,
                )],
                published: published.into(),
                icon: None,
                attachment: Vec::new(),
            };
            let signed = SignedObject::sign(&key, &Payload::Person(person.clone())).unwrap();
            (person, signed)
        };
        let media_of = |db: &Db| -> Vec<EndpointId> {
            let bound = db.media_endpoints_of(&key.public()).unwrap();
            bound.iter().map(|b| b.endpoint).collect()
        };
        assert!(media_of(&db).is_empty());
        let (later, later_signed) = dated(3, LATER);
        db.keep_found(&directory, &later, &later_signed, &[], 100)
            .unwrap();
        let three = SecretKey::from_bytes(&[3; 32]).public();
        assert_eq!(media_of(&db), [three]);
        let (earlier, earlier_signed) = dated(4, EARLIER);
        db.keep_found(&directory, &earlier, &earlier_signed, &[], 200)
            .unwrap();
        assert_eq!(media_of(&db), [three]);
    }

    /// Kim's post with a photo, Jimmy's hosting reshare of it, and the
    /// listings that bring them (ADR 0025).
    struct Reshared {
        kim: SecretKey,
        jimmy: SecretKey,
        post: (SignedObject, Payload),
        blob: BlobHash,
        jimmy_person: Person,
        jimmy_profile: SignedObject,
        reshare: FoundReshare,
    }

    fn reshared() -> Reshared {
        let kim = SecretKey::from_bytes(&[1; 32]);
        let jimmy = SecretKey::from_bytes(&[2; 32]);
        let blob = BlobHash::from_bytes([5; 32]);
        let payload = Payload::Note(Note {
            actor: kim.public(),
            content: "walnut bowl".into(),
            published: EARLIER.into(),
            attachment: vec![Attachment {
                kind: osp_proto::MediaKind::Image,
                media_type: "image/webp".into(),
                blob,
                size: 700,
                width: 1,
                height: 1,
                duration_ms: None,
                name: None,
                thumbnail: None,
                profile: "v1-720p".into(),
            }],
            in_reply_to: None,
        });
        let post = (SignedObject::sign(&kim, &payload).unwrap(), payload);
        let announce = Payload::Announce(osp_proto::Announce {
            actor: jimmy.public(),
            object: post.0.id(),
            object_actor: kim.public(),
            published: LATER.into(),
            hosting: true,
        });
        let (jimmy_person, jimmy_profile) = signed_person(&jimmy, "Jimmy", None);
        let reshare = FoundReshare {
            announce: SignedObject::sign(&jimmy, &announce).unwrap(),
            announce_payload: announce,
            post: post.0.clone(),
            post_payload: post.1.clone(),
            hosting: true,
        };
        Reshared {
            kim,
            jimmy,
            post,
            blob,
            jimmy_person,
            jimmy_profile,
            reshare,
        }
    }

    #[test]
    fn a_found_hosting_reshare_names_its_resharer_and_goes_with_its_listing() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let directory = SecretKey::from_bytes(&[9; 32]).public();
        let r = reshared();
        let post_id = r.post.0.id();
        db.keep_found_with(
            &directory,
            &r.jimmy_person,
            &r.jimmy_profile,
            &[],
            std::slice::from_ref(&r.reshare),
            100,
        )
        .unwrap();
        assert_eq!(db.declared_size(&r.blob).unwrap(), Some(700));
        let (id, note) = db.found_only_post(&r.blob).unwrap().unwrap();
        assert_eq!((id, note.actor), (post_id, r.kim.public()));
        assert_eq!(db.found_hosts_of(&post_id).unwrap(), [r.jimmy.public()]);

        // His next listing has no reshares: it and Kim's post go.
        db.keep_found_with(&directory, &r.jimmy_person, &r.jimmy_profile, &[], &[], 200)
            .unwrap();
        assert!(db.found_only_post(&r.blob).unwrap().is_none());
        assert!(db.found_hosts_of(&post_id).unwrap().is_empty());
        assert!(db.get_object(&post_id).unwrap().is_none());
        assert!(!db.only_found_names(&r.blob).unwrap());
    }

    #[test]
    fn a_post_a_found_reshare_points_at_stays_when_its_own_listing_lets_go() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let directory = SecretKey::from_bytes(&[9; 32]).public();
        let r = reshared();
        let post_id = r.post.0.id();
        // Kim's own listing brings the post, and Jimmy's his reshare of it.
        let (kim_person, kim_profile) = signed_person(&r.kim, "Kim", None);
        db.keep_found(
            &directory,
            &kim_person,
            &kim_profile,
            std::slice::from_ref(&r.post),
            100,
        )
        .unwrap();
        db.keep_found_with(
            &directory,
            &r.jimmy_person,
            &r.jimmy_profile,
            &[],
            std::slice::from_ref(&r.reshare),
            100,
        )
        .unwrap();
        // Kim's next listing doesn't have it: Jimmy's reshare still holds it.
        db.keep_found(&directory, &kim_person, &kim_profile, &[], 200)
            .unwrap();
        assert!(db.get_object(&post_id).unwrap().is_some());
        assert!(db.found_only_post(&r.blob).unwrap().is_some());
        // And it goes with his.
        db.keep_found_with(&directory, &r.jimmy_person, &r.jimmy_profile, &[], &[], 300)
            .unwrap();
        assert!(db.get_object(&post_id).unwrap().is_none());
    }

    #[test]
    fn a_stale_directorys_reshare_of_a_deleted_post_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let directory = SecretKey::from_bytes(&[9; 32]).public();
        let r = reshared();
        let d = Delete {
            actor: r.kim.public(),
            object: r.post.0.id(),
            published: LATER.into(),
        };
        let delete = SignedObject::sign(&r.kim, &Payload::Delete(d.clone())).unwrap();
        let me = SecretKey::from_bytes(&[3; 32]).public();
        db.apply_delete(&delete, &d, true, &me).unwrap();
        db.keep_found_with(
            &directory,
            &r.jimmy_person,
            &r.jimmy_profile,
            &[],
            std::slice::from_ref(&r.reshare),
            100,
        )
        .unwrap();
        assert!(db.get_object(&r.post.0.id()).unwrap().is_none());
        assert!(db.get_object(&r.reshare.announce.id()).unwrap().is_none());
        assert!(db.found_only_post(&r.blob).unwrap().is_none());
        assert!(db.found_hosts_of(&r.post.0.id()).unwrap().is_empty());
    }

    #[test]
    fn reshare_checks_count_failures_in_a_row_after_one_passed() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (announce, post) = (ObjectId::from_bytes([1; 32]), ObjectId::from_bytes([2; 32]));
        let actor = SecretKey::from_bytes(&[3; 32]).public();
        let check = |passed, now| {
            db.note_reshare_check(&announce, &actor, &post, passed, now)
                .unwrap()
        };
        let failed_first = check(false, 1);
        assert!(!failed_first.passed);
        let passed = check(true, 2);
        assert!(passed.passed && passed.fails == 0);
        assert_eq!(check(false, 3).fails, 1);
        assert_eq!(check(false, 4).fails, 2);
        let back = check(true, 5);
        assert!(back.passed && back.fails == 0);
        assert!(db.reshare_checks_due(&actor, 6).unwrap());
        assert!(!db.reshare_checks_due(&actor, 5).unwrap());
        // A plain reshare is never due a check.
        let plain = ObjectId::from_bytes([4; 32]);
        let other = SecretKey::from_bytes(&[4; 32]).public();
        db.note_plain_reshare(&plain, &other, &post, 1).unwrap();
        assert!(!db.reshare_checks_due(&other, 100).unwrap());
        // Both listers of the post are found when it's deleted.
        let mut listers = db.take_reshares_of(&post).unwrap();
        listers.sort();
        let mut both = vec![actor, other];
        both.sort();
        assert_eq!(listers, both);
        assert!(db.reshare_check(&announce).unwrap().is_none());
    }

    /// The text of each post a search finds, in order.
    fn found_posts(db: &Db, words: &str) -> Vec<String> {
        db.search_posts(words, 50)
            .unwrap()
            .iter()
            .map(|obj| match obj.verify().unwrap() {
                Payload::Note(note) => note.content,
                other => panic!("found {other:?}"),
            })
            .collect()
    }

    /// The name on each profile a search finds, in order.
    fn found_people(db: &Db, words: &str) -> Vec<String> {
        db.search_profiles(words, 50)
            .unwrap()
            .iter()
            .map(|obj| match obj.verify().unwrap() {
                Payload::Person(person) => person.name,
                other => panic!("found {other:?}"),
            })
            .collect()
    }

    /// How many things the index itself holds under `word`. A search would
    /// also check each is still stored.
    fn indexed(db: &Db, word: &str) -> i64 {
        db.conn()
            .query_row(
                "SELECT COUNT(*) FROM search_text WHERE search_text MATCH ?1",
                params![word],
                |row| row.get(0),
            )
            .unwrap()
    }

    const EARLIER: &str = "2026-01-01T00:00:00Z";
    const LATER: &str = "2026-02-01T00:00:00Z";

    #[test]
    fn a_search_finds_words_their_starts_and_letters_without_accents() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let key = SecretKey::generate();
        let text = "The Final Cut of my #woodworking tables, at a Café in Zürich";
        store_note(&db, &key, text, EARLIER);
        store_note(&db, &key, "Something else entirely", EARLIER);
        for words in [
            "final",
            "FINAL",
            "table",
            "wood",
            "#woodworking",
            "cafe",
            "CAFÉ",
            "zurich",
            "  cut   final  ",
        ] {
            assert_eq!(found_posts(&db, words), [text], "searching for {words:?}");
        }
        // Every word has to be there.
        assert!(found_posts(&db, "final entirely").is_empty());
        assert!(found_posts(&db, "ood").is_empty());
    }

    #[test]
    fn a_search_shows_the_best_match_first_then_the_newest() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let key = SecretKey::generate();
        let best = "oak oak oak oak";
        let long = "oak among a good many other words that have nothing to do with it at all";
        store_note(&db, &key, best, EARLIER);
        store_note(&db, &key, long, LATER);
        store_note(&db, &key, "pine, with nothing else to say", LATER);
        assert_eq!(found_posts(&db, "oak"), [best, long]);

        // The same words, so only the date tells these apart.
        let id_old = store_note(&db, &key, "elm table", EARLIER);
        let id_new = store_note(&db, &key, "elm table", LATER);
        let ids: Vec<ObjectId> = db
            .search_posts("elm", 50)
            .unwrap()
            .iter()
            .map(|obj| obj.id())
            .collect();
        assert_eq!(ids, [id_new, id_old]);
        assert_eq!(db.search_posts("elm", 1).unwrap()[0].id(), id_new);
    }

    #[test]
    fn what_someone_types_is_only_ever_words_to_look_for() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let key = SecretKey::generate();
        let both = "apple and pear";
        let apple = "just an apple";
        let pear = "just a pear";
        for text in [both, apple, pear] {
            store_note(&db, &key, text, EARLIER);
        }

        // FTS5's operators would change these; as words, nothing matches them.
        for words in [
            "apple OR pear",
            "apple NOT pear",
            "NOT apple",
            "apple AND pear AND nothing",
            "NEAR(apple pear)",
            "text:apple",
            "{text}:apple",
            "(apple OR pear)",
            "^just AND pear OR apple",
        ] {
            assert!(
                found_posts(&db, words).is_empty(),
                "searching for {words:?}"
            );
        }
        // Punctuation is only punctuation, on its own or stuck to a word.
        for words in [
            "\"", "\"\"", "\"\"\"", "*", "**", "(", ")", "()", ":", "^", "-", "+", "'", "--", ";",
            "\\", "\0", "\0\0", "\u{7}", "NEAR", "!!!", "\"*", "*\"",
        ] {
            found_posts(&db, words);
            found_people(&db, words);
        }
        for words in [
            "apple\"",
            "\"apple",
            "\"apple\"",
            "apple*",
            "*apple",
            "apple)",
            "(apple",
            "ap\0ple",
            "\0apple",
            "apple !!!",
            "!!! apple",
            "apple \"",
            "\" apple",
            "apple *",
        ] {
            let mut found = found_posts(&db, words);
            found.sort();
            assert_eq!(found, [both, apple], "searching for {words:?}");
        }
        // Nothing to look for.
        for words in ["", "   ", "\n\t", "\0", "\u{7} \u{1}"] {
            assert_eq!(search_query(words), None, "searching for {words:?}");
            assert!(found_posts(&db, words).is_empty());
        }

        // Very long input: past the limit on words, the rest doesn't count.
        let many = format!("apple {}", "z ".repeat(100_000));
        assert!(found_posts(&db, &many).is_empty());
        let many = format!("{}pear", "apple ".repeat(MAX_SEARCH_WORDS));
        let mut found = found_posts(&db, &many);
        found.sort();
        assert_eq!(found, [both, apple]);
        assert!(found_posts(&db, &"x".repeat(1 << 20)).is_empty());
    }

    #[test]
    fn what_a_post_says_is_only_ever_text() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let key = SecretKey::generate();
        let tricky = "a\0b \"unclosed (OR) NEAR( text:x '; DROP TABLE objects; --";
        store_note(&db, &key, tricky, EARLIER);
        // No text at all: a post of only media.
        store_note(&db, &key, "", EARLIER);
        assert_eq!(found_posts(&db, "unclosed"), [tricky]);
        assert_eq!(found_posts(&db, "drop table"), [tricky]);
    }

    #[test]
    fn a_post_stored_twice_is_found_once() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (obj, payload) = signed_note(&SecretKey::generate(), "once", EARLIER);
        assert!(db.insert_object(&obj, &payload).unwrap());
        assert!(!db.insert_object(&obj, &payload).unwrap());
        assert_eq!(found_posts(&db, "once"), ["once"]);
    }

    /// How long searches take at the largest local index intended: 100,000
    /// posts (ADR 0014's measure) and 10,000 profiles, made up from the
    /// docs' sentences. Run it optimised, as SQLite is most of the time:
    /// `cargo test --release -p osp-node --lib search_timing -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, not a check: about a minute optimised"]
    fn search_timing_at_the_largest_index() {
        use std::time::Instant;
        const POSTS: usize = 100_000;
        const PROFILES: usize = 10_000;
        let docs = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs");
        let mut text = String::new();
        for entry in std::fs::read_dir(docs).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "md") {
                text += &std::fs::read_to_string(path).unwrap();
            }
        }
        let words: Vec<&str> = text
            .split_whitespace()
            .filter(|w| w.chars().any(char::is_alphabetic))
            .collect();
        // A fixed sequence, so every run measures the same index.
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % below as u64) as usize
        };
        let mut window = |from: usize, to: usize| {
            let len = from + next(to - from);
            let start = next(words.len() - len);
            words[start..start + len].join(" ")
        };

        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let authors: Vec<SecretKey> = (0..200).map(|_| SecretKey::generate()).collect();
        let started = Instant::now();
        for i in 0..POSTS {
            let published = format_ms(1_700_000_000_000 + i as i64 * 60_000);
            store_note(&db, &authors[i % authors.len()], &window(8, 40), &published);
        }
        for _ in 0..PROFILES {
            let name = window(2, 3);
            let (person, obj) = signed_person(&SecretKey::generate(), &name, Some(&window(5, 15)));
            db.upsert_profile(&person, &obj).unwrap();
        }
        println!(
            "stored {POSTS} posts and {PROFILES} profiles in {:?}",
            started.elapsed()
        );

        println!(
            "{:>12} {:>8} {:>10} {:>10} {:>10}",
            "words", "indexed", "posts ms", "people ms", "found"
        );
        for words in [
            "a", "t", "s", "th", "the", "node", "the node", "post", "wood", "zzz",
        ] {
            let time = |search: &dyn Fn() -> usize| {
                let mut runs: Vec<f64> = (0..5)
                    .map(|_| {
                        let t = Instant::now();
                        search();
                        t.elapsed().as_secs_f64() * 1000.0
                    })
                    .collect();
                runs.sort_by(f64::total_cmp);
                runs[runs.len() / 2]
            };
            let posts = time(&|| db.search_posts(words, 20).unwrap().len());
            let people = time(&|| db.search_profiles(words, 20).unwrap().len());
            let found = db.search_profiles(words, 20).unwrap().len();
            let query = search_query(words).unwrap();
            println!(
                "{words:>12} {:>8} {posts:>10.1} {people:>10.1} {found:>10}",
                indexed(&db, &query)
            );
        }
    }

    #[test]
    fn a_newer_profile_takes_the_old_ones_place_in_a_search() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (alice, bob) = (SecretKey::generate(), SecretKey::generate());
        let (person, obj) = signed_person(&alice, "Alice Archer", Some("Makes bows"));
        db.upsert_profile(&person, &obj).unwrap();
        let (person, obj) = signed_person(&bob, "Bob Baker", None);
        db.upsert_profile(&person, &obj).unwrap();
        assert_eq!(found_people(&db, "alice"), ["Alice Archer"]);
        assert_eq!(found_people(&db, "bows"), ["Alice Archer"]);
        assert_eq!(found_people(&db, "baker"), ["Bob Baker"]);
        // Posts and people are looked through apart.
        assert!(found_posts(&db, "alice").is_empty());
        store_note(&db, &bob, "a note about alice", EARLIER);
        assert_eq!(found_people(&db, "alice"), ["Alice Archer"]);

        let (person, obj) = signed_person(&alice, "Alice Smith", Some("Forges nails"));
        db.upsert_profile(&person, &obj).unwrap();
        assert_eq!(found_people(&db, "smith"), ["Alice Smith"]);
        assert_eq!(found_people(&db, "alice"), ["Alice Smith"]);
        assert!(found_people(&db, "archer").is_empty());
        assert!(found_people(&db, "bows").is_empty());
        let items: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM search_items", [], |row| row.get(0))
            .unwrap();
        // Both profiles, and Bob's note.
        assert_eq!(items, 3);

        // The same profile again, as every sync brings it, changes nothing.
        let before: i64 = db
            .conn()
            .query_row("SELECT total_changes()", [], |row| row.get(0))
            .unwrap();
        db.upsert_profile(&person, &obj).unwrap();
        let after: i64 = db
            .conn()
            .query_row("SELECT total_changes()", [], |row| row.get(0))
            .unwrap();
        assert_eq!(after, before);
    }

    /// A thief's delete goes with the rest of what a revoked key signed (ADR
    /// 0019), and the post it named is asked for again.
    #[test]
    fn a_delete_signed_by_a_key_revoked_since_is_undone() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let alice = SecretKey::generate();
        let me = SecretKey::generate().public();
        let stolen = osp_proto::CertifiedKey::certify(
            &alice,
            SecretKey::generate(),
            EARLIER.into(),
            EarlierKeys::Retired,
        )
        .unwrap();
        let (post, payload) = signed_note(&alice, "oak", EARLIER);
        db.insert_object(&post, &payload).unwrap();
        let d = Delete {
            actor: alice.public(),
            object: post.id(),
            published: EARLIER.into(),
        };
        let thiefs = SignedObject::sign_certified(&stolen, &Payload::Delete(d.clone())).unwrap();
        db.apply_delete(&thiefs, &d, true, &me).unwrap().unwrap();
        assert!(db.is_tombstoned(&post.id()).unwrap());

        let before = osp_proto::parse_rfc3339_ms(LATER).unwrap();
        db.drop_revoked(&alice.public(), before, true).unwrap();
        assert!(!db.is_tombstoned(&post.id()).unwrap());
        let due = db.refetch_due(&alice.public(), 10).unwrap();
        assert_eq!(
            due.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            [post.id()]
        );
        // The owner's copy, fetched again, is taken.
        assert!(db.insert_object_received(&post, &payload, 1).unwrap());
    }

    /// Jimmy, whose key was stolen, revokes it: the hosting reshares of
    /// Kim's posts this node had noted of him aren't named any more, though
    /// the thief's node would pass the rechecks. Sam's stay.
    #[test]
    fn a_revoked_resharer_is_no_longer_named_as_a_host() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let post = signed_note(&SecretKey::generate(), "oak", EARLIER).0.id();
        let blob = BlobHash::from_bytes([7; 32]);
        let host = |actor: &SecretKey| {
            let key = SecretKey::generate();
            ResharerHost {
                node: SecretKey::generate().public(),
                post,
                actor: actor.public(),
                announce: post,
                media: EndpointBinding::new(actor, &key, EndpointKind::Media, 1),
                discoverable: true,
                fails: 0,
                checked_ms: now_ms(),
            }
        };
        let (jimmy, sam) = (SecretKey::generate(), SecretKey::generate());
        let (jimmys, sams) = (host(&jimmy), host(&sam));
        db.note_resharer_host(&jimmys, &[blob]).unwrap();
        db.note_resharer_host(&sams, &[blob]).unwrap();
        assert!(db.is_resharer_host(&post, &jimmys.node).unwrap());

        let before = osp_proto::parse_rfc3339_ms(LATER).unwrap();
        db.drop_revoked(&jimmy.public(), before, false).unwrap();
        assert!(!db.is_resharer_host(&post, &jimmys.node).unwrap());
        assert!(db.is_resharer_host(&post, &sams.node).unwrap());
    }

    #[test]
    fn what_a_revoked_key_signed_leaves_the_index_too() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let alice = SecretKey::generate();
        let certify = |published: &str, earlier| {
            osp_proto::CertifiedKey::certify(
                &alice,
                SecretKey::generate(),
                published.into(),
                earlier,
            )
            .unwrap()
        };
        let old = certify(EARLIER, EarlierKeys::Retired);
        let new = certify(LATER, EarlierKeys::Revoked);
        for (key, text) in [(&old, "oldkey post"), (&new, "newkey post")] {
            let payload = signed_note(&alice, text, EARLIER).1;
            let obj = SignedObject::sign_certified(key, &payload).unwrap();
            assert!(db.insert_object(&obj, &payload).unwrap());
        }
        let (person, _) = signed_person(&alice, "Oldkey Alice", None);
        let payload = Payload::Person(person.clone());
        let obj = SignedObject::sign_certified(&old, &payload).unwrap();
        db.upsert_profile(&person, &obj).unwrap();

        assert_eq!(indexed(&db, "oldkey"), 2);
        assert_eq!(found_people(&db, "alice"), ["Oldkey Alice"]);

        let before = osp_proto::parse_rfc3339_ms(LATER).unwrap();
        assert_eq!(db.drop_revoked(&alice.public(), before, false).unwrap(), 1);
        assert_eq!(indexed(&db, "oldkey"), 0);
        assert_eq!(indexed(&db, "newkey"), 1);
        assert_eq!(found_posts(&db, "post"), ["newkey post"]);
        assert!(found_people(&db, "alice").is_empty());
        let items: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM search_items", [], |row| row.get(0))
            .unwrap();
        assert_eq!(items, 1);
    }

    #[test]
    fn a_post_taken_out_of_the_index_is_gone_even_after_a_vacuum() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let key = SecretKey::generate();
        let ids: Vec<ObjectId> = (0..20)
            .map(|i| store_note(&db, &key, &format!("post{i}th"), EARLIER))
            .collect();
        // Gaps in the objects table, for `VACUUM` to close.
        for id in ids.iter().step_by(2) {
            db.conn()
                .execute("DELETE FROM objects WHERE id = ?1", params![id.to_string()])
                .unwrap();
            remove_from_search(&db.conn(), &id.to_string()).unwrap();
        }
        db.conn().execute_batch("VACUUM").unwrap();
        for i in 0..20 {
            let found = found_posts(&db, &format!("post{i}th"));
            assert_eq!(found.len(), i % 2, "post {i}");
        }
        remove_from_search(&db.conn(), &ids[1].to_string()).unwrap();
        assert!(found_posts(&db, "post1th").is_empty());
        assert_eq!(found_posts(&db, "post3th"), ["post3th"]);
    }

    #[test]
    fn a_database_from_before_search_is_indexed_when_opened() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");
        let key = SecretKey::generate();
        let (note, _) = signed_note(&key, "written before search", EARLIER);
        let (_, profile) = signed_person(&key, "Early Bird", Some("Was here first"));
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            // With each migration's own step, as a node runs them: one
            // of them makes the tag index, which two triggers name, and
            // a later one renames a table, which SQLite refuses while a
            // trigger names a table that isn't there.
            run_migrations(&conn, MIGRATIONS, migration_step).unwrap();
            let actor = key.public().to_string();
            conn.execute(
                "INSERT INTO objects (id, actor, kind, published_ms, received_ms, signed)
                 VALUES (?1, ?2, 'Note', 1, 1, ?3)",
                params![
                    note.id().to_string(),
                    actor,
                    serde_json::to_string(&note).unwrap()
                ],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO profiles (actor, name, signed) VALUES (?1, 'Early Bird', ?2)",
                params![actor, serde_json::to_string(&profile).unwrap()],
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(found_posts(&db, "written"), ["written before search"]);
        assert_eq!(found_people(&db, "early"), ["Early Bird"]);
        assert_eq!(found_people(&db, "first"), ["Early Bird"]);
        drop(db);

        // Opening again doesn't build it twice.
        let db = Db::open(&path).unwrap();
        assert_eq!(found_posts(&db, "written"), ["written before search"]);
        let (obj, payload) = signed_note(&key, "written after search", LATER);
        assert!(db.insert_object(&obj, &payload).unwrap());

        // Lost, it comes back from the posts and profiles stored.
        db.conn()
            .execute_batch("DROP TABLE search_text; DROP TABLE search_items;")
            .unwrap();
        drop(db);
        let db = Db::open(&path).unwrap();
        assert_eq!(
            found_posts(&db, "written"),
            ["written after search", "written before search"]
        );
        assert_eq!(found_people(&db, "early"), ["Early Bird"]);
    }

    #[test]
    fn a_stored_post_that_no_longer_checks_out_isnt_indexed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let db = Db::open(&path).unwrap();
        let key = SecretKey::generate();
        store_note(&db, &key, "one good post", EARLIER);
        let bad = store_note(&db, &key, "one bad post", EARLIER);
        // Its row now holds different words under the same signature.
        let (obj, _) = signed_note(&key, "one bad post", EARLIER);
        let (changed, _) = signed_note(&key, "one changed post", EARLIER);
        let mut json = serde_json::to_value(obj).unwrap();
        json["payload"] = serde_json::to_value(changed).unwrap()["payload"].clone();
        db.conn()
            .execute(
                "UPDATE objects SET signed = ?2 WHERE id = ?1",
                params![bad.to_string(), json.to_string()],
            )
            .unwrap();
        db.conn()
            .execute_batch("DROP TABLE search_text; DROP TABLE search_items;")
            .unwrap();
        drop(db);
        let db = Db::open(&path).unwrap();
        assert_eq!(found_posts(&db, "one"), ["one good post"]);
        assert_eq!(indexed(&db, "good"), 1);
        assert_eq!(indexed(&db, "changed"), 0);
    }

    #[test]
    fn served_counts_the_last_30_days_and_drops_older() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let today = day_of(now_ms());
        db.count_served(today - 40, 1000).unwrap();
        db.count_served(today - 30, 100).unwrap();
        db.count_served(today - 29, 10).unwrap();
        db.count_served(today, 1).unwrap();
        db.count_served(today, 2).unwrap();
        assert_eq!(db.served_lately(today).unwrap(), 13);
        let days: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM served_days", [], |r| r.get(0))
            .unwrap();
        // Day -40 was dropped; day -30 is kept, as `SERVED_DAYS` is 31.
        assert_eq!(days, 3);
        assert!(db.size_bytes().unwrap() > 0);
    }

    #[test]
    fn a_search_index_from_before_dates_is_built_again_when_opened() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let key = SecretKey::generate();
        {
            let db = Db::open(&path).unwrap();
            store_note(&db, &key, "ash early", EARLIER);
            store_note(&db, &key, "ash later", LATER);
            // The index as it was before migration 25: no dates.
            db.conn()
                .execute_batch(
                    "DROP TABLE search_text; DROP TABLE search_items;
                     CREATE TABLE search_items (id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE);
                     CREATE VIRTUAL TABLE search_text USING fts5(
                         text, content = '', contentless_delete = 1,
                         tokenize = 'unicode61 remove_diacritics 2');
                     DROP TABLE reply_policies; DROP TABLE received_replies;
                     DROP TABLE repliers; DROP TABLE reply_deletes;
                     DROP TABLE sent_replies;
                     DROP TABLE vouches; DROP TABLE voucher_profiles;
                     DROP TABLE credits_given; DROP TABLE told_reshares;
                     DROP TABLE side_vouches; DROP TABLE side_gathered;
                     DROP INDEX objects_by_actor_date; DROP TABLE icons;
                     DROP TABLE universe_places; DROP TABLE served_days;
                     DROP TABLE events; ALTER TABLE declared_sizes DROP COLUMN post;
                     DROP TABLE likes; DROP TABLE sent_likes; DROP TABLE activity;
                     DROP TABLE opened_posts; DROP TABLE opened_people; DROP TABLE blocks;
                     DROP TABLE hide_list; DROP TABLE hide_state; DROP TABLE hidden_objects;
                     DROP TABLE hide_exceptions; DROP TABLE block_dropped;
                     DROP TABLE machine_starts; DROP TABLE carrier_jobs;
                     DROP TABLE carriers_worked; DROP TABLE carrier_probation;
                     DROP TABLE carrier_tips; DROP TABLE carrier_suggestions;
                     DROP TABLE carried_days;
                     DROP TABLE review_pairing; ALTER TABLE devices DROP COLUMN review;
                     DROP TABLE withdrawn_people;
                     DROP TABLE held_vouches; DROP TABLE given_vouches;
                     DROP TABLE partners; DROP TABLE partner_days;
                     DROP TABLE holds;
                     DROP TABLE community_state; DROP TABLE community_records;
                     DROP TABLE community_record_totals; DROP TABLE community_sweep;
                     DROP TABLE community_sweep_again;
                     DROP TABLE community_pending; DROP TABLE community_waits;
                     DROP TABLE community_cursors; DROP TABLE community_subscriptions;
                     DROP TABLE community_peers; DROP TABLE community_excluded;
                     DROP TABLE community_referred; DROP TABLE community_tries;
                     DROP TABLE community_copies; DROP TABLE community_doubted;
                     DROP TABLE community_deps; DROP TABLE community_catch_up;
                     DROP TABLE community_former; DROP TABLE community_tombstones;
                     DROP TABLE community_founding; DROP TABLE community_members;
                     DROP TABLE community_live; DROP TABLE community_media;
                     DROP TABLE community_walk; DROP TABLE community_walk_waits;
                     DROP TABLE community_work_days; DROP TABLE community_vouching;
                     DROP TABLE community_standing; DROP TABLE community_standing_dirty;
                     DROP TABLE community_pending_links;
                     DROP TABLE membership_outbox; DROP TABLE membership_outbox_peers;
                     DROP TABLE membership_own; DROP TABLE membership_held;
                     DROP TABLE membership_departures;
                     DROP TABLE membership_rejoining; DROP TABLE membership_departure_links;
                     DROP TABLE community_recognitions;
                     DROP TABLE community_work_pending; DROP TABLE community_work_asks;
                     DROP TABLE community_work_assignments; DROP TABLE community_work_sources;
                     DROP TABLE community_work_blocks; DROP TABLE community_day_workers;
                     DROP TABLE community_referral_asks; DROP TABLE community_unheld;
                     DROP TABLE tags_due; DROP TRIGGER tags_due_on_reshare;
                     DROP TRIGGER tags_due_on_unshare;
                     DROP TABLE tag_groups; DROP TABLE tag_group_answers;
                     DROP TABLE tag_group_dismissed;
                     DROP TABLE tag_acts; DROP TABLE tag_act_copies;
                     DROP TRIGGER tag_acts_keep_copy; DROP TRIGGER tag_acts_on_delete;
                     DROP TABLE tag_act_totals; DROP TABLE tag_act_resharers;
                     DROP TABLE tag_act_counts;
                     DROP TRIGGER tag_act_copies_held_again;
                     DROP TABLE tag_pairs_marked;
                     DROP TABLE node_online;
                     DROP TABLE community_use;
                     DROP TABLE community_fill; DROP TABLE community_fill_answers;
                     DROP TABLE community_authors; DROP TABLE community_author_asks;
                     DROP TABLE community_failed;
                     DROP TABLE community_file_waits; DROP TABLE community_file_evidence;
                     DROP TABLE community_announce_out; DROP TABLE community_announced;
                     DROP TABLE community_announce_unseen;
                     DROP TABLE community_busy_wait_ends;
                     DROP TABLE community_recovery_asks; DROP TABLE community_announce_notes;
                     DROP TABLE community_contacts; DROP TABLE community_leads;
                     DROP TABLE community_anchors;
                     DROP TABLE community_kept_with;
                     DROP TABLE community_places; DROP TABLE community_passed;
                     DROP TABLE community_content; DROP TABLE community_placements;
                     DROP TABLE community_receipts; DROP TABLE community_lists_read;
                     DROP TABLE community_placing; DROP TABLE community_list_served;
                     DROP TABLE community_replies; DROP TABLE community_discussion;
                     DROP TABLE community_reply_tombstones;
                     DROP TABLE community_closings;
                     DROP TABLE community_threads_read;
                     DROP TABLE community_replies_gone;
                     DROP TABLE community_traces_ahead;
                     DROP TABLE visited_communities; DROP TABLE visited_records;
                     DROP TABLE visited_lists;
                     DROP TABLE community_looked; DROP TABLE community_talk_read;
                     DROP TABLE community_said_no;
                     DROP TABLE community_asks; DROP TABLE community_asked;
                     DROP TABLE community_asked_hour; DROP TABLE community_sponsored;
                     ALTER TABLE uploads DROP COLUMN communities;
                     PRAGMA user_version = 24;",
                )
                .unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(found_posts(&db, "ash"), ["ash later", "ash early"]);
        let undated: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM search_items WHERE published_ms IS NULL",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(undated, 0);
    }

    // ---- opened posts (ADR 0039 §4) ----

    fn keep_opened_note(db: &Db, key: &SecretKey, text: &str, now: i64) -> ObjectId {
        let (obj, payload) = signed_note(key, text, EARLIER);
        let Payload::Note(note) = payload else {
            unreachable!()
        };
        let (person, profile) = signed_person(key, &format!("{text} author"), None);
        let kept = db
            .keep_opened(&obj, &note, Some((&person, &profile)), now)
            .unwrap();
        assert_eq!(kept, opened::Kept::Opened);
        obj.id()
    }

    #[test]
    fn opened_posts_go_after_their_time_then_the_least_lately_opened_beyond_the_caps() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (a, b, c) = (
            SecretKey::generate(),
            SecretKey::generate(),
            SecretKey::generate(),
        );
        let first = keep_opened_note(&db, &a, "first", 1_000);
        let second = keep_opened_note(&db, &b, "second", 2_000);
        let third = keep_opened_note(&db, &c, "third", 3_000);
        let all = u64::MAX;
        assert!(db.opened_to_drop(3_000, 10, all).unwrap().is_empty());
        assert_eq!(db.opened_to_drop(3_000, 2, all).unwrap(), [first]);
        assert_eq!(
            db.opened_to_drop(1_000 + opened::OPENED_FOR_MS, 10, all)
                .unwrap(),
            [first]
        );
        // A byte cap that holds one post keeps the latest opened.
        let one: i64 = db
            .conn()
            .query_row(
                "SELECT bytes FROM opened_posts WHERE id = ?1",
                params![third.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            db.opened_to_drop(3_000, 10, one as u64 + 10).unwrap(),
            [second, first]
        );
        // An ordinary post isn't an opened one.
        let ordinary = store_note(&db, &a, "ordinary", EARLIER);
        assert_eq!(db.opened_until(&ordinary).unwrap(), None);
    }

    #[test]
    fn an_opened_post_and_its_author_are_in_no_list_until_kept_for_another_reason() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let db = Db::open(&path).unwrap();
        let me = SecretKey::generate().public();
        let alice = SecretKey::generate();
        let id = keep_opened_note(&db, &alice, "hazelnut", now_ms());
        let author = alice.public();
        let in_lists = |db: &Db| {
            (
                db.people(&me, 50).unwrap().len(),
                db.held_people(&me).unwrap().len(),
                db.search_posts("hazelnut", 10).unwrap().len(),
                db.search_profiles("hazelnut", 10).unwrap().len(),
                db.feed(&[author], 10).unwrap().len(),
                db.newest_ms(&author).unwrap().is_some(),
            )
        };
        assert_eq!(in_lists(&db), (0, 0, 0, 0, 0, false));
        // Nor when the search index is built again.
        db.conn()
            .execute_batch("DROP TABLE search_text; DROP TABLE search_items;")
            .unwrap();
        drop(db);
        let db = Db::open(&path).unwrap();
        assert_eq!(in_lists(&db), (0, 0, 0, 0, 0, false));

        // It arrives another way, as from a follow's outbox: it's ordinary.
        let (obj, payload) = signed_note(&alice, "hazelnut", EARLIER);
        assert!(!db.insert_object(&obj, &payload).unwrap());
        assert_eq!(db.opened_until(&id).unwrap(), None);
        assert_eq!(in_lists(&db), (1, 1, 1, 1, 1, true));
        assert_eq!(db.drop_opened(&id).unwrap(), None);
    }

    #[test]
    fn dropping_an_opened_post_keeps_a_profile_held_for_another_reason() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let me = SecretKey::generate().public();
        let (alice, jimmy) = (SecretKey::generate(), SecretKey::generate());

        // Jimmy's profile was held before: it stays, and is listed throughout.
        let (person, profile) = signed_person(&jimmy, "Jimmy", None);
        db.upsert_profile(&person, &profile).unwrap();
        let his = keep_opened_note(&db, &jimmy, "pecan", now_ms());
        assert_eq!(db.people(&me, 50).unwrap().len(), 1);
        assert_eq!(db.drop_opened(&his).unwrap(), Some(vec![]));
        assert_eq!(db.people(&me, 50).unwrap().len(), 1);

        // A reshare of an opened post held here needs it: Remove leaves it,
        // an ordinary post now, and Jimmy's profile with it.
        let shared = keep_opened_note(&db, &jimmy, "walnut", now_ms());
        let carol = SecretKey::generate();
        let reshare = Payload::Announce(osp_proto::Announce {
            actor: carol.public(),
            object: shared,
            object_actor: jimmy.public(),
            published: LATER.into(),
            hosting: false,
        });
        let signed = SignedObject::sign(&carol, &reshare).unwrap();
        assert!(db.insert_object(&signed, &reshare).unwrap());
        assert_eq!(db.drop_opened(&shared).unwrap(), Some(vec![]));
        assert!(db.get_object(&shared).unwrap().is_some());
        assert_eq!(db.opened_until(&shared).unwrap(), None);
        assert!(db.profile(&jimmy.public()).unwrap().is_some());

        // Alice's came only with her opened post: it goes with it.
        let hers = keep_opened_note(&db, &alice, "almond", now_ms());
        assert!(db.profile(&alice.public()).unwrap().is_some());
        db.drop_opened(&hers).unwrap();
        assert!(db.profile(&alice.public()).unwrap().is_none());
        assert!(db.get_object(&hers).unwrap().is_none());
    }

    /// The tag index's rows, as (tag, post, shown), sorted.
    fn tag_rows(db: &Db) -> Vec<(String, String, String)> {
        let conn = db.conn();
        let mut stmt = conn
            .prepare("SELECT tag, post, shown FROM post_tags ORDER BY tag, post")
            .unwrap();
        stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// The posts tagged `key`, sorted.
    fn tagged(db: &Db, key: &str) -> Vec<ObjectId> {
        let mut posts: Vec<ObjectId> = tag_rows(db)
            .into_iter()
            .filter(|(tag, ..)| tag == key)
            .map(|(_, post, _)| post.parse().unwrap())
            .collect();
        posts.sort();
        posts
    }

    /// ADR 0046 §3.1: a post's tags are indexed once, with the author's
    /// spelling, and a post with none adds nothing.
    #[test]
    fn a_posts_tags_are_indexed_once() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let alice = SecretKey::generate();
        let (obj, payload) = signed_note(&alice, "Panning @-Gold and @-gold-prospecting", EARLIER);
        assert!(db.insert_object(&obj, &payload).unwrap());
        assert!(!db.insert_object(&obj, &payload).unwrap());
        store_note(&db, &alice, "No tags, #gold and @gold", EARLIER);
        let id = obj.id().to_string();
        assert_eq!(
            tag_rows(&db),
            [
                ("gold".into(), id.clone(), "Gold".into()),
                ("gold-prospecting".into(), id, "gold-prospecting".into()),
            ]
        );
    }

    /// A delete and a block take tags out with the post's words: the tag
    /// index follows the search index.
    #[test]
    fn a_deleted_or_blocked_post_leaves_the_tag_index() {
        use osp_proto::rpc::BlockTarget;
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let me = SecretKey::generate().public();
        let (alice, jimmy) = (SecretKey::generate(), SecretKey::generate());
        let deleted = store_note(&db, &alice, "@-gold one", EARLIER);
        let blocked_post = store_note(&db, &alice, "@-gold two", EARLIER);
        let kept = store_note(&db, &alice, "@-gold three", EARLIER);
        let blocked_person = store_note(&db, &jimmy, "@-gold four", EARLIER);
        let mut all = vec![deleted, blocked_post, kept, blocked_person];
        all.sort();
        assert_eq!(tagged(&db, "gold"), all);

        let (delete, d) = signed_delete(&alice, deleted);
        assert!(db.apply_delete(&delete, &d, false, &me).unwrap().is_some());
        db.block(&BlockTarget::Post { id: blocked_post }, &me)
            .unwrap();
        db.block(
            &BlockTarget::Account {
                actor: jimmy.public(),
            },
            &me,
        )
        .unwrap();
        assert_eq!(tagged(&db, "gold"), [kept]);
    }

    /// What a revoked key signed leaves the tag index with the post.
    #[test]
    fn a_post_by_a_revoked_key_leaves_the_tag_index() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let alice = SecretKey::generate();
        let certify = |published: &str, earlier| {
            osp_proto::CertifiedKey::certify(
                &alice,
                SecretKey::generate(),
                published.into(),
                earlier,
            )
            .unwrap()
        };
        let old = certify(EARLIER, EarlierKeys::Retired);
        let new = certify(LATER, EarlierKeys::Revoked);
        let mut ids = Vec::new();
        for (key, text) in [(&old, "@-gold early"), (&new, "@-gold later")] {
            let payload = signed_note(&alice, text, EARLIER).1;
            let obj = SignedObject::sign_certified(key, &payload).unwrap();
            assert!(db.insert_object(&obj, &payload).unwrap());
            ids.push(obj.id());
        }
        let before = osp_proto::parse_rfc3339_ms(LATER).unwrap();
        assert_eq!(db.drop_revoked(&alice.public(), before, false).unwrap(), 1);
        assert_eq!(tagged(&db, "gold"), [ids[1]]);
    }

    /// An opened-only post is never indexed, not even when the index is
    /// built again; once it's kept for another reason, it is.
    #[test]
    fn an_opened_post_is_tagged_only_once_its_kept_for_another_reason() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let db = Db::open(&path).unwrap();
        let alice = SecretKey::generate();
        let id = keep_opened_note(&db, &alice, "@-gold hazelnut", now_ms());
        assert!(tag_rows(&db).is_empty());
        db.conn().execute_batch("DROP TABLE post_tags").unwrap();
        drop(db);
        let db = Db::open(&path).unwrap();
        assert!(tag_rows(&db).is_empty());

        let (obj, payload) = signed_note(&alice, "@-gold hazelnut", EARLIER);
        assert!(!db.insert_object(&obj, &payload).unwrap());
        assert_eq!(tagged(&db, "gold"), [id]);

        // And it goes when it's dropped.
        let (delete, d) = signed_delete(&alice, id);
        db.apply_delete(&delete, &d, false, &SecretKey::generate().public())
            .unwrap();
        assert!(tag_rows(&db).is_empty());
    }

    /// Built from scratch, the index holds what was kept as posts came and
    /// went, and a restart doesn't build it twice.
    #[test]
    fn the_tag_index_built_again_equals_the_one_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let db = Db::open(&path).unwrap();
        let (alice, jimmy) = (SecretKey::generate(), SecretKey::generate());
        for i in 0..10 {
            store_note(&db, &alice, &format!("@-gold @-t{i} note {i}"), EARLIER);
        }
        let gone = store_note(&db, &jimmy, "@-gold @-tin gone", EARLIER);
        let (delete, d) = signed_delete(&jimmy, gone);
        db.apply_delete(&delete, &d, false, &alice.public())
            .unwrap();
        let kept = tag_rows(&db);
        assert_eq!(kept.len(), 20);
        db.conn().execute_batch("DROP TABLE post_tags").unwrap();
        drop(db);
        let db = Db::open(&path).unwrap();
        assert_eq!(tag_rows(&db), kept);
        drop(db);
        let db = Db::open(&path).unwrap();
        assert_eq!(tag_rows(&db), kept);
    }

    /// Runs the migration that makes the tag index again, alone, on a
    /// database every migration has run on: found by what it is, so the
    /// migrations after it, if any, aren't run a second time.
    fn run_the_tag_index_migration(conn: &Connection) {
        let version = MIGRATIONS
            .iter()
            .position(|m| *m == tags::TAG_INDEX_STEP)
            .expect("the migration that makes the tag index")
            + 1;
        conn.pragma_update(None, "user_version", version as i64 - 1)
            .unwrap();
        run_migrations(conn, &MIGRATIONS[..version], migration_step).unwrap();
        conn.pragma_update(None, "user_version", MIGRATIONS.len() as i64)
            .unwrap();
    }

    /// A database from before the tag index gets it from the migration
    /// that makes it, not from the repair at open: built from the posts
    /// stored, it holds what an index kept as posts came and went holds,
    /// every tag in it is marked to look at, and the triggers that name it
    /// work.
    #[test]
    fn the_tag_index_migration_builds_it_from_the_posts_stored() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (alice, jimmy, kim) = (
            SecretKey::generate(),
            SecretKey::generate(),
            SecretKey::generate(),
        );
        let ore = store_note(&db, &alice, "@-gold @-tin ore", EARLIER);
        store_note(&db, &alice, "no tag in this one", EARLIER);
        let gone = store_note(&db, &jimmy, "@-gold gone", EARLIER);
        let (delete, d) = signed_delete(&jimmy, gone);
        db.apply_delete(&delete, &d, false, &alice.public())
            .unwrap();
        keep_opened_note(&db, &kim, "@-gold opened only", now_ms());
        let kept = tag_rows(&db);
        assert_eq!(kept.len(), 2, "{kept:?}");

        // As before the index: no table, nothing marked.
        db.conn().execute_batch("DROP TABLE post_tags").unwrap();
        clear_due(&db);
        run_the_tag_index_migration(&db.conn());
        assert_eq!(tag_rows(&db), kept);
        assert_eq!(due(&db), ["gold", "tin"]);

        // A reshare of the tagged post marks its tags, by the trigger.
        clear_due(&db);
        reshare_on(&db, &jimmy, ore, alice.public(), now_ms());
        assert_eq!(due(&db), ["gold", "tin"]);
    }

    /// A database that has the tag index keeps it as it is through that
    /// migration: a row only this index has stays, and nothing is marked
    /// to look at again.
    #[test]
    fn the_tag_index_migration_leaves_an_index_that_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let alice = SecretKey::generate();
        store_note(&db, &alice, "@-gold @-tin ore", EARLIER);
        // Built again from the posts stored, this row would be gone.
        db.conn()
            .execute(
                "INSERT INTO post_tags (tag, post, actor, published_ms, shown)
                 VALUES ('only-here', 'a post', 'an actor', 1, 'Only-Here')",
                [],
            )
            .unwrap();
        let kept = tag_rows(&db);
        assert_eq!(kept.len(), 3, "{kept:?}");
        clear_due(&db);
        run_the_tag_index_migration(&db.conn());
        assert_eq!(tag_rows(&db), kept);
        assert!(due(&db).is_empty());
    }

    /// `key` reshares `post` (by `author`), signed `ms`.
    fn reshare_on(
        db: &Db,
        key: &SecretKey,
        post: ObjectId,
        author: PublicKey,
        ms: i64,
    ) -> ObjectId {
        let payload = Payload::Announce(osp_proto::Announce {
            actor: key.public(),
            object: post,
            object_actor: author,
            published: osp_proto::rfc3339_from_ms(ms as u64),
            hosting: false,
        });
        let obj = SignedObject::sign(key, &payload).unwrap();
        assert!(db.insert_object(&obj, &payload).unwrap());
        obj.id()
    }

    /// The due tags, without their marks' times.
    fn due(db: &Db) -> Vec<String> {
        let mut tags: Vec<String> = db.tags_due().unwrap().into_iter().map(|(t, _)| t).collect();
        tags.sort();
        tags
    }

    fn clear_due(db: &Db) {
        db.conn().execute_batch("DELETE FROM tags_due").unwrap();
    }

    /// ADR 0046 §3.2: one pair resharing each other ten times in a day, both
    /// ways, is one day of contact; a reshare of your own post isn't an act;
    /// and only posts with the tag count.
    #[test]
    fn a_pairs_reshares_in_one_day_weigh_as_one() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (alice, jimmy) = (SecretKey::generate(), SecretKey::generate());
        let now = now_ms();
        let hers: Vec<ObjectId> = (0..10)
            .map(|i| store_note(&db, &alice, &format!("@-gold nugget {i}"), EARLIER))
            .collect();
        let his = store_note(&db, &jimmy, "@-gold pan", EARLIER);
        let plain = store_note(&db, &alice, "no tag", EARLIER);
        for post in &hers {
            reshare_on(&db, &jimmy, *post, alice.public(), now - 1000);
        }
        reshare_on(&db, &alice, his, jimmy.public(), now - 2000);
        reshare_on(&db, &alice, hers[0], alice.public(), now - 3000);
        reshare_on(&db, &jimmy, plain, alice.public(), now - 4000);

        let links = db.tag_links("gold").unwrap();
        assert_eq!(links.len(), 1);
        let (a, b) = {
            let (x, y) = (alice.public().to_string(), jimmy.public().to_string());
            if x < y { (x, y) } else { (y, x) }
        };
        assert_eq!((links[0].a.clone(), links[0].b.clone()), (a, b));
        assert_eq!(links[0].days.len(), 1);
        assert!((links[0].weight - 1.0).abs() < 1e-9);
        assert!(db.tag_links("silver").unwrap().is_empty());
    }

    /// An act's weight halves in 14 days, and only the last 30 days count,
    /// today included.
    #[test]
    fn acts_fade_with_a_14_day_half_life_inside_30_days() {
        let today = 20_000;
        let at = |day: i64| day * DAY_MS + 3_600_000;
        let act = |day| ("a".to_string(), "b".to_string(), at(day));
        let weight = |days: &[i64]| {
            let links = tags::links_from_acts(days.iter().map(|&d| act(d)), today);
            links.first().map(|l| (l.weight, l.days.len()))
        };
        assert_eq!(weight(&[today]), Some((1.0, 1)));
        let (w, _) = weight(&[today - 14]).unwrap();
        assert!((w - 0.5).abs() < 1e-9);
        let (w, _) = weight(&[today - 28]).unwrap();
        assert!((w - 0.25).abs() < 1e-9);
        assert!(weight(&[today - 29]).is_some());
        assert_eq!(weight(&[today - 30]), None);
        assert_eq!(weight(&[today + 1]), None);
        let (w, days) = weight(&[today, today, today - 14, today - 30]).unwrap();
        assert_eq!(days, 2);
        assert!((w - 1.5).abs() < 1e-9);

        // The same through the database, with backdated reshares.
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let (alice, jimmy) = (SecretKey::generate(), SecretKey::generate());
        let post = store_note(&db, &alice, "@-gold", EARLIER);
        let now = now_ms();
        for back in [0, 14, 31] {
            reshare_on(&db, &jimmy, post, alice.public(), now - back * DAY_MS);
        }
        let links = tags::tag_links(&db.conn(), "gold", now).unwrap();
        assert_eq!(links[0].days.len(), 2);
        assert!((links[0].weight - 1.5).abs() < 1e-9);
        let links = tags::tag_links(&db.conn(), "gold", now + 14 * DAY_MS).unwrap();
        assert_eq!(links[0].days.len(), 2);
        assert!((links[0].weight - 0.75).abs() < 1e-9);
        assert!(
            tags::tag_links(&db.conn(), "gold", now + 30 * DAY_MS)
                .unwrap()
                .is_empty()
        );
    }

    /// A deleted reshare and a deleted or blocked post stop counting.
    #[test]
    fn removed_reshares_and_posts_leave_the_evidence() {
        use osp_proto::rpc::BlockTarget;
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let me = SecretKey::generate().public();
        let (alice, jimmy, kim) = (
            SecretKey::generate(),
            SecretKey::generate(),
            SecretKey::generate(),
        );
        let now = now_ms();
        let hers = store_note(&db, &alice, "@-gold", EARLIER);
        let his = store_note(&db, &jimmy, "@-gold", EARLIER);
        let shared = reshare_on(&db, &jimmy, hers, alice.public(), now);
        reshare_on(&db, &kim, his, jimmy.public(), now);
        reshare_on(&db, &kim, hers, alice.public(), now);
        assert_eq!(db.tag_links("gold").unwrap().len(), 3);

        let (delete, d) = signed_delete(&jimmy, shared);
        assert!(db.apply_delete(&delete, &d, false, &me).unwrap().is_some());
        assert_eq!(db.tag_links("gold").unwrap().len(), 2);
        db.block(&BlockTarget::Post { id: his }, &me).unwrap();
        assert_eq!(db.tag_links("gold").unwrap().len(), 1);
        db.block(
            &BlockTarget::Account {
                actor: kim.public(),
            },
            &me,
        )
        .unwrap();
        assert!(db.tag_links("gold").unwrap().is_empty());
    }

    /// Each change to a tag's evidence marks the tag, dated, and nothing else
    /// marks it: a tagged post stored or removed, a reshare of one stored or
    /// removed, and the original arriving after its reshare.
    #[test]
    fn changes_to_the_evidence_mark_their_tags() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let db = Db::open(&path).unwrap();
        let me = SecretKey::generate().public();
        let (alice, jimmy) = (SecretKey::generate(), SecretKey::generate());
        let now = now_ms();

        let (gold, gold_payload) = signed_note(&alice, "@-gold @-tin", EARLIER);
        assert!(db.insert_object(&gold, &gold_payload).unwrap());
        assert_eq!(due(&db), ["gold", "tin"]);
        assert!(
            db.tags_due()
                .unwrap()
                .iter()
                .all(|(_, since)| *since >= now)
        );

        clear_due(&db);
        store_note(&db, &alice, "no tag", EARLIER);
        let silver = store_note(&db, &alice, "@-silver", EARLIER);
        clear_due(&db);
        let shared = reshare_on(&db, &jimmy, gold.id(), alice.public(), now);
        assert_eq!(due(&db), ["gold", "tin"]);

        clear_due(&db);
        let (delete, d) = signed_delete(&jimmy, shared);
        assert!(db.apply_delete(&delete, &d, false, &me).unwrap().is_some());
        assert_eq!(due(&db), ["gold", "tin"]);

        clear_due(&db);
        let (delete, d) = signed_delete(&alice, silver);
        assert!(db.apply_delete(&delete, &d, false, &me).unwrap().is_some());
        assert_eq!(due(&db), ["silver"]);
        assert!(
            db.tags_due()
                .unwrap()
                .iter()
                .all(|(_, since)| *since >= now)
        );

        // A reshare before its original marks nothing; the original does.
        clear_due(&db);
        let (early, early_payload) = signed_note(&jimmy, "@-copper", EARLIER);
        reshare_on(&db, &alice, early.id(), jimmy.public(), now);
        assert!(due(&db).is_empty());
        assert!(db.insert_object(&early, &early_payload).unwrap());
        assert_eq!(due(&db), ["copper"]);
        assert_eq!(db.tag_links("copper").unwrap().len(), 1);

        // An index built again marks every tag in it.
        clear_due(&db);
        db.conn().execute_batch("DROP TABLE post_tags").unwrap();
        drop(db);
        let db = Db::open(&path).unwrap();
        assert_eq!(due(&db), ["copper", "gold", "tin"]);
    }

    /// ADR 0046 §3.3: a pass finds groups from real reshares and names them
    /// by their posts' spelling. A tag cut off after every seed, with its
    /// evidence changing in between, ends with the groups of an uncut run,
    /// and the daily marking looks at it again with its handles kept.
    #[test]
    fn a_pass_finds_groups_and_resumes_a_cut_off_tag() {
        use crate::groups::{Runner, find};
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let now = now_ms();
        let keys: Vec<SecretKey> = (0..8).map(|_| SecretKey::generate()).collect();
        let posts: Vec<ObjectId> = keys
            .iter()
            .map(|k| store_note(&db, k, "Panning @-Gold today", EARLIER))
            .collect();
        // Two groups of four, each resharing the others' posts on 3 days.
        for side in [0..4, 4..8] {
            for x in side.clone() {
                for y in side.clone().filter(|&y| y != x) {
                    for back in [1, 3, 6] {
                        reshare_on(
                            &db,
                            &keys[x],
                            posts[y],
                            keys[y].public(),
                            now - back * DAY_MS,
                        );
                    }
                }
            }
        }
        let mut runner = Runner::default();
        let mut cuts = 0;
        loop {
            let report = runner.pass(&db, &mut || true).unwrap();
            if !report.cut_off {
                assert_eq!(report.tags, 1);
                break;
            }
            cuts += 1;
            if cuts == 1 {
                reshare_on(&db, &keys[0], posts[4], keys[4].public(), now);
            }
        }
        assert!(cuts >= 2);
        let kept = db.tag_groups().unwrap();
        let uncut = find(tags::tag_links(&db.conn(), "gold", now_ms()).unwrap());
        assert_eq!(
            kept.iter().map(|g| &g.members).collect::<Vec<_>>(),
            uncut.iter().map(|c| &c.members).collect::<Vec<_>>()
        );
        assert_eq!(kept.len(), 2);
        assert!(
            kept.iter()
                .all(|g| g.suggested && g.shown == "Gold" && g.days == 3 && g.founders.len() == 4)
        );
        assert!(db.tags_due().unwrap().is_empty());

        let report = Runner::default().pass(&db, &mut || false).unwrap();
        assert_eq!(report.tags, 1);
        let again = db.tag_groups().unwrap();
        assert_eq!(
            again.iter().map(|g| g.handle).collect::<Vec<_>>(),
            kept.iter().map(|g| g.handle).collect::<Vec<_>>()
        );
    }

    /// Each side of a link knows whether their post was reshared.
    #[test]
    fn a_link_says_whose_posts_were_reshared() {
        let act = |x: &str, y: &str| (x.to_string(), y.to_string(), 20_000 * DAY_MS);
        let links = tags::links_from_acts([act("b", "a")], 20_000);
        assert!(links[0].a_reshared && !links[0].b_reshared);
        let links = tags::links_from_acts([act("a", "b"), act("b", "a")], 20_000);
        assert!(links[0].a_reshared && links[0].b_reshared);
    }

    /// Jimmy, found through a directory, reshares `post` on the day of
    /// `ms`: his whole listing, as `keep_found_with` takes it, signed by
    /// `signer` (his identity, or a key it certified).
    fn listed_reshare(
        db: &Db,
        jimmy: &SecretKey,
        signer: Option<&osp_proto::CertifiedKey>,
        post: &(SignedObject, Payload),
        ms: i64,
    ) -> ObjectId {
        let author = post.1.actor();
        let payload = Payload::Announce(osp_proto::Announce {
            actor: jimmy.public(),
            object: post.0.id(),
            object_actor: author,
            published: osp_proto::rfc3339_from_ms(ms as u64),
            hosting: false,
        });
        let announce = match signer {
            Some(key) => SignedObject::sign_certified(key, &payload).unwrap(),
            None => SignedObject::sign(jimmy, &payload).unwrap(),
        };
        let id = announce.id();
        let (person, profile) = signed_person(jimmy, "Jimmy", None);
        let reshare = FoundReshare {
            announce,
            announce_payload: payload,
            post: post.0.clone(),
            post_payload: post.1.clone(),
            hosting: false,
        };
        let directory = SecretKey::from_bytes(&[9; 32]).public();
        db.keep_found_with(&directory, &person, &profile, &[], &[reshare], now_ms())
            .unwrap();
        id
    }

    fn gold_days(db: &Db) -> usize {
        db.tag_links("gold")
            .unwrap()
            .first()
            .map_or(0, |l| l.days.len())
    }

    /// ADR 0046 §3.2a: Jimmy's listing moves on each day, holding only his
    /// newest reshare, and his earlier days still count, after a restart
    /// too. A delete removes its day, and a directory listing the deleted
    /// reshare again doesn't bring it back. His withdrawal from listings
    /// removes the rest.
    #[test]
    fn found_evidence_outlives_its_listing_but_not_a_delete_or_withdrawal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let db = Db::open(&path).unwrap();
        let me = SecretKey::generate().public();
        let (alice, jimmy) = (SecretKey::generate(), SecretKey::generate());
        let post = signed_note(&alice, "A nugget @-gold", EARLIER);
        let now = now_ms();
        let shared: Vec<ObjectId> = [2, 1, 0]
            .iter()
            .map(|back| listed_reshare(&db, &jimmy, None, &post, now - back * DAY_MS))
            .collect();
        assert!(db.get_object(&shared[0]).unwrap().is_none());
        assert!(db.get_object(&shared[2]).unwrap().is_some());
        assert_eq!(gold_days(&db), 3);
        let copies = db.evidence_copies().unwrap();
        assert!(copies.contains(&shared[0].to_string()) && copies.contains(&shared[1].to_string()));
        assert!(!copies.contains(&shared[2].to_string()));
        drop(db);
        let db = Db::open(&path).unwrap();
        assert_eq!(gold_days(&db), 3);

        let (delete, d) = signed_delete(&jimmy, shared[0]);
        assert!(db.apply_delete(&delete, &d, false, &me).unwrap().is_some());
        assert_eq!(gold_days(&db), 2);
        assert!(
            !db.evidence_copies()
                .unwrap()
                .contains(&shared[0].to_string())
        );
        // An outdated copy listed again: the tombstone keeps it out.
        let again = Payload::Announce(osp_proto::Announce {
            actor: jimmy.public(),
            object: post.0.id(),
            object_actor: alice.public(),
            published: osp_proto::rfc3339_from_ms((now - 2 * DAY_MS) as u64),
            hosting: false,
        });
        let old = SignedObject::sign(&jimmy, &again).unwrap();
        assert_eq!(old.id(), shared[0]);
        let (person, profile) = signed_person(&jimmy, "Jimmy", None);
        let reshare = FoundReshare {
            announce: old,
            announce_payload: again,
            post: post.0.clone(),
            post_payload: post.1.clone(),
            hosting: false,
        };
        let directory = SecretKey::from_bytes(&[9; 32]).public();
        db.keep_found_with(&directory, &person, &profile, &[], &[reshare], now_ms())
            .unwrap();
        assert_eq!(gold_days(&db), 2);

        db.found_person_withdrew(&jimmy.public(), now).unwrap();
        assert_eq!(gold_days(&db), 0);
        db.trim_evidence(&Default::default()).unwrap();
        assert!(db.evidence_copies().unwrap().is_empty());
    }

    /// Blocking someone, or a key of theirs being revoked, takes their kept
    /// evidence too, even where it's only a copy.
    #[test]
    fn kept_copies_go_with_a_block_or_a_revoked_key() {
        use osp_proto::rpc::BlockTarget;
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let me = SecretKey::generate().public();
        let (alice, jimmy, sam) = (
            SecretKey::generate(),
            SecretKey::generate(),
            SecretKey::generate(),
        );
        let stolen = osp_proto::CertifiedKey::certify(
            &jimmy,
            SecretKey::generate(),
            EARLIER.into(),
            EarlierKeys::Retired,
        )
        .unwrap();
        let post = signed_note(&alice, "@-gold", EARLIER);
        let now = now_ms();
        for back in [2, 1, 0] {
            listed_reshare(&db, &jimmy, Some(&stolen), &post, now - back * DAY_MS);
            listed_reshare(&db, &sam, None, &post, now - back * DAY_MS);
        }
        assert_eq!(db.tag_links("gold").unwrap().len(), 2);
        let before = osp_proto::parse_rfc3339_ms(LATER).unwrap();
        db.drop_revoked(&jimmy.public(), before, false).unwrap();
        let links = db.tag_links("gold").unwrap();
        assert_eq!(links.len(), 1);
        assert!(links[0].a == sam.public().to_string() || links[0].b == sam.public().to_string());

        db.block(
            &BlockTarget::Account {
                actor: alice.public(),
            },
            &me,
        )
        .unwrap();
        assert!(db.tag_links("gold").unwrap().is_empty());
        db.trim_evidence(&Default::default()).unwrap();
        assert!(db.evidence_copies().unwrap().is_empty());
    }

    /// Puts acts straight in the store: `n` by `resharer` under `tag`, one a
    /// day back from today, of made-up objects.
    fn acts(db: &Db, tag: &str, resharer: &str, n: i64) {
        let today = day_of(now_ms());
        for i in 0..n {
            db.conn()
                .execute(
                    "INSERT INTO tag_acts (tag, resharer, author, day, reshare, post)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        tag,
                        resharer,
                        format!("author{}", i / 29),
                        today - i % 29,
                        format!("{tag}{resharer}{i}r"),
                        format!("{tag}{resharer}{i}p")
                    ],
                )
                .unwrap();
        }
    }

    fn kept(db: &Db, tag: &str, resharer: &str) -> i64 {
        db.conn()
            .query_row(
                "SELECT COUNT(*) FROM tag_acts WHERE tag = ?1 AND resharer = ?2",
                params![tag, resharer],
                |row| row.get(0),
            )
            .unwrap()
    }

    /// A full store is shared out by tag, then by relationship: Mallory's
    /// 18 pairs of 29 days each under `@-gold` give up their days past the
    /// third first, then depth, while three prospectors keep three days each
    /// with their author, and `@-tin` keeps its share. Past a resharer's cap
    /// their oldest go, and acts outside the window go whatever the budget.
    #[test]
    fn a_full_store_is_shared_out_fairly() {
        use evidence::EvidenceLimits;
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        acts(&db, "gold", "mallory", 500);
        for p in ["pat", "pia", "pim"] {
            acts(&db, "gold", p, 10);
        }
        acts(&db, "tin", "tom", 50);
        let limits = EvidenceLimits {
            per_identity: 1_000,
            acts: 100,
            bytes: u64::MAX,
        };
        let trimmed = db.trim_evidence(&limits).unwrap();
        assert_eq!(trimmed.for_budget, 480);
        assert_eq!(kept(&db, "tin", "tom"), 50);
        let today = day_of(now_ms());
        for p in ["pat", "pia", "pim"] {
            let days: Vec<i64> = db
                .conn()
                .prepare("SELECT day FROM tag_acts WHERE resharer = ?1 ORDER BY day DESC")
                .unwrap()
                .query_map(params![p], |row| row.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            assert_eq!(days, [today, today - 1, today - 2]);
        }
        assert_eq!(kept(&db, "gold", "mallory"), 41);
        // Each of Mallory's pairs keeps at least its newest day but the one
        // with author0, who has links to the prospectors besides: both
        // keep other links, so that link goes before anyone's last.
        let pairs: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(DISTINCT author) FROM tag_acts WHERE resharer = 'mallory'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(pairs, 17);
        assert!(db.tags_due().unwrap().iter().any(|(t, _)| t == "gold"));

        // A resharer's cap, across tags.
        acts(&db, "silver", "tom", 30);
        let capped = EvidenceLimits {
            per_identity: 60,
            ..limits
        };
        assert_eq!(db.trim_evidence(&capped).unwrap().over_cap, 20);
        assert_eq!(kept(&db, "tin", "tom") + kept(&db, "silver", "tom"), 60);

        // The bytes too: a budget of 40 acts' records.
        let bytes = EvidenceLimits {
            per_identity: 1_000,
            acts: 1_000,
            bytes: 40 * evidence::ACT_BYTES,
        };
        db.trim_evidence(&bytes).unwrap();
        let (acts_left, _, used) = db.evidence_size().unwrap();
        let marks = db.evidence_marks().unwrap();
        assert!(used <= 40 * evidence::ACT_BYTES);
        // The marks count too.
        assert!(marks > 0);
        assert_eq!(
            used,
            acts_left as u64 * evidence::ACT_BYTES + marks as u64 * evidence::MARK_BYTES
        );

        // An act from before the window goes.
        let today = day_of(now_ms());
        db.conn()
            .execute(
                "INSERT INTO tag_acts VALUES ('gold', 'old', 'a', ?1, 'r', 'p')",
                params![today - tags::TAG_WINDOW_DAYS],
            )
            .unwrap();
        assert_eq!(db.trim_evidence(&bytes).unwrap().old, 1);
    }

    /// Checks the kept evidence's running totals against what it holds.
    fn totals_match(db: &Db) {
        let (acts, copies, bytes) = db.evidence_size().unwrap();
        let (real_acts, real_copies, signed, off): (i64, i64, i64, i64) = db
            .conn()
            .query_row(
                "SELECT (SELECT COUNT(*) FROM tag_acts), (SELECT COUNT(*) FROM tag_act_copies),
                        (SELECT COALESCE(SUM(LENGTH(CAST(signed AS BLOB))), 0)
                         FROM tag_act_copies),
                        (SELECT COUNT(*) FROM
                            (SELECT resharer, COUNT(*) AS n FROM tag_acts GROUP BY resharer) t
                            FULL JOIN tag_act_resharers r USING (resharer)
                         WHERE t.n IS NOT r.acts)
                        + (SELECT COUNT(*) FROM
                            (SELECT tag, resharer, COUNT(*) AS n FROM tag_acts
                             GROUP BY tag, resharer) t
                            FULL JOIN tag_act_counts c USING (tag, resharer)
                         WHERE t.n IS NOT c.acts)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            (acts as i64, copies as i64, off),
            (real_acts, real_copies, 0)
        );
        let marks: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM (SELECT tag, MIN(resharer, author) a, MAX(resharer, author) b
                 FROM tag_acts GROUP BY tag, a, b) p
                 JOIN tag_pairs_marked m USING (tag, a, b)",
                [],
                |row| row.get(0),
            )
            .unwrap();
        // Every mark is of a pair with an act.
        assert_eq!(marks as usize, db.evidence_marks().unwrap());
        assert_eq!(
            bytes,
            acts as u64 * evidence::ACT_BYTES
                + marks as u64 * evidence::MARK_BYTES
                + copies as u64 * evidence::COPY_BYTES
                + signed as u64
        );
    }

    /// The kept evidence's running totals follow every change: copies moving
    /// in, one whose object is held again, a delete, a block, and a trim too
    /// large for one transaction, which goes in batches.
    #[test]
    fn the_evidence_totals_follow_every_change() {
        use evidence::{EvidenceLimits, TRIM_BATCH};
        use osp_proto::rpc::BlockTarget;
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        let me = SecretKey::generate().public();
        let (alice, jimmy) = (SecretKey::generate(), SecretKey::generate());
        let post = signed_note(&alice, "A nugget @-gold", EARLIER);
        let now = now_ms();
        let shared: Vec<ObjectId> = [2, 1, 0]
            .iter()
            .map(|back| listed_reshare(&db, &jimmy, None, &post, now - back * DAY_MS))
            .collect();
        assert_eq!(db.evidence_copies().unwrap().len(), 2);
        totals_match(&db);

        // Jimmy's oldest reshare is held again: its copy goes.
        let json: String = db
            .conn()
            .query_row(
                "SELECT signed FROM tag_act_copies WHERE id = ?1",
                params![shared[0].to_string()],
                |row| row.get(0),
            )
            .unwrap();
        let obj: SignedObject = serde_json::from_str(&json).unwrap();
        let payload = obj.verify().unwrap();
        assert!(db.insert_object(&obj, &payload).unwrap());
        assert!(
            !db.evidence_copies()
                .unwrap()
                .contains(&shared[0].to_string())
        );
        assert_eq!(gold_days(&db), 3);
        totals_match(&db);

        let (delete, d) = signed_delete(&jimmy, shared[1]);
        assert!(db.apply_delete(&delete, &d, false, &me).unwrap().is_some());
        assert_eq!(gold_days(&db), 2);
        totals_match(&db);

        let n = 3 * TRIM_BATCH as i64 + 10;
        acts(&db, "tin", "tom", n);
        totals_match(&db);
        let trimmed = db
            .trim_evidence(&EvidenceLimits {
                per_identity: 1_000,
                acts: 12,
                bytes: u64::MAX,
            })
            .unwrap();
        // Tom's capped at 1,000, then down to 10 beside the 2 gold acts.
        let dropped = n as usize - 10;
        assert_eq!(trimmed.over_cap + trimmed.for_budget, dropped);
        assert_eq!(trimmed.batches, dropped / TRIM_BATCH + 1);
        assert_eq!(gold_days(&db), 2);
        totals_match(&db);

        db.block(
            &BlockTarget::Account {
                actor: alice.public(),
            },
            &me,
        )
        .unwrap();
        assert_eq!(gold_days(&db), 0);
        totals_match(&db);
        // Tom's acts stay; none of Alice's copies do.
        // Tom's 10 pairs keep their marks.
        assert_eq!(
            db.evidence_size().unwrap(),
            (10, 0, 10 * evidence::ACT_BYTES + 10 * evidence::MARK_BYTES)
        );
    }
}
