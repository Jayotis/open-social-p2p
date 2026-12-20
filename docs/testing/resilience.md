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

**Expected again** in part 8 as written (the same two nodes) and part 10 (Kim's node, away from day 60 to day 95), both in the first batch of stage 5.6's remaining runs. Seen there, it is recorded here as the same finding, not a new one.

## Scenarios that send a node away for a prolonged time

| Scenario | Who is away | How its stage reads it | Here |
| --- | --- | --- | --- |
| Stage 5.6, part 8, as written and with no help for Mallory | Two issuers, days 42 to 72 | What their absence does to the others' standing is judged as written. Their own return is a resilience result | Finding 1 |
| Stage 5.6, part 10 | Kim, a Writer, days 60 to 95 | Her absence is how the world makes her standing lapse. "Lapse and return" is expected to read inconclusive on 599a3e0; the node tests carry the rule | Finding 1, when it runs |
