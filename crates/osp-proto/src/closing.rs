//! Closing a thread and opening it again (ADR 0049, 6.3; change 16).
//!
//! A moderator closes a thread with a [`ThreadClosure`] and reopens it
//! with a [`ThreadReopening`], in the moderation scope. In stage 6 a
//! moderator is a founder, as in stage 5; stage 10 brings the full rules.
//!
//! **The cut is the closure's own signed date.** A reply dated before it
//! is in, on every node, whenever it arrives. A reply dated at or after
//! it is out, on every node, until a reopening: a node that took one
//! before it heard of the closure lets it go when the closure comes.
//!
//! **The history is read from the records alone,** the way ADR 0048
//! reads leaving and rejoining ([`crate::standing::chain_of`]). A closure
//! that names nothing starts the chain. Each link after it names the one
//! before, is of the other kind, and is dated later. Where two links name
//! the same one, or two closures name nothing, the lowest ID counts; the
//! other counts for nothing, and so does whatever names it. Any moderator
//! may write the next link. So nodes that hold the same records hold the
//! same thread, whatever order the records came in.
//!
//! What this trusts is the signed date, which a moderator can set back:
//! a stated limit of ADR 0049, and stage 10's to act on.

use anyhow::Result;
use iroh_base::PublicKey;
use serde::{Deserialize, Serialize};

use crate::community::{CommunityBody, CommunityRecord, ThreadId};
use crate::object::ObjectId;
use crate::standing;

/// A moderator closes `thread` from this record's date on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadClosure {
    pub thread: ThreadId,
    /// The reopening this closure follows, if the thread was closed
    /// before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<ObjectId>,
}

/// A moderator reopens the thread `closure` closed, from this record's
/// date on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadReopening {
    pub closure: ObjectId,
}

