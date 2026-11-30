//! Communities (P12). Stage 2 (ADR 0045): records are checked and kept in
//! the community store (`db::community`), whoever they came from.

use anyhow::Result;
use iroh::EndpointId;
use osp_proto::{ObjectId, SignedObject};

use crate::{
    db::now_ms,
    node::{Core, Node},
};

/// What became of a community record that passed its checks so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Received {
    /// Checked and stored, with how many records waiting for it were
    /// checked and stored in turn.
    Stored { woke: usize },
    /// Already stored, or already waiting.
    Had,
    /// Waits for these, at most 20 minutes.
    Waiting { missing: Vec<ObjectId> },
    /// Would have waited, but too many records wait already. It isn't lost:
    /// it's offered again on the next sync.
    Dropped,
}

impl Core {
    /// Runs a community record through the checking path (ADR 0045 §2.3),
    /// as from `from`, or from the owner if none. Its signature is checked
    /// as any received object's, with the key's revocation.
    pub(crate) fn receive_community(
        &self,
        obj: &SignedObject,
        from: Option<EndpointId>,
    ) -> Result<Received> {
        self.db
            .receive_community(obj, from, now_ms(), |o| self.verify_received(o))
    }
}

impl Node {
    /// Runs a community record through the checking path, as if a peer
    /// sent it, or the owner if `from` is none. For tests, and the fixture
    /// command, until sync brings records (ADR 0045 §2.4).
    pub fn receive_community(
        &self,
        obj: &SignedObject,
        from: Option<EndpointId>,
    ) -> Result<Received> {
        self.core.receive_community(obj, from)
    }

    /// A stored community record, as it was signed.
    pub fn community_record(&self, id: &ObjectId) -> Result<Option<SignedObject>> {
        self.core.db.community_record(id)
    }

    /// A community's live records: neither deletes nor deleted, in the order
    /// this node stored them.
    pub fn community_live(&self, community: &osp_proto::CommunityId) -> Result<Vec<ObjectId>> {
        self.core.db.community_live(community)
    }
}
