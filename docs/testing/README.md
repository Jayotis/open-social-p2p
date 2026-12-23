# How OSP is tested

The other files in this directory are records: what was run, on what, and what came of it, misses included. This one says how testing is organized, so that a new test or a new mark goes where it gives the best evidence for the least time.

**Status:** adopted by the maintainer on 2026-12-19, after a review of stage 5.6's size trial ([the trial](p12-standing.md#the-size-trial-part-1-seed-501-2026-12-19)). It extends the tiers of 2026-12-12 (node tests, small worlds, scaling worlds, formal runs at milestones) with two kinds of test the project didn't have and one rule about which tier carries a mark.

## Why tiers

Before this, a rule of the protocol was mostly tested by running whole networks: real nodes on a simulated network, a round every 3 minutes of test clock, for up to 120 test days. That is the only way to see what ordinary traffic does. It is also the slowest way to learn anything else. Stage 5.6's first world took 5.7 hours and 50 hours of CPU time, and the plan had 66 of them. In the same week, two defects that grow with the size of a node's database were each found by a long run going wrong, when a test of a few seconds would have shown either. A third, that a node new to an old community never proved anyone's membership, was found the other way round: by the first generated history written for a scale test, in under a minute, after 120 test days of 40 nodes hadn't shown it ([the results](p12-standing.md#a-newcomer-to-an-old-community-found-by-a-generated-history-and-fixed)).

So each kind of question goes to the cheapest test that can settle it.

## The four tiers

| Tier | What runs | What only it can show | How long | When |
| --- | --- | --- | --- | --- |
| 1. Rules | The protocol's rules as plain functions (`osp-proto`): no node, no database, no network. Unit tests, and **property tests**: the test makes thousands of random inputs from a seed and checks that a rule holds for every one | That a rule holds for every input, not only the ones someone thought of | Milliseconds to seconds | Every commit |
| 2. One node | A real node with its database (or two, one catching up from the other), taking records through the same checking path a peer's records take. Its history can be **generated**: months of signed records made in seconds and fed to it, without living them 3 minutes at a time. **Scale tests** are here too: the same round on a small and a large history, with the database's work counted | That the node applies the rules to what it stores; that a long history gives the right answer; that a round's cost doesn't grow with the history held ([ADR 0052](../decisions/0052-rounds-dont-read-history.md)) | Seconds to a few minutes | Every commit |
| 3. Small worlds | A few real nodes (3 to about 50) on the simulated network for a few test days | That the parts fit together: records reach nodes, nodes agree, a harness measures what it says it measures | Minutes each | Every commit |
| 4. Measured worlds | Whole communities for up to 120 test days, from one binary that doesn't change during the series, with marks written before the run | What ordinary traffic does over time: whether everyone gets a fair chance, what a strategy gains, how long things take to spread, what a node's work costs as its world ages | Hours each | At milestones, never in CI |

## Which tier carries a mark

A mark is a result decided in advance: what a run must show to pass.

- **A rule-level mark** says something never happens, or always happens, at any node: "two nodes with the same records give the same answer", "a circle with no founding member makes no member". Three random worlds can fail to disprove such a claim. They can't establish it. A test in tier 1 or 2 that builds the exact situation, or thousands of random ones, does. So the lowest tier that can establish a rule carries its mark, and **a measured world confirms it end to end**: that the situation arises from ordinary traffic and the rule still holds there.
- **A mark about what emerges** (did every newcomer earn standing from natural work, did Alice's share of the uploads fall) can only be carried by a world. No test replaces it.
- **A measurement** (hours, bytes, CPU) is reported from the tier that measured it, with the machine named. Times never gate a commit, because they change with the machine. Counts that are the same on every machine do: the scale tests count steps of the database's engine.

## What doesn't change

- **Standards aren't lowered by moving a test.** A mark keeps its wording when a cheaper tier carries it. A mark that was missed stays missed in the record of the run that missed it.
- **Nothing that didn't run is recorded as passed.** A world, a seed or a case held back is named as not run, with what it would have added.
- **A seed of a marked world is only dropped by name.** The proposal says which world, which mark, which test now carries the rule, and what the seed would still have shown. The maintainer decides each one.
- **A test is never trimmed to make CI faster.** If CI is slow, the build or the split changes, or the limit is raised.
- **Inconclusive isn't passed.** A mark whose situation never arose says so.

## Nodes stay online

A permanent assumption since 2026-12-20 ([ADR 0006](../decisions/0006-desktop-first-always-on-node.md#amendment-2026-12-20-continuous-operation-is-a-permanent-assumption)): a home node is network infrastructure that runs continuously, not a client that connects now and then. For tests at every tier:

- **An ordinary world keeps every node online from the time it joins.** No node goes away at random or on a schedule. A new plan says so in its first lines, or says that it is a fault scenario.
- **Ordinary interruptions are tested everywhere:** a power failure, a network interruption, a restart in the middle of work. The node must come back by itself and catch up whole. These belong in every stage's tests and may carry marks.
- **Prolonged time offline is tested apart.** A node away for weeks is a resilience scenario of its own, run after the ordinary behaviour is accepted. What it finds is recorded and fixed in its turn; it doesn't decide whether a stage is complete, and no mark of ordinary behaviour rests on a node returning from it.
- **No number of days divides ordinary from prolonged** (the maintainer, 2026-12-20). A scenario says which kind it tests, and why.
- **What prolonged time offline finds is recorded apart,** in [the resilience record](resilience.md), and doesn't hold up ordinary development.
- **A node that never returns** is a fault the others must survive, and each stage tests what that costs them.
- **Results from before keep their criteria.** A run that sent nodes away as ordinary life stays as it ran, labelled.

## Where each tier lives

- Tier 1: `crates/osp-proto` (`standing.rs` and the record types), tests beside the code. The first property tests (2026-12-19) are there: over 2,000 sets of vouchers made at random, the walk gives every voucher what the rule written plainly gives it, in any steps and order; with no founding member nothing is ever valid; a period admits its lowest ID in any order; and over 3,000 random histories of leaving and coming back, a member's standing never ends before the time it was given, leaving changes nothing but the time away, a lapsed member is one again with two vouchers, and the node's timer names the next change.
- Tier 2: `crates/osp-node/tests` and the tests inside `crates/osp-node/src`; generated histories come from `osp-sim`'s generator (`standing::derive`), which part 11 of stage 5.6 also uses, and the scale test built on it is `crates/osp-sim/tests/scale_rounds.rs`. The node's own generated tests (2026-12-19) feed random sets of vouchers to two nodes in different orders (part 9's rule), feed part 7's circle to one node for 120 days, and hold each rewritten query to the one it replaced. The first of these found two defects in voucher intake on the day it was written ([the record](p12-standing.md#one-voucher-a-period-two-orders-of-arrival-that-broke-it-found-by-generated-vouchers-and-fixed)).
- Tier 3: `crates/osp-sim/tests`, the `standing*` programs among them, which CI runs on runners of their own.
- Tier 4: the `osp-standing` and `osp-hosting` commands, run by hand from a named commit. Their plans and results are the `p12-*.md` files here.

## Measuring a change to the node

A change meant to make the node cheaper is measured before and after on the same work, not estimated:

- **`osp-standing bench`** carries a saved measured world on for a few test days, on copies of its nodes' databases, and reports the CPU and wall time a test day and each phase of a round. A world aged 120 days is measured in a minute or two.
- **Statement counts.** With `--statements` it also counts what every database statement cost, in steps of SQLite's engine, which is the same number on any machine for the same rows, and how often each was planned again.
- **What to compare between two builds.** What each node holds and whom it recognizes at the end. Not what happened in a day: a faster build does the same things at slightly different moments, and some of a node's decisions turn on the moment ([an example](p12-standing.md#idle-rounds-before-and-after-2026-12-19)).
- **A sampling profile**, when the build asks for it (`--features profile`), says which functions the CPU time went to. It runs inside the process and needs no system setting changed.

Only then is a full measured world worth its hours.

## How long CI takes, and what was tried (2026-12-19 and 12-20)

Measured on the project's hosted runners, 4 cores each: four run the tests, three the small worlds. "Whole run" is from the first job's start to the last job's end, on main.

| | Before | Dependencies optimized (#571), cache kept (#575) | Test programs built once (trial, #578) |
| --- | --- | --- | --- |
| Whole run | 28 to 39 min | **15 min 39 s and 16 min 7 s** (two runs) | 29 min 19 s; 24 min by its jobs' own times, one having waited 5 min for a runner |
| Tests, the four runners together | 1,495 s | 1,109 s | the same tests |
| Small worlds, the three runners together | 3,519 s | 1,001 s | the same worlds |
| Building, each runner | 5½ to 8½ min | 6½ to 9½ min | once: 7 min 39 s, then 1 min 51 s to pack and 47 s to send. Each runner: 75 s to fetch, 1½ to 3 min to unpack |
| Runner-minutes a run | not taken | 98 and 101 | 84 |

**Optimized dependencies are kept.** The project's own crates are built as before, with debug assertions and overflow checks on, and the release build's checks and the release run are unchanged. Only other people's crates are built optimized (`[profile.dev.package."*"]`), which is where the tests' time went: the cryptography and the database engine. The first attempt saved nothing, because the build cache's name didn't change with the build's settings and every job built 400 crates again; #575 gave the cache a new name.

**Building once is not adopted.** It was tried as written in the review: one job builds every test program and packs them, and the seven runners fetch the pack and only run. Coverage, assertions and shards were the same. The pack is 6.2 GB for 151 programs, and waiting for one build and then fetching and unpacking it on each runner costs more time than the seven builds it saves: the run is 8 minutes longer at best, for 15 fewer runner-minutes of 100. The time is what the maintainer waits on. What would change this is fewer, smaller test programs, since each of the 135 is linked with the whole node; that isn't tried here.

**Three tests raced a clock once the tests ran faster.** Each was a test's assumption, not a defect in the node:

- The Universe sheet's order was asserted by the wrong time for a reshare (fixed, #574; 16 failures in 30 runs before, 0 in 40 after).
- A fetch given no time at all was expected to time out before a node could send 1 KB (fixed, #576; 25 failures in 60 before, 0 in 60 after).
- A node expected to turn busy within 15 seconds sometimes didn't (`a_follower_whose_copy_went_unheard_tells_the_authors_node_again_only_once`: once in CI, twice on a desktop under load). The test takes all 32 of the node's places for requests, with 32 requests it never finishes. When the node was answering someone's question just then, it had no place for the last of them and refused it, and the test didn't try again, so one place stayed free. Fixed 2026-12-22: a refused request is begun again until it has its place. On a machine short of CPU, a place stayed free in 494 of 3,000 tries before and in 0 of 3,000 after; the test itself failed in 1 of 160 runs before and in 0 of 160 after.
