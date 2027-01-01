//! For the simulator only (`sim`): every community record the nodes of a
//! world store, taken as they store it.
//!
//! The harness writes each community record down with what it names, so
//! that its judge can say what stands behind a day's work without asking
//! a node (`docs/testing/p12-threads.md`, "Before formal acceptance"). It
//! read them from what its nodes held at a day's end, and never saw one
//! that had come and gone by then. A placement keeps four receipts, the
//! lowest IDs (ADR 0049, 6.1), so a receipt often gives its place to
//! another within the hour. A credited day may rest on that very receipt.
//!
//! A world gives all its nodes the same `StoredRecords`
//! (`SimSettings::stored_records`). It keeps each record once, the first
//! time any of them stores it, until the harness takes it. A record that
//! was refused, waits, or was undone with its transaction was never
//! stored, and isn't here.
//!
//! No node without the feature has the code, and a node behaves the same
//! with it or without.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex, PoisonError},
};

use osp_proto::{ObjectId, SignedObject};

use super::Db;

/// The records a world's nodes stored, each once.
#[derive(Debug, Default)]
pub struct StoredRecords(Mutex<Kept>);

#[derive(Debug, Default)]
struct Kept {
    seen: HashSet<ObjectId>,
    new: Vec<SignedObject>,
}

impl StoredRecords {
    fn note(&self, id: &ObjectId, obj: &SignedObject) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.seen.insert(*id) {
            kept.new.push(obj.clone());
        }
    }

    /// Those stored for the first time since the last call, in the order
    /// they were.
    pub fn take(&self) -> Vec<SignedObject> {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut kept.new)
    }
}

impl Db {
    /// Every community record this node stores from now on goes to `to`
    /// as well: set once, as the node starts.
    pub(crate) fn note_stored_in(&self, to: Arc<StoredRecords>) {
        let _ = self.stored.set(to);
    }

    /// The record `id` was stored: called once its transaction is
    /// committed.
    pub(super) fn note_stored(&self, id: &ObjectId, obj: &SignedObject) {
        if let Some(to) = self.stored.get() {
            to.note(id, obj);
        }
    }
}