/// Field checks that need only the record itself.
pub(crate) fn check_record(record: &CommunityRecord) -> Result<()> {
    if matches!(
        record.body,
        CommunityBody::ThreadClosure(_) | CommunityBody::ThreadReopening(_)
    ) {
        crate::governance::parse_time(&record.published, "`published`")?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClosingKind {
    Closure,
    Reopening,
}

/// A closure or a reopening, as the chain reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosingLink {
    pub id: ObjectId,
    /// The moderator who signed it. The chain doesn't read it: any
    /// moderator writes the next link.
    pub author: PublicKey,
    /// From the signed record, never clamped to when a node got it.
    pub published_ms: i64,
    pub kind: ClosingKind,
    /// A closure's `after`, or the closure a reopening names.
    pub names: Option<ObjectId>,
    /// The thread a closure names. A reopening says only which closure.
    pub thread: Option<ThreadId>,
}

impl ClosingLink {
    /// The link `record` is, if it's a closure or a reopening.
    pub fn of(id: ObjectId, record: &CommunityRecord) -> Option<Self> {
        let (kind, names, thread) = match &record.body {
            CommunityBody::ThreadClosure(c) => (ClosingKind::Closure, c.after, Some(c.thread)),
            CommunityBody::ThreadReopening(r) => (ClosingKind::Reopening, Some(r.closure), None),
            _ => return None,
        };
        Some(Self {
            id,
            author: record.actor,
            published_ms: crate::parse_rfc3339_ms(&record.published)?,
            kind,
            names,
            thread,
        })
    }

    /// Whether it may follow `named`, the link it names: of the other
    /// kind, dated later, and a closure of the thread the reopening it
    /// names belongs to, which the caller knows as `thread`.
    pub fn follows(&self, named: &ClosingLink) -> bool {
        self.names == Some(named.id)
            && self.kind != named.kind
            && self.published_ms > named.published_ms
    }
}

/// A thread's chain of closures and reopenings among `links`, which the
/// caller gives for one thread: a closure naming nothing starts it, each
/// link follows the one before, and at a fork the lowest ID counts.
pub fn chain(links: &[ClosingLink]) -> Vec<ClosingLink> {
    standing::chain_of(
        links,
        |l| l.id,
        |l| l.kind == ClosingKind::Closure && l.names.is_none(),
        ClosingLink::follows,
        usize::MAX,
    )
}

/// Whether a reply dated `t` is out by `chain`: the last link dated at or
/// before it is a closure. That's the whole rule (6.3).
pub fn closed_at(chain: &[ClosingLink], t: i64) -> bool {
    chain
        .iter()
        .rev()
        .find(|l| l.published_ms <= t)
        .is_some_and(|l| l.kind == ClosingKind::Closure)
}

/// The spans of time `chain` closes, each from a closure's date up to the
/// reopening that follows it, or with no end.
pub fn closed_spans(chain: &[ClosingLink]) -> Vec<(i64, Option<i64>)> {
    let mut spans = Vec::new();
    for (i, l) in chain.iter().enumerate() {
        if l.kind == ClosingKind::Closure {
            spans.push((l.published_ms, chain.get(i + 1).map(|r| r.published_ms)));
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use iroh_base::SecretKey;

    use super::*;
    use crate::community::CommunityId;

    const T0: i64 = 1_800_000_000_000;
    const HOUR: i64 = 60 * 60 * 1000;

    fn key(byte: u8) -> SecretKey {
        SecretKey::from_bytes(&[byte; 32])
    }

    fn id(n: u8) -> ObjectId {
        ObjectId::from_bytes([n; 32])
    }

    fn thread() -> ThreadId {
        ThreadId::from_bytes([9; 32])
    }

    fn link(n: u8, by: u8, at: i64, body: CommunityBody) -> ClosingLink {
        let record = CommunityRecord {
            actor: key(by).public(),
            published: crate::rfc3339_from_ms(at as u64),
            community: Some(CommunityId::from_bytes([7; 32])),
            body,
        };
        ClosingLink::of(id(n), &record).unwrap()
    }

    fn closure(n: u8, by: u8, at: i64, after: Option<u8>) -> ClosingLink {
        let body = CommunityBody::ThreadClosure(ThreadClosure {
            thread: thread(),
            after: after.map(id),
        });
        link(n, by, at, body)
    }

    fn reopening(n: u8, by: u8, at: i64, closure: u8) -> ClosingLink {
        let body = CommunityBody::ThreadReopening(ThreadReopening {
            closure: id(closure),
        });
        link(n, by, at, body)
    }

    fn ids(chain: &[ClosingLink]) -> Vec<ObjectId> {
        chain.iter().map(|l| l.id).collect()
    }

    /// Every order the links can come in gives the same chain.
    fn every_order(links: &[ClosingLink]) -> Vec<ObjectId> {
        let first = ids(&chain(links));
        let mut order: Vec<usize> = (0..links.len()).collect();
        // Heap's algorithm, written out: a handful of links at most.
        fn permute(k: usize, order: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
            if k <= 1 {
                out.push(order.clone());
                return;
            }
            for i in 0..k {
                permute(k - 1, order, out);
                let j = if k.is_multiple_of(2) { i } else { 0 };
                order.swap(j, k - 1);
            }
        }
        let mut all = Vec::new();
        permute(links.len(), &mut order, &mut all);
        for order in all {
            let shuffled: Vec<ClosingLink> = order.iter().map(|i| links[*i].clone()).collect();
            assert_eq!(ids(&chain(&shuffled)), first, "{order:?}");
        }
        first
    }

    /// A closure, a reopening and a second closure, by two moderators:
    /// replies are out from each closure to the reopening after it, and
    /// the same in every order of arrival.
    #[test]
    fn a_closure_a_reopening_and_a_second_closure_read_the_same_in_every_order() {
        let links = [
            closure(1, 1, T0, None),
            reopening(2, 2, T0 + 2 * HOUR, 1),
            closure(3, 1, T0 + 5 * HOUR, Some(2)),
        ];
        let read = every_order(&links);
        assert_eq!(read, [id(1), id(2), id(3)]);
        let c = chain(&links);
        assert!(!closed_at(&c, T0 - 1));
        // The closure's own date is the cut: at it, out.
        assert!(closed_at(&c, T0));
        assert!(closed_at(&c, T0 + HOUR));
        assert!(!closed_at(&c, T0 + 2 * HOUR));
        assert!(!closed_at(&c, T0 + 4 * HOUR));
        assert!(closed_at(&c, T0 + 5 * HOUR));
        assert!(closed_at(&c, T0 + 500 * HOUR));
        assert_eq!(
            closed_spans(&c),
            [(T0, Some(T0 + 2 * HOUR)), (T0 + 5 * HOUR, None)]
        );
    }

    /// Of two closures made at once the lowest ID counts, and what names
    /// the other counts for nothing.
    #[test]
    fn of_two_closures_made_at_once_the_lowest_id_counts() {
        let links = [
            closure(4, 1, T0 + HOUR, None),
            closure(2, 2, T0 + 3 * HOUR, None),
            // Reopens the one that doesn't count: nothing.
            reopening(1, 1, T0 + 2 * HOUR, 4),
        ];
        assert_eq!(every_order(&links), [id(2)]);
        let c = chain(&links);
        assert!(!closed_at(&c, T0 + 2 * HOUR));
        assert!(closed_at(&c, T0 + 3 * HOUR));
        // Two reopenings of one closure: the lowest ID again.
        let links = [
            closure(5, 1, T0, None),
            reopening(7, 1, T0 + HOUR, 5),
            reopening(6, 2, T0 + 2 * HOUR, 5),
            closure(8, 1, T0 + 3 * HOUR, Some(7)),
        ];
        assert_eq!(every_order(&links), [id(5), id(6)]);
    }

    /// A link dated at or before the one it names, or of the same kind,
    /// follows nothing; and a reopening starts no chain.
    #[test]
    fn a_link_follows_only_the_other_kind_dated_before_it() {
        let links = [
            closure(1, 1, T0, None),
            reopening(2, 1, T0, 1),
            reopening(3, 1, T0 - HOUR, 1),
        ];
        assert_eq!(every_order(&links), [id(1)]);
        let links = [closure(1, 1, T0, None), closure(2, 1, T0 + HOUR, Some(1))];
        assert_eq!(every_order(&links), [id(1)]);
        assert!(chain(&[reopening(2, 1, T0, 1)]).is_empty());
    }
}
