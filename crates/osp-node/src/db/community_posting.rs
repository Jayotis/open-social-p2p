//! A post that goes to communities (Doc 46, R4): what the node keeps of
//! where its owner asked for it, and by what name it says why it isn't there.
//!
//! What's asked of a post that's out is in `community_placing`, as since
//! stage 6.1. What's asked of one whose photos and videos are still on
//! their way, or being prepared, is with its upload until it has an ID: the
//! phone that sent it may be gone by then.

use std::fmt;

use anyhow::{Context, Result};
use osp_proto::{
    ObjectId, Payload, PublicKey, SignedObject,
    community::{CommunityId, thread_id},
    rpc::NotPlacedYet,
};
use rusqlite::params;

use super::{Db, UploadState, community_placements, community_threads::PostState};
use crate::uploads::UploadKey;

/// The migration for step 3 of stage 6.6.
///
/// `uploads.communities`: the communities an upload's post is for, as a list
/// in JSON; none for most. What the post of a finished upload says isn't
/// kept beside it any more, so what's there of earlier ones goes.
/// `community_placing.no_room`: a node with no room for its owner's own post
/// there tried to sign it, and goes on trying.
pub(super) const POSTING_STEP: &str = "
    ALTER TABLE uploads ADD COLUMN communities TEXT;
    UPDATE uploads SET content = '' WHERE state IN ('posted', 'failed');
    ALTER TABLE community_placing ADD COLUMN no_room INTEGER NOT NULL DEFAULT 0;
";

/// Why a post isn't placed: by name for the app, and in words for the
/// command line.
#[derive(Debug)]
pub(crate) struct NotPlaced {
    pub why: NotPlacedYet,
    words: &'static str,
}

impl NotPlaced {
    pub(crate) fn new(why: NotPlacedYet, words: &'static str) -> Self {
        Self { why, words }
    }

    /// Which one `e` is, if it's one.
    pub(crate) fn why(e: &anyhow::Error) -> Option<NotPlacedYet> {
        e.downcast_ref::<Self>().map(|n| n.why)
    }
}

impl fmt::Display for NotPlaced {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.words)
    }
}

impl std::error::Error for NotPlaced {}

/// The owner's post in one community, as far as it was placed there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stands {
    pub state: PostState,
    /// When its newest placement was signed.
    pub placed_ms: i64,
    /// A placement since it was last taken out is confirmed.
    pub confirmed: bool,
}

impl Db {
    /// Stores the owner's new post `obj`, puts it in the outbox, keeps the
    /// requests to place it in `communities`, and notes that the `upload` it
    /// came as is published: all of that, or nothing if the node stops. So no
    /// post is out twice, or held where followers never get it and its
    /// author can't delete it, or forgotten in a community it was for.
    ///
    /// A community the owner doesn't subscribe to any more is left out: what
    /// they asked for before they left isn't done if they come back.
    /// Returns the post's place in the outbox.
    pub(crate) fn publish_post(
        &self,
        obj: &SignedObject,
        payload: &Payload,
        communities: &[CommunityId],
        upload: Option<&UploadKey>,
        now: i64,
    ) -> Result<u64> {
        let id = obj.id();
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        super::insert_object(&tx, obj, payload, now, None)?;
        if let Payload::Note(note) = payload {
            super::declare_sizes(&tx, note, Some(&id))?;
        }
        tx.execute(
            "INSERT INTO outbox (id) VALUES (?1)",
            params![id.to_string()],
        )?;
        let seq = tx.last_insert_rowid() as u64;
        for community in communities {
            community_placements::ask_placing(&tx, community, &id, now)?;
        }
        if let Some((device, upload)) = upload {
            super::set_upload_state(&tx, device, upload, &UploadState::Posted(id), now)?;
        }
        tx.commit()?;
        Ok(seq)
    }

    /// The communities the owner asked for `post` to be in, or has placed it
    /// in, among those they subscribe to. None for most posts.
    pub(crate) fn communities_of(&self, post: &ObjectId) -> Result<Vec<CommunityId>> {
        let conn = self.conn();
        let subscribed: Vec<String> = conn
            .prepare_cached("SELECT community FROM community_subscriptions")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        // By the thread it starts there, which placements are found by.
        let mut there = conn.prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM community_placing
                            WHERE community = ?1 AND post = ?2)
                 OR EXISTS (SELECT 1 FROM community_placements
                            WHERE community = ?1 AND thread = ?3)",
        )?;
        let mut found = Vec::new();
        for c in subscribed {
            let community: CommunityId = c.parse().context("a stored community")?;
            let thread = thread_id(&community, post).to_string();
            if there.query_row(params![c, post.to_string(), thread], |r| r.get(0))? {
                found.push(community);
            }
        }
        Ok(found)
    }

    /// Whether this node had no room for the owner's placement of `post` in
    /// `community` when it last tried to sign it.
    pub(crate) fn placing_has_no_room(
        &self,
        community: &CommunityId,
        post: &ObjectId,
    ) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM community_placing
                                WHERE community = ?1 AND post = ?2 AND no_room)",
            )?
            .query_row(params![community.to_string(), post.to_string()], |r| {
                r.get(0)
            })?)
    }

    /// Notes whether there was room for it as this node tried to sign it.
    pub(crate) fn note_placing_room(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        no_room: bool,
    ) -> Result<()> {
        self.conn().execute(
            "UPDATE community_placing SET no_room = ?3
             WHERE community = ?1 AND post = ?2 AND no_room <> ?3",
            params![community.to_string(), post.to_string(), no_room],
        )?;
        Ok(())
    }

    /// Where `author`'s `post` stands in `community`, if it was ever placed
    /// there.
    pub(crate) fn stands_in(
        &self,
        community: &CommunityId,
        post: &ObjectId,
        author: &PublicKey,
    ) -> Result<Option<Stands>> {
        let Some(state) = self.post_state(community, post, author)? else {
            return Ok(None);
        };
        let theirs: Vec<_> = self
            .placements_of(community, post)?
            .into_iter()
            .filter(|p| p.author == *author)
            .collect();
        // Only what came since it was last taken out counts, and one that
        // was confirmed before then says nothing of now.
        let since = match state {
            PostState::Withdrawn | PostState::Deleted => None,
            _ => self.placed_since(community, post, author)?,
        };
        Ok(Some(Stands {
            state,
            placed_ms: theirs.iter().map(|p| p.published_ms).max().unwrap_or(0),
            confirmed: since
                .is_some_and(|run| theirs.iter().any(|p| p.confirmed && run.contains(&p.id))),
        }))
    }
}

