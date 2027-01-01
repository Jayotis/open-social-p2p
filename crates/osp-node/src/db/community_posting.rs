//! A post that goes to communities (Doc 46, R4): what the node keeps of
//! where its owner asked for it, and by what name it says why it isn't there.
//!
//! What's asked of a post that's out is in `community_placing`, as since
//! stage 6.1. What's asked of one whose photos and videos are still on
//! their way, or being prepared, is with its upload until it has an ID: the
//! phone that sent it may be gone by then.

use std::fmt;

use anyhow::Result;
use osp_proto::{ObjectId, PublicKey, community::CommunityId, rpc::NotPlacedYet};

use super::{Db, community_threads::PostState};

/// The migration for step 3 of stage 6.6: the communities an upload's post
/// is for, as a list in JSON; none for most.
pub(super) const POSTING_STEP: &str = "
    ALTER TABLE uploads ADD COLUMN communities TEXT;
";

/// Why a post isn't placed: by name for the app, and in words for the
/// command line.
#[derive(Debug)]
pub(crate) struct NotPlaced {
    pub why: NotPlacedYet,
    words: &'static str,
}

impl NotPlaced {
    pub(super) fn new(why: NotPlacedYet, words: &'static str) -> Self {
        Self { why, words }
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
