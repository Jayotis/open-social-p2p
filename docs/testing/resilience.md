# Prolonged time offline: resilience findings

A home node is network infrastructure that runs continuously ([ADR 0006](../decisions/0006-desktop-first-always-on-node.md#amendment-2026-12-20-continuous-operation-is-a-permanent-assumption)). A node switched off or cut off for weeks is a fault, tested apart from a stage's ordinary behaviour. This record keeps what such tests find, apart from the stages' results, as the maintainer decided on 2026-12-20:

- **A finding here doesn't hold up ordinary development** or a stage's acceptance. It is fixed in its turn, unless the design is also wrong for nodes that stay on, which makes it an ordinary finding.
- **No number of days divides ordinary from prolonged.** The maintainer accepted the assumption without one. A scenario says which kind of time offline it tests, and why. The interruptions of 1 day and of 7 days in stage 5.6 are ordinary, and the node must recover from them whole.
- **A stage's report keeps its marks as written.** Where a result rests on a node returning from prolonged time offline, the stage's report says so and the result is recorded here.

## Findings

### 1. A node back from 30 days away takes no further part

**Open.** Seen in stage 5.6, part 8 with no help for Mallory, seed 501, on 599a3e0 ([the run's results](p12-standing.md#part-8s-two-nodes-back-from-30-days-away)).

**What happened.** Two members' nodes, Philosophy-08 and Philosophy-09, were away from day 42 to day 72. They came back holding no community peer, and the other nodes had forgotten them. In the 48 days left they ran every round, and in none asked a peer for anything or were sent anything. At the end they held 184 and 190 posts, against 442 at the other nodes, no voucher, withdrawal or return, and showed all 14 people they knew as lapsed. The nodes away for 1 day and for 7 caught up whole.

**Likely cause, not yet shown by a test.** A node forgets a community peer that has served it no checked record for 14 days, and counts its own time away in those 14 days (`forget_quiet_peers` and `REACHABLE_FOR_MS` in `crates/osp-node/src/db/community_peers.rs`). So a node back from more than 14 days away forgets every peer in its first round, and its peers forgot it after 14 days. Community sync only pulls, so nothing brings them together again.

**In life:** a node switched off for more than about two weeks.

**What closing it takes:** a test at a node that shows it; a fix that lets a node back from a long absence find the community again, through a peer it knew, its contact or the directory; and a scenario of its own that sends a node away for 15, 30 and 60 days and judges whether it takes part again.

**Seen again on 2026-12-20,** as expected, in the first batch of stage 5.6's remaining runs, seed 501, on 599a3e0 ([the batch's results](p12-standing.md#batch-1-results-2026-12-20)). The same finding, not a new one:

- **Part 8 as written.** The same two nodes, away from day 42 to day 72, did the same: in the 48 days left they asked no peer for anything and were sent nothing, and at the end held 184 and 190 posts against 442 at the other nodes, no voucher, withdrawal or return, and showed all 14 people they knew as lapsed. The nodes away for 1 day and for 7 caught up whole: Philosophy-04, away 1 day, received 1,131 records and credited 301 days from day 72.
- **Part 10.** Kim's node, Philosophy-01, away from day 60 to day 95, did the same in its 25 days back: it walked the vouchers it held every round and asked no peer for anything. At the end it held 250 posts against 470 at the other nodes, none of the vouchers signed for Kim while she was away and neither of Jo's withdrawal and return, and showed all 17 people it knew as lapsed, Kim among them, while every other node held her a Writer to day 112's end. The world's "lapse and return" read inconclusive, but for its precondition, before her return was read: her standing hadn't lapsed at any node while she was away.

**Seen again on 2026-12-21,** in part 8 as written on seeds 601 and 701, on 599a3e0 ([seed 601](p12-standing.md#batch-3-seed-601-2026-12-21), [seed 701](p12-standing.md#batch-4-seed-701-2026-12-21)). The same finding, and on seed 701 it reached two members who had chosen to leave and come back:

- **Seed 601.** The same two nodes did the same as on seed 501: from the day they came back, they asked no peer for anything.
- **Seed 701: members who came back were cut off through their contact.** A member who subscribes again does it through one contact, a member online that the world picks at random. On seeds 501 and 601 each contact was a node in ordinary use, and the member's node went back to asking 15 peers. On seed 701, both members who came back drew one of the two cut-off nodes as their contact:
  - Philosophy-01 left on day 60 and came back on day 75 through Philosophy-08.
  - Philosophy-02 left on day 60 and came back on day 100 through Philosophy-09.
  - **Each member's node pulled only from its contact from then on.** Neither cut-off node had a peer to refer it to. Philosophy-01's node and Philosophy-08 asked only each other, 57 and 55 times to day 120. Philosophy-02's node and Philosophy-09 did the same, 32 and 24 times.
  - **Others still pulled from Philosophy-01, but that doesn't make them its peers.** 15 other nodes went on pulling from Philosophy-01's node, about once a day each: 687 requests from day 75, every record asked for came. Being asked doesn't add the asker to a node's peers, and a node takes in only what it pulls, so this brought Philosophy-01's node nothing. Nobody but Philosophy-09 asked Philosophy-02's node.
  - **The member couldn't see their own standing.** From day 75 to day 119, Philosophy-01's own node and Philosophy-08 showed Philosophy-01 as lapsed at every day's end, though the signed records gave standing and the other 14 nodes holding the return showed a member. That makes 89 views, counted in the part's report as "not one though they do". No mark counts them as failures.
  - **"Lapses come back" read inconclusive, because the work it needs couldn't happen.** On seeds 501 and 601 that case was Philosophy-02 coming back on day 100: on seed 501 they earned standing again by day 107, on seed 601 by day 112. On seed 701, Philosophy-02's node could work only with Philosophy-09.
  - **The cut-off nodes partly recovered.** Through the members, Philosophy-08 and Philosophy-09 took in records again: about one request a day each, from the day their member came back.
- **Why this is filed here.** The members' nodes stayed on: they were cut off only because the one contact each drew was a node back from a prolonged absence. Through a contact in ordinary use, the same return works, as on seeds 501 and 601. The fix this finding needs, a node that finds the community again through a peer it knew, its contact or the directory, would have brought the contact back too. It should also cover a node whose only peers are themselves cut off, so that a member coming back isn't held to one contact's view. One way is to let the nodes that pull from it count as peers it may try. That's the lead developer's reading. The maintainer may judge it an ordinary finding instead.

## Scenarios that send a node away for a prolonged time

| Scenario | Who is away | How its stage reads it | Here |
| --- | --- | --- | --- |
| Stage 5.6, part 8, as written and with no help for Mallory | Two issuers, days 42 to 72 | What their absence does to the others' standing is judged as written. Their own return is a resilience result | Finding 1, in both, on seed 501; in part 8 as written on seeds 601 and 701, and on seed 701 it reached two members who came back through a cut-off node |
| Stage 5.6, part 10 | Kim, a Writer, days 60 to 95 | Her absence is how the world makes her standing lapse. On seed 501 it didn't lapse while she was away, since members renew vouchers for a leaver from their earlier work, so "lapse and return" read inconclusive before her return was read; the node tests carry the rule | Finding 1, seen 2026-12-20 |