#[cfg(test)]
mod tests {
    use osp_proto::{SecretKey, rpc::UploadId};

    use super::*;
    use crate::db::{
        community_placements::tests::{HOUR, at},
        community_replies::tests::{listening, talk},
        community_walk::tests::key,
        now_ms,
    };

    /// How many rows `table` has.
    fn rows(db: &Db, table: &str) -> i64 {
        db.conn()
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    /// Kim's post comes from her phone for Gardeners and for Birds, which she
    /// left while it was on its way. It's out with everything that belongs to
    /// it, and waits in Gardeners alone. And if any part of that can't be
    /// kept, none is: no post that her followers never get, or that's
    /// published a second time.
    #[test]
    fn a_post_is_out_with_all_that_belongs_to_it_or_not_at_all() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let kim: SecretKey = key(77);
        let (gardeners, birds) = (t.w.c, CommunityId::from_bytes([8; 32]));
        let (phone, upload) = (key(78).public(), UploadId::from_bytes([1; 32]));
        db.add_upload(
            &phone,
            &upload,
            "Tomatoes",
            &[],
            &[gardeners, birds],
            now_ms(),
        )
        .unwrap();
        let signed = crate::db::community_placements::tests::post(&kim, "Tomatoes", at(1) + HOUR);
        let payload = signed.verify().unwrap();
        let before = (
            rows(&db, "objects"),
            rows(&db, "outbox"),
            rows(&db, "community_placing"),
        );
        let publish = || {
            db.publish_post(
                &signed,
                &payload,
                &[gardeners, birds],
                Some(&(phone, upload)),
                now_ms(),
            )
        };

        // The last of it can't be written.
        db.conn()
            .execute_batch(
                "CREATE TRIGGER no_more BEFORE UPDATE ON uploads
                 BEGIN SELECT RAISE(ABORT, 'the disk is full'); END",
            )
            .unwrap();
        assert!(publish().is_err());
        assert_eq!(
            (
                rows(&db, "objects"),
                rows(&db, "outbox"),
                rows(&db, "community_placing")
            ),
            before
        );
        let row = db.upload(&phone, &upload).unwrap().unwrap();
        assert_eq!(row.state, UploadState::Receiving);
        assert_eq!(row.content, "Tomatoes");

        db.conn().execute_batch("DROP TRIGGER no_more").unwrap();
        publish().unwrap();
        let id = signed.id();
        assert!(db.outbox_object(&id).unwrap().is_some());
        assert_eq!(db.communities_of(&id).unwrap(), [gardeners]);
        assert!(db.placing_asked_at(&gardeners, &id).unwrap().is_some());
        assert!(db.placing_asked_at(&birds, &id).unwrap().is_none());
        let row = db.upload(&phone, &upload).unwrap().unwrap();
        assert_eq!(row.state, UploadState::Posted(id));
        assert_eq!(row.content, "", "the post has its words");
        // Somebody else's post there is in none of hers.
        assert_eq!(db.communities_of(&t.post.id()).unwrap(), [gardeners]);
        assert!(
            db.communities_of(&ObjectId::from_bytes([3; 32]))
                .unwrap()
                .is_empty()
        );
    }

    /// Why a placement waits is what was found when it was last tried.
    #[test]
    fn a_placement_without_room_is_noted_until_there_is() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let post = ObjectId::from_bytes([4; 32]);
        let no_room = || db.placing_has_no_room(&t.w.c, &post).unwrap();
        db.ask_placing(&t.w.c, &post, at(1)).unwrap();
        assert!(!no_room());
        db.note_placing_room(&t.w.c, &post, true).unwrap();
        assert!(no_room());
        db.note_placing_room(&t.w.c, &post, false).unwrap();
        assert!(!no_room());
        db.note_placing_room(&t.w.c, &post, true).unwrap();
        db.forget_placing(&t.w.c, &post).unwrap();
        assert!(!no_room());
    }

    /// A device discards an upload: whether or not the node had heard of it,
    /// it's kept as that, and nothing it said.
    #[test]
    fn a_discarded_upload_is_kept_as_that() {
        let t = talk();
        let (_dir, db) = listening(&t);
        let phone = key(78).public();
        let (known, unknown) = (UploadId::from_bytes([1; 32]), UploadId::from_bytes([2; 32]));
        db.add_upload(&phone, &known, "Tomatoes", &[], &[], now_ms())
            .unwrap();
        for id in [known, unknown] {
            db.discard_upload(&phone, &id, now_ms()).unwrap();
            let row = db.upload(&phone, &id).unwrap().unwrap();
            assert_eq!(
                row.state,
                UploadState::Failed(crate::db::DISCARDED.to_string())
            );
            assert_eq!(row.content, "");
        }
    }
}
