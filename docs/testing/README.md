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
