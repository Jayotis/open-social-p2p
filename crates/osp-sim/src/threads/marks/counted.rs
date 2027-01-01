//! What each reply of a run counts as on a node: whose part of the room
//! it's in there, and how many bytes it takes (ADR 0049, 6.0d). From these
//! the judge of what is stored again (`threads/again.rs`) adds up who held
//! how much when one reply went for another.
//!
//! Both are read from the reply itself, never from what a node made of it:
//!
//! - **Whose part:** by what its own basis shows, as the judge of credited
//!   work reads it through the register ([`credited::read_register`]). It's
//!   a member's if that is a recognized member at its date. Every other
//!   counts with the newcomers', a vouched newcomer's among them: words, on
//!   vouchers from one issuer.
//! - **How many bytes:** its signed record written out, as a node keeps it
//!   (`Rec::room_bytes`), and its text with the salt.
//!
//! **Corrected on 2026-12-31.** Until then any reply with a basis was taken
//! for a member's, and a record for the bytes of its payload. People were
//! held to have less than they did, and the formal round on a09eaca stopped
//! on its first world for four replies its nodes were right to store. Nor
//! was a vouched newcomer's reply looked at when it was stored again
//! (`docs/testing/p12-threads.md`).
//!
//! **What the run's files don't say isn't guessed** ([`Reply::known`]). Where
//! an exchange rests on it, the judge says that it can't tell. A register
//! made since then says both of every reply. One from before has no sizes:
//! they're measured in the same way, from the same signed records, in the
//! homes the run left.

use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result};
use osp_proto::{
    SignedObject,
    reply::{ReplyText, SALT_BYTES},
};
use rusqlite::OptionalExtension;

use super::{Did, Run, credited};
use crate::threads::{
    again::{Replies, Reply},
    seen::room_bytes,
};

/// The run's replies as a node counts them: those in the register, and the
/// flood's that no node stored. `did`: what the harness did, a copy's world
/// before it included. `read`: what stands behind the register's records.
pub(super) fn replies(run: &Run, did: &[Did], read: &credited::Read) -> Result<Replies> {
    // A reply's text beside its record: its salt and its words.
    let salt = ReplyText::new([0; SALT_BYTES], "").bytes() as u64;
    let texts: HashMap<&str, u64> = did
        .iter()
        .filter_map(|did| match did {
            Did::Replied {
                reply, text_bytes, ..
            } => Some((reply.as_str(), salt + *text_bytes as u64)),
            _ => None,
        })
        .collect();
    let measured = measured(run)?;
    let registered = run.recs.iter().filter(|r| r.kind == "reply").map(|r| {
        let record = r.room_bytes.or(measured.get(r.id.as_str()).copied());
        let record = record.map(u64::from);
        // The flood's own list says what record and text take together.
        let (record, text) = match run.flood.get(&r.id) {
            Some(f) => {
                let record = record.unwrap_or(f.bytes);
                (Some(record), Some(f.bytes.saturating_sub(record)))
            }
            None => (record, texts.get(r.id.as_str()).copied()),
        };
        let members = read.work.contains(&r.id);
        let stands = members || read.not_work.contains(&r.id);
        Reply {
            id: r.id.clone(),
            author: r.author.clone(),
            at_ms: r.published_ms,
            thread: r.thread.clone(),
            parent: r.parent.clone(),
            newcomers: !members,
            record: record.unwrap_or_else(|| u64::from(r.bytes)),
            text: text.unwrap_or(0),
            known: stands && record.is_some() && text.is_some(),
        }
    });
    let flood = run.flood.values().map(|f| Reply {
        id: f.id.clone(),
        author: f.author.clone(),
        at_ms: f.at_ms,
        thread: None,
        parent: f.parent.clone(),
        newcomers: true,
        record: f.bytes,
        text: 0,
        known: true,
    });
    let deletes = run.recs.iter().filter(|r| r.kind == "delete");
    Ok(Replies::new(
        registered.chain(flood),
        deletes.filter_map(|r| Some((r.id.clone(), r.names.clone()?, r.author.clone()))),
    ))
}

/// What each reply takes that a register from before 2026-12-31 gives no
/// size for: measured as the register does now, from the signed record in a
/// home of the run that still has it. The flood's own list has the flood's.
fn measured(run: &Run) -> Result<HashMap<&str, u32>> {
    let mut lacking: HashSet<&str> = run
        .recs
        .iter()
        .filter(|r| r.kind == "reply" && r.room_bytes.is_none())
        .map(|r| r.id.as_str())
        .filter(|id| !run.flood.contains_key(*id))
        .collect();
    let mut found = HashMap::new();
    for n in &run.nodes {
        if lacking.is_empty() {
            break;
        }
        let home = credited::home_of(&run.dir, &n.name);
        let Some(db) = home.filter(|db| !credited::waits_beside(db)) else {
            continue;
        };
        let conn = credited::opened_as_left(&db)?;
        let mut signed = conn.prepare("SELECT signed FROM community_records WHERE id = ?1")?;
        for id in lacking.clone() {
            let Some(json) = signed
                .query_row([id], |r| r.get::<_, String>(0))
                .optional()?
            else {
                continue;
            };
            let obj: SignedObject = serde_json::from_str(&json)
                .with_context(|| format!("the record {id} in {}", db.display()))?;
            // The record it's asked for as, by its own bytes.
            if obj.id().to_string() == id {
                found.insert(id, room_bytes(&obj)?);
                lacking.remove(id);
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;
    use osp_node::community::AskedAs;
    use osp_proto::{
        Payload,
        community::{CommunityBody, CommunityId, CommunityRecord, thread_id},
        object::CertifiedKey,
        standing::IssuerBasis,
        types::EarlierKeys,
    };

    use super::super::{Rec, reopened::tests::run};
    use super::*;
    use crate::threads::{
        DAY_MS, FILES, MINUTE_MS, NodeInfo, Role,
        again::{
            Followed, StoredAgain,
            tests::{Lines, PAST, STORED, id, why},
        },
        hostile::{FloodRec, Kind},
        seen::Register,
    };

    /// The founding record, and with it the community.
    const FOUNDED: u8 = 255;

    /// Kim and Lou founded Gardeners. Pam and Oto came later: Kim's node
    /// vouched for each on the first day and Lou's on the second. Ned and
    /// Nora are two of the flood's identities.
    const PEOPLE: [&str; 6] = ["Kim", "Lou", "Pam", "Oto", "Ned", "Nora"];

    fn key(who: &str) -> String {
        let n = PEOPLE.iter().position(|name| *name == who).unwrap() as u8;
        SecretKey::from_bytes(&[n + 1; 32]).public().to_string()
    }

    /// `issuer`'s voucher for `subject`.
    fn voucher(issuer: &str, subject: &str) -> u8 {
        240 + 2 * u8::from(subject == "Oto") + u8::from(issuer == "Lou")
    }

    /// Another voucher of Kim's for Pam: two of one issuer's.
    const KIMS_SECOND: u8 = 250;

    /// What one reply names and takes.
    #[derive(Debug, Clone, Copy)]
    struct Said {
        /// The vouchers its basis names: none, Kim's, or Kim's and Lou's.
        vouchers: usize,
        /// The bytes of its payload, and of its signed record written out.
        payload: u32,
        record: u32,
        /// Of its text, with the salt.
        text: u64,
        /// A member's reply is under it, which keeps it with the members'.
        answered: bool,
    }

    const fn said(vouchers: usize, payload: u32, record: u32, text: u64) -> Said {
        Said {
            vouchers,
            payload,
            record,
            text,
            answered: false,
        }
    }

    /// As the stopped world has them: a person's reaction to the post and
    /// one to a reply, and words on one voucher.
    const TO_THE_POST: Said = said(0, 468, 1301, 36);
    const TO_A_REPLY: Said = said(0, 544, 1403, 36);
    const WORDS: Said = said(1, 577, 1447, 332);
    /// The same on two vouchers: a recognized member's.
    const AS_A_MEMBER: Said = said(2, 654, 1550, 332);

    impl Said {
        const fn answered(self) -> Said {
            Said {
                answered: true,
                ..self
            }
        }

        fn saying(self, text: u64) -> Said {
            Said { text, ..self }
        }

        /// What it takes on a node.
        fn takes(self) -> u64 {
            u64::from(self.record) + self.text
        }
    }

    /// A reaction of the flood: 544 bytes of payload, 911 written out, and
    /// 36 of text.
    const FLOODS: u64 = 947;

    /// A run's register, the flood's list and what the harness wrote down,
    /// a reply at a time.
    #[derive(Clone, Default)]
    struct World {
        recs: Vec<Rec>,
        flood: HashMap<String, FloodRec>,
        did: Vec<Did>,
        /// The register gives no sizes: one from before 2026-12-31.
        older: bool,
    }

    impl World {
        fn new() -> World {
            let mut world = World::default();
            world.enters(FOUNDED, "fixture_founding", "Kim", 0);
            for (n, issuer, subject, day) in [
                (voucher("Kim", "Pam"), "Kim", "Pam", 1),
                (voucher("Lou", "Pam"), "Lou", "Pam", 2),
                (voucher("Kim", "Oto"), "Kim", "Oto", 1),
                (voucher("Lou", "Oto"), "Lou", "Oto", 2),
                (KIMS_SECOND, "Kim", "Pam", 2),
            ] {
                let v = world.enters(n, "membership_voucher", issuer, day * DAY_MS);
                v.founding = true;
                v.subject = Some(key(subject));
            }
            world
        }

        fn enters(&mut self, n: u8, kind: &str, by: &str, at: i64) -> &mut Rec {
            self.recs.push(Rec {
                id: id(n).to_string(),
                kind: kind.into(),
                author: key(by),
                published_ms: at,
                ..Rec::default()
            });
            self.recs.last_mut().unwrap()
        }

        /// Reply `n`, `n` minutes into the third day, under `under`.
        fn says(&mut self, n: u8, by: &str, said: Said, under: Option<u8>) -> &mut Self {
            let r = self.enters(n, "reply", by, 3 * DAY_MS + i64::from(n) * MINUTE_MS);
            r.thread = Some("tomatoes".into());
            r.parent = under.map(|p| id(p).to_string());
            r.founding = ["Kim", "Lou"].contains(&by);
            r.no_basis = said.vouchers == 0 && !r.founding;
            r.vouchers = ["Kim", "Lou"][..said.vouchers]
                .iter()
                .map(|issuer| id(voucher(issuer, by)).to_string())
                .collect();
            r.bytes = said.payload;
            r.room_bytes = Some(said.record);
            self.did.push(Did::Replied {
                node: by.into(),
                community: "Gardeners".into(),
                post: "tomatoes".into(),
                parent: under.map(|p| id(p).to_string()),
                reply: id(n).to_string(),
                words: said.vouchers > 0,
                text_bytes: said.text as usize - 32,
                at_ms: 0,
            });
            self
        }

        /// The same by one of the flood's.
        fn floods(&mut self, n: u8, by: &str) -> &mut Self {
            self.says(n, by, said(0, 544, 911, 36), None);
            self.did.pop();
            let list = FloodRec {
                id: id(n).to_string(),
                author: key(by),
                kind: Kind::Wide,
                day: 3,
                parent: None,
                bytes: FLOODS,
                at_ms: 3 * DAY_MS + i64::from(n) * MINUTE_MS,
                listed: true,
            };
            self.flood.insert(list.id.clone(), list);
            self
        }

        fn run(&self) -> Run {
            let nodes = PEOPLE[..4].iter().map(|name| NodeInfo {
                name: name.to_string(),
                community: "Gardeners".into(),
                identity: key(name),
                media: format!("{name}'s"),
                endpoints: Vec::new(),
                role: match *name {
                    "Kim" | "Lou" => Role::Member,
                    _ => Role::Newcomer,
                },
                joined_ms: 0,
            });
            let mut run = run(FILES, 9, nodes.collect(), self.recs.clone());
            let community = id(FOUNDED).to_string();
            for r in &mut run.recs {
                r.community = community.clone();
                r.room_bytes = r.room_bytes.filter(|_| !self.older);
            }
            run.community = [(community, "Gardeners".to_string())].into();
            run.flood = self.flood.clone();
            run
        }

        /// What the judge takes each reply for.
        fn replies(&self, run: &Run) -> Replies {
            let read = credited::read_register(
                &run.recs,
                &credited::founding_members(&run.nodes, &run.community),
                run.flood.keys().cloned(),
                std::iter::empty(),
            );
            replies(run, &self.did, &read).unwrap()
        }

        /// What it took each for until 2026-12-31: any with a basis for a
        /// member's, and a record for its payload.
        fn as_it_was(&self) -> Replies {
            let text = |r: &Rec| {
                self.did.iter().find_map(|did| match did {
                    Did::Replied {
                        reply, text_bytes, ..
                    } if *reply == r.id => Some(32 + *text_bytes as u64),
                    _ => None,
                })
            };
            let all = self.recs.iter().filter(|r| r.kind == "reply");
            let all = all.map(|r| Reply {
                id: r.id.clone(),
                author: r.author.clone(),
                at_ms: r.published_ms,
                thread: r.thread.clone(),
                parent: r.parent.clone(),
                newcomers: r.no_basis,
                record: r.bytes.into(),
                text: text(r).unwrap_or(FLOODS - u64::from(r.bytes)),
                known: true,
            });
            Replies::new(all, [])
        }

        /// What the judge says of a node's lines.
        fn judged(&self, lines: &Lines) -> Followed {
            lines.followed(&self.replies(&self.run()), &[])
        }
    }

    /// A node's lines up to where all of `held` is there and reply `n` is
    /// back at the door: it went for another's, and room for it came free
    /// and was taken since.
    fn back_at_the_door(held: impl IntoIterator<Item = u8>, n: u8, by: &str) -> Lines {
        let mut lines = Lines::default();
        lines.room(50_000).stored(n);
        for n in held {
            lines.stored(n);
        }
        lines
            .room(0)
            .goes(n, by, PAST, None)
            .room(5_000)
            .room(0)
            .tick();
        lines
    }

    /// The one miss of `f`, in its own words.
    fn miss(f: &Followed) -> &str {
        assert_eq!((f.misses.len(), f.unknown), (1, 0), "{:?}", f.misses);
        &f.misses[0].says
    }

    fn right(f: &Followed) {
        assert_eq!((f.misses.as_slice(), f.unknown), (&[][..], 0));
        assert_eq!(why(f), [(StoredAgain::RoomSince, 1)]);
    }

    /// The four replies that stopped the formal round on a09eaca, on its
    /// first world, to the byte. Four full nodes stored a reaction of the
    /// flood again, each in the place of one of Pam's or Oto's. By what the
    /// judge took their replies for, each held less than the reaction's
    /// author: the misses it reported, in its own words. By what the
    /// replies say, each held more, and the nodes were right.
    #[test]
    fn the_four_that_stopped_the_round_were_rightly_stored() {
        // By date. Pam wrote the last two once Kim's node had vouched for
        // her; those that a member answered count with the members'.
        let pams = [
            TO_A_REPLY,
            TO_THE_POST.answered(),
            TO_A_REPLY,
            TO_THE_POST,
            TO_THE_POST,
            TO_THE_POST.answered(),
            WORDS,
            said(1, 653, 1548, 454),
        ];
        let without_the_third: Vec<Said> = [&pams[..2], &pams[3..]].concat();
        let otos = [
            TO_A_REPLY.answered(),
            TO_THE_POST.answered(),
            TO_A_REPLY,
            TO_A_REPLY,
            TO_THE_POST,
            TO_A_REPLY.answered(),
            TO_A_REPLY,
            TO_A_REPLY,
            WORDS.saying(211).answered(),
            WORDS.saying(175),
            said(1, 653, 1548, 36).answered(),
            said(1, 653, 1548, 36),
            said(1, 653, 1548, 3737).answered(),
            WORDS.saying(36).answered(),
            said(1, 653, 1548, 337).answered(),
            said(1, 653, 1548, 967).answered(),
        ];
        for (node, who, held, gave, floods, was, holds, with_it) in [
            ("Alice's", "Pam", &pams[..], 0, 8, 2168, 9333, 8523),
            ("Hal's", "Pam", &without_the_third, 0, 7, 1588, 7894, 7576),
            ("Sol's", "Oto", &otos, 2, 7, 2824, 10_299, 7576),
            ("Tess's", "Pam", &without_the_third, 0, 7, 1588, 7894, 7576),
        ] {
            let mut world = World::new();
            let mut there = Vec::new();
            for (n, said) in (1..).zip(held) {
                world.says(n, who, *said, None);
                there.push(n);
                if said.answered {
                    world.says(100 + n, "Kim", AS_A_MEMBER, Some(n));
                    there.push(100 + n);
                }
            }
            let sum: u64 = held.iter().filter(|s| !s.answered).map(|s| s.takes()).sum();
            assert_eq!(sum, holds, "{node}");
            for n in 50..=50 + floods {
                world.floods(n, "Ned");
            }
            there.extend(51..=50 + floods);
            let mut lines = back_at_the_door(there, 50, "Ned");
            lines.comes(50, AskedAs::List, &[(1 + gave, who, PAST)], STORED);
            assert_eq!(
                miss(&lines.followed(&world.as_it_was(), &[])),
                format!(
                    "room had come free since, but it took the place of a reply of one who held {was} bytes, and its author held {with_it} with it"
                ),
                "{node}"
            );
            right(&world.judged(&lines));
        }
    }

    /// Pam, whom one member vouched for, on either side of an exchange.
    #[test]
    fn a_vouched_newcomer_gives_and_takes_as_any_newcomer_does() {
        // Hers goes for one of Ned's, who holds 4,735 bytes with it: three
        // of hers are more than that, and two are less.
        for (hers, says) in [(3, None), (2, Some((3558, 4735)))] {
            let mut world = World::new();
            (1..=hers).for_each(|n| _ = world.says(n, "Pam", WORDS, None));
            (50..=54).for_each(|n| _ = world.floods(n, "Ned"));
            let mut lines = back_at_the_door((1..=hers).chain(51..=54), 50, "Ned");
            lines.comes(50, AskedAs::List, &[(1, "Pam", PAST)], STORED);
            wrong_or_right(&world.judged(&lines), says);
        }
        // Ned's goes for one of hers. With two others of hers there she'd
        // hold more than his five, and with one less.
        for (others, says) in [(1, None), (2, Some((4735, 5337)))] {
            let mut world = World::new();
            (1..=1 + others).for_each(|n| _ = world.says(n, "Pam", WORDS, None));
            (50..=54).for_each(|n| _ = world.floods(n, "Ned"));
            let mut lines = back_at_the_door((2..=1 + others).chain(50..=54), 1, "Pam");
            lines.comes(1, AskedAs::List, &[(50, "Ned", PAST)], STORED);
            wrong_or_right(&world.judged(&lines), says);
            // Taken for a member's, hers wasn't looked at.
            let was = lines.followed(&world.as_it_was(), &[]);
            assert_eq!((was.misses.len(), why(&was)), (0, vec![]));
        }
        // And in Ned's place with no room come free since, whoever holds
        // more.
        let mut world = World::new();
        world.says(1, "Pam", WORDS, None);
        (50..=54).for_each(|n| _ = world.floods(n, "Ned"));
        let mut lines = Lines::default();
        lines.room(50_000);
        (1..=1).chain(50..=54).for_each(|n| _ = lines.stored(n));
        lines.room(0).goes(1, "Pam", PAST, None).tick();
        lines.comes(1, AskedAs::List, &[(50, "Ned", PAST)], STORED);
        let f = world.judged(&lines);
        assert!(miss(&f).contains("no room had come free since"));
    }

    /// `f` is right, or says that one held the first of `says` and gave for
    /// one who held the second with theirs.
    fn wrong_or_right(f: &Followed, says: Option<(u64, u64)>) {
        let Some((gave, with_it)) = says else {
            return right(f);
        };
        assert_eq!(
            miss(f),
            format!(
                "room had come free since, but it took the place of a reply of one who held {gave} bytes, and its author held {with_it} with it"
            )
        );
    }

    /// One person's replies, each by its own basis: a reaction, words on
    /// Kim's voucher, and words once Lou's node had vouched too. What Pam
    /// wrote as a member isn't among what she holds with the newcomers,
    /// whatever she wrote before, and nor is what a member answered.
    #[test]
    fn each_reply_of_one_person_counts_by_its_own_basis() {
        // 1,439 and 1,779 bytes, and twice 1,882 as a member.
        let hers = |world: &mut World| {
            world
                .says(1, "Pam", TO_A_REPLY, None)
                .says(2, "Pam", WORDS, None)
                .says(3, "Pam", AS_A_MEMBER, None)
                .says(4, "Pam", AS_A_MEMBER, None)
                .says(5, "Kim", AS_A_MEMBER, Some(2))
                .says(6, "Oto", WORDS, Some(50))
                .says(7, "Pam", AS_A_MEMBER, Some(50))
                .says(8, "Pam", WORDS, None);
            // Two vouchers, and one issuer.
            let named = &mut world.recs.last_mut().unwrap().vouchers;
            named.push(id(KIMS_SECOND).to_string());
        };
        // Ned's come to 2,841 with the last, or to 3,788.
        let mut world = World::new();
        hers(&mut world);
        (50..=53).for_each(|n| _ = world.floods(n, "Ned"));
        for (there, with_it, says) in [
            // All of hers but the member's: 3,218.
            (vec![1, 2, 3, 4], 2841, None),
            (vec![1, 2, 3, 4], 3788, Some((3218, 3788))),
            // Words on two vouchers from one issuer are a newcomer's.
            (vec![1, 3, 4, 8], 2841, None),
            (vec![1, 3, 4, 8], 3788, Some((3218, 3788))),
            // The words Kim answered are with the members' too.
            (vec![1, 2, 3, 4, 5], 2841, Some((1439, 2841))),
            // Oto's words under one of Ned's, on one voucher, keep his with
            // the newcomers'. Pam's as a member take it to the members'.
            (vec![1, 2, 3, 4, 6], 3788, Some((3218, 3788))),
            (vec![1, 2, 3, 4, 6, 7], 3788, None),
        ] {
            let neds = 50..50 + (with_it / FLOODS) as u8 - 1;
            let mut lines = back_at_the_door(there.into_iter().chain(neds), 53, "Ned");
            lines.comes(53, AskedAs::List, &[(1, "Pam", PAST)], STORED);
            wrong_or_right(&world.judged(&lines), says);
        }
    }

    /// At equal bytes whoever's reply comes gives, so an exchange with one
    /// who holds as much is wrong, and with one byte more it's right: with
    /// Pam on either side. Of two others who hold the same, either may give.
    #[test]
    fn equal_holdings_are_no_reason_to_give() {
        // Two of hers to the byte of Ned's five, 4,735.
        let words = |bytes: u64| WORDS.saying(bytes - u64::from(WORDS.record));
        for (hers, says) in [(4734, true), (4735, true), (4736, false)] {
            let mut world = World::new();
            world
                .says(1, "Pam", words(2367), None)
                .says(2, "Pam", words(hers - 2367), None);
            (50..=54).for_each(|n| _ = world.floods(n, "Ned"));
            let mut lines = back_at_the_door((1..=2).chain(51..=54), 50, "Ned");
            lines.comes(50, AskedAs::List, &[(1, "Pam", PAST)], STORED);
            wrong_or_right(&world.judged(&lines), says.then_some((hers, 4735)));
        }
        for (hers, says) in [(4734, false), (4735, true), (4736, true)] {
            let mut world = World::new();
            world
                .says(1, "Pam", words(2367), None)
                .says(2, "Pam", words(hers - 2367), None);
            (50..=54).for_each(|n| _ = world.floods(n, "Ned"));
            let mut lines = back_at_the_door([2, 50, 51, 52, 53, 54], 1, "Pam");
            lines.comes(1, AskedAs::List, &[(50, "Ned", PAST)], STORED);
            wrong_or_right(&world.judged(&lines), says.then_some((4735, hers)));
        }
        // Pam and Oto with 4,736 each, and Ned with 4,735.
        for (gives, by) in [(1, "Pam"), (3, "Oto")] {
            let mut world = World::new();
            for (n, who) in [(1, "Pam"), (2, "Pam"), (3, "Oto"), (4, "Oto")] {
                world.says(n, who, words(2368), None);
            }
            (50..=54).for_each(|n| _ = world.floods(n, "Ned"));
            let mut lines = back_at_the_door((1..=4).chain(51..=54), 50, "Ned");
            lines.comes(50, AskedAs::List, &[(gives, by, PAST)], STORED);
            right(&world.judged(&lines));
        }
    }

    /// A copy's node began with what it held in its world. Pam's three were
    /// there before the copy, and one of them goes for Ned's once it began:
    /// rightly, since they're more than his five. What went before isn't the
    /// copy's to judge.
    #[test]
    fn a_copys_node_begins_with_what_it_held() {
        let mut world = World::new();
        (1..=3).for_each(|n| _ = world.says(n, "Pam", WORDS, None));
        (50..=54).for_each(|n| _ = world.floods(n, "Ned"));
        let replies = world.replies(&world.run());
        let mut lines = back_at_the_door((1..=3).chain(51..=54), 50, "Ned");
        let began = lines.len();
        lines.comes(50, AskedAs::List, &[(1, "Pam", PAST)], STORED);
        let f = lines.followed_from(&replies, began);
        right(&f);
        assert_eq!((f.judged, f.traffic.stored), (1, 1));
        assert_eq!(f.holds[&key("Pam")], 2 * WORDS.takes());

        // By the copy's own lines nobody held anything before it. One of
        // Ned's that goes in the copy and comes back is no failure for that.
        let mut lines = Lines::default();
        lines.room(50_000);
        (1..=3).chain(51..=54).for_each(|n| _ = lines.stored(n));
        let began = lines.len();
        lines.stored(50).room(0).goes(50, "Ned", PAST, None);
        lines.room(5_000).room(0).tick();
        lines.comes(50, AskedAs::List, &[(1, "Pam", PAST)], STORED);
        right(&lines.followed_from(&replies, began));
        let alone = lines.alone_from(&replies, began);
        assert_eq!((alone.misses.len(), alone.unknown), (0, 1));
    }

    /// Where the files don't say what a reply of either counts as, the
    /// judge can't tell an exchange in order from another: it says so, and
    /// calls it neither right nor wrong. A failure that doesn't rest on it
    /// stays one.
    #[test]
    fn what_the_files_dont_say_is_not_guessed() {
        let mut world = World::new();
        world
            .says(1, "Pam", WORDS, None)
            .says(2, "Oto", WORDS, None);
        (50..=54).for_each(|n| _ = world.floods(n, "Ned"));
        let exchange = |came_free: bool| {
            let mut lines = Lines::default();
            lines.room(50_000);
            (1..=2).chain(50..=54).for_each(|n| _ = lines.stored(n));
            lines.room(0).goes(50, "Ned", PAST, None);
            if came_free {
                lines.room(5_000).room(0);
            }
            lines.tick();
            lines.comes(50, AskedAs::List, &[(1, "Pam", PAST)], STORED);
            lines
        };
        let known = world.judged(&exchange(true));
        assert!(miss(&known).contains("held 1779 bytes"));
        // Of what Pam wrote: no size in the register, nor a home that has
        // the record; a voucher the register never saw beside Kim's; and no
        // word of the harness's of its length.
        let mut no_size = world.clone();
        no_size.older = true;
        let mut unseen = world.clone();
        let hers = unseen.recs.iter_mut().find(|r| r.kind == "reply");
        hers.unwrap().vouchers.push(id(99).to_string());
        let mut unwritten = world.clone();
        unwritten.did.remove(0);
        for world in [no_size, unseen, unwritten] {
            let f = world.judged(&exchange(true));
            assert_eq!((f.misses.len(), f.unknown), (0, 1));
            assert_eq!(why(&f), [(StoredAgain::Unknown, 1)]);
            assert!(miss(&world.judged(&exchange(false))).contains("no room had come free"));
            // Hers in the place of one of Ned's: what she held isn't known,
            // nor so whether room had come free since for her.
            for came_free in [true, false] {
                let mut lines = Lines::default();
                lines.room(50_000);
                (1..=2).chain(50..=54).for_each(|n| _ = lines.stored(n));
                lines.room(0).goes(1, "Pam", PAST, None);
                if came_free {
                    lines.room(5_000).room(0);
                }
                lines.tick();
                lines.comes(1, AskedAs::List, &[(50, "Ned", PAST)], STORED);
                let f = world.judged(&lines);
                assert_eq!((f.misses.len(), f.unknown), (0, 1));
            }
            // Between two of whom all is known, it can tell.
            let mut lines = Lines::default();
            lines.room(50_000);
            lines.stored(51).stored(52);
            lines.room(0).goes(51, "Ned", PAST, None).room(5_000).tick();
            lines.stored(51);
            assert_eq!(world.judged(&lines).unknown, 0);
        }
    }

    /// Pam's words as her node signs them, with a key that her identity
    /// certified.
    fn signed_by_pam(at: &str) -> SignedObject {
        let pam = SecretKey::from_bytes(&[3; 32]);
        let key = SecretKey::from_bytes(&[33; 32]);
        let key = CertifiedKey::certify(&pam, key, at.into(), EarlierKeys::Retired).unwrap();
        let community = CommunityId::of_founding(id(FOUNDED));
        let record = CommunityRecord {
            actor: pam.public(),
            published: at.into(),
            community: Some(community),
            body: CommunityBody::Reply(osp_proto::reply::Reply {
                thread: thread_id(&community, &id(7)),
                parent: None,
                declaration: id(8),
                basis: Some(IssuerBasis::Vouchers {
                    vouchers: vec![id(voucher("Kim", "Pam"))],
                }),
                text: ReplyText::new([5; SALT_BYTES], "hello").hash().unwrap(),
                profile: false,
            }),
        };
        SignedObject::sign_certified(&key, &Payload::Community(record)).unwrap()
    }

    /// What a record takes is measured from the record as signed, with its
    /// signature and its key's certificate: as it's entered in the register,
    /// and for a register from before that was kept, from a home that still
    /// has it. What another record there says of itself counts for nothing.
    #[test]
    fn a_record_is_measured_as_signed_in_the_register_or_a_home() {
        let dir = tempfile::tempdir().unwrap();
        let hers = signed_by_pam("2026-12-31T12:00:00Z");
        let another = signed_by_pam("2026-12-31T12:00:01Z");
        let written_out = serde_json::to_string(&hers).unwrap();
        let mut register = Register::create(&dir.path().join("records.jsonl")).unwrap();
        register.enter(&hers.id(), &hers).unwrap();
        let entered = register.get(&hers.id()).unwrap().clone();
        let takes = written_out.len() as u32;
        assert_eq!(entered.room_bytes, Some(takes));
        // Three times its payload: the figure the judge had until then.
        assert_eq!(entered.bytes as usize, hers.payload_bytes().len());
        assert!(takes > 2 * entered.bytes, "{takes} and {}", entered.bytes);

        let mut run = World::new().run();
        run.dir = dir.path().into();
        run.recs = vec![entered];
        let sizes = |run: &Run| -> Vec<(String, u32)> {
            let sizes = measured(run).unwrap();
            sizes.iter().map(|(id, n)| (id.to_string(), *n)).collect()
        };
        assert_eq!(sizes(&run), []);
        run.recs[0].room_bytes = None;
        assert_eq!(sizes(&run), []);
        let id = hers.id().to_string();
        let home = |name: &str, signed: &str| {
            let dir = dir.path().join("homes").join(name);
            std::fs::create_dir_all(&dir).unwrap();
            let db = rusqlite::Connection::open(dir.join("osp.db")).unwrap();
            db.execute_batch("CREATE TABLE community_records (id TEXT PRIMARY KEY, signed TEXT)")
                .unwrap();
            db.execute(
                "INSERT INTO community_records (id, signed) VALUES (?1, ?2)",
                [&id, signed],
            )
            .unwrap();
        };
        // Kim's home has another record under its ID.
        home("kim", &serde_json::to_string(&another).unwrap());
        assert_eq!(sizes(&run), []);
        home("pam", &written_out);
        assert_eq!(sizes(&run), [(id.clone(), takes)]);
    }
}
