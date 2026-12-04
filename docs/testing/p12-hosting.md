# P12 4.6: community hosting, measured

**Status:** exploratory run done 2026-12-03, [results below](#results-of-the-exploratory-run-2026-12-03): the maintainer adopted 3 confirmed copies and a delay of up to 72 hours, with the Oscar losses kept as a known limitation. The plan for it was accepted by the maintainer on 2026-12-03 with changes, all made below: a cell qualifies only if it also redistributes storage; retirements that counted Oscar's endpoints as independent copies are reported apart; the finalists are repeated on two more seeds; part 1b tells scarcity apart from recoverability and shows files never checked again. The measured run's marks come after it, written against the five aims of [ADR 0047](../decisions/0047-community-subscriptions-and-hosting.md#what-stage-4-must-establish).

This is the measured run of ADR 0047 §4.6, stage 4 of the [P12 build plan](../42-p12-build-plan.md). It has two parts, in this order:

1. **The exploratory run** (this plan), labeled as such. It fixes the target and the delay (choice 2), and measures how wrong the scarcity estimate gets with partial-file hosts, stale confirmations and one operator behind several endpoints, and whether it stays useful with thousands of files. Nothing in it is marked. What it finds goes into ADR 0047 as the chosen target and delay, and into the measured run's marks.
2. **The measured run,** with marks written before it runs, from ADR 0047's scenarios (growth to 1,000 subscribers, 20 communities on one node, founders offline, many nodes letting go at once, lying subscribers, owners' limits, unsubscribing). Planned after part 1.

## Words used here

- **A copy:** a node holding a whole file under the community's hold and serving it. The harness knows who holds what, so it can count copies directly. A node's own count of copies is its **estimate**.
- **Reachable copy:** a copy on a node that's online now and serves the whole file. A partial-file host (below) isn't one, whatever it claims.
- **Counted at target:** a node's estimate for a file is at least the target, so it won't fetch the file and may let its own copy go.
- **Lost:** a file with no reachable copy at the end of an hour, after it had at least one.
- **Scarce:** a file with fewer reachable copies than the target.
- **Retirement:** a node's own optimizing letting a copy go after its delay and fresh check (ADR 0047 §4.4), as against a copy let go at once for an owner's limit or the disk.
- **A round:** every online node runs one community round (`pull_communities`: pulls, the survey of copies, fetches, then releases due) each 3 minutes of test clock, as the node's own loop does, so the limits per round (16 estimating checks, 3 `have`s, 2 fetches at once) apply as they would. What's recorded is taken at the end of each hour.
- **A node away** is cut off the simulated network (`SimNet::set_online`): nothing it sends or is sent arrives, and it runs no rounds, as if switched off with its home kept. A cut-off peer drops everything, so each try to reach it waits out its timeout in real time; the harness caps those waits at 1 s for every node (`osp_node::community::set_network_wait`, sim only). The simulated links have no delay, so a live peer almost always answers well within that. Each report counts the piece checks that timed out against a peer the harness knows was online. Such a timeout drops one confirmation and holds nothing against the peer, so a few lean a run slightly toward keeping copies; a trial with the cap at 0.5 s on a busy machine had 49 in 6,074 checks.

## Part 1a: target and delay, with faults

### The world

Real nodes on simnet, one community, Gardeners. Seed 47 for every random choice.

- **Alice** founds it and posts every file. She posts 40 files of 1 MiB on day 0 and 4 more each day after. From the start of day 2 she's online only 4 hours a day, to post that day's files, so the rest of the time every copy is a subscriber's (aim 1), and a new file has her copy for its first 4 hours.
- **16 ordinary subscribers**, each with a community budget of 20 MiB, so each holds about 20 files. With 40 to 80 files, that's 4 to 8 copies a file on average: target 3 is met easily, 8 rarely. They subscribe through Alice and each is given every other subscriber as a contact, so the run measures copies and not peer finding.
- **3 partial-file hosts** among the 16. They fetch and hold files like the rest, and claim them all in `have`, but serve only half the chunks of each file (a fixed random half). A piece check of one of their files passes half the time, and a whole download from them fails. A sim-only setting in the node's serving rules does this (`SimSettings::serve_share`); nothing else changes.
- **One operator, Oscar, with 4 endpoints:** 4 nodes, each with a budget large enough for every file, so all four hold the same files, as one store behind four endpoints would. They're counted as 4 copies. At the start of day 5 all four go offline at once, for good.
- **Stale confirmations,** from two things ordinary subscribers do:
  - **Going away:** each day, 2 ordinary subscribers picked at random go offline for a random 6 to 48 hours.
  - **Dropping copies:** each day, 1 ordinary subscriber picked at random lowers its budget to 5 MiB for a day. Its node lets copies go at once, scarcest last (ADR 0047 §4.4), so files others checked on it lately are gone. The next day its budget is back at 20 MiB.

The partial-file hosts and Oscar's endpoints aren't picked for going away or dropping copies: their faults are their own.

### The grid

The same world, with the same seed, for each of the 9 cells: target 3, 5 and 8 copies, and a delay of up to 6, 24 and 72 hours (`community_copies`, `community_release_delay`). Each cell runs 10 days of test clock, 4,800 rounds. The nodes' own random choices (which peer, which delay) aren't seeded, which is why the finalists run again on other seeds. All nodes in a cell use the same target and delay.

### What's recorded

At the end of each hour, for every file: its reachable copies (Oscar's four counted as four, and as one), and every online node's estimate of it. For every release: when it was picked, when it was checked, whether it went or was cancelled, and the file's reachable copies then. From these:

| Reported | How |
| --- | --- |
| **Counted at target, then lost** (the ADR's question) | Files lost at some hour, and of those, how many some node had counted at target in the 24 hours before. Per cell, with the hours each stayed lost. Each loss is put down to one cause: *Oscar* if his endpoints were its only reachable copies the hour before and he'd gone; *after a retirement* if a node that retired its copy in the 7 days before is online at the loss, so keeping it would have kept the file; *never copied* if Alice's was the only copy and she left; otherwise *all holders away* |
| **How wrong the estimate is** | Node-file-hours counted at target while the file had fewer reachable copies than the target, as a share of all hours counted at target. Split by why: a partial-file host counted, a node away, a node that dropped its copy, Oscar's endpoints |
| **Files under target** | Each hour, the share of files with fewer reachable copies than the target, and with none (aim 2) |
| **Retirements** | Retired and cancelled, per cell. Retired files that were lost within a day |
| **Useful redistribution** | Scarce files that got a copy into room a retirement freed (the copy let go and the scarce file fetched by the same node within a day). Each day, the bytes the 16 budgets hold of files that have at least the target reachable elsewhere, as a share of all they hold. New files (posted on day 1 or later) still scarce 24 hours after they were posted, and how many of those some node wanted and had no room for |
| **Room used** | The share of the 16 budgets filled, each day |
| **Oscar** | Two counts, apart. *Unavoidable:* files whose only reachable copies were Oscar's when he went. *Retired on his count:* retirements before day 5 that passed their fresh check only because Oscar's endpoints were counted as separate copies (with his four counted as one, fewer than the target passed), and of those, the files lost on day 5. The second is a weakness of the estimate, not of the delay, and no defence is added here: it's measured. For both, how long until each file had a copy elsewhere again |

### What it decides

A cell qualifies if no file was lost because of a retirement, apart from Oscar's day 5, and if it does useful redistribution: it retired copies for scarce files, and its new files still scarce a day after posting are within 5 points of the best cell's share. A cell that stays safe by hardly retiring anything, and leaves new scarce files without room, doesn't qualify. Losses that no node's rule could have avoided (every holder away at once) are reported apart and don't count against a cell. Retirements on Oscar's count are reported for every cell and judged by the maintainer, not by the rule.

The preferred cell is the qualifying one with the smallest target, then the shortest delay.

**The finalists run again.** The preferred cell and ADR 0047's leaning (5 copies, up to 24 hours) each run on two more seeds, 147 and 247. The rest of the grid isn't repeated. The preferred cell is chosen only if it still qualifies on all three seeds; otherwise the run says so, and the maintainer chooses from the tables. If no cell qualifies on seed 47, the run says that too.

## Part 1b: estimates at scale

### The world

Real nodes on simnet, one community with 3,000 files of 4 KiB each, so the run is about counts and not bytes. Seed 48.

- **Kim's node,** subscribed, with a budget that holds 600 of them. Its estimating budget is the node's: 600 checks a day, 2 a file.
- **6 other subscribers,** each holding a random 1,800 files (60%), so a file has 3 to 4 copies on average, some none.
- **Target 5, delay up to 24 hours** (or what part 1a chooses, if it ran first).

Days 0 to 2 settle the estimates. Then:

| Day | Change |
| --- | --- |
| 3 | One subscriber drops 900 of its files at once (a budget lowered) |
| 4 | Another goes offline for good |
| 5 | Among files Kim doesn't hold and counts at target: 100 are left with exactly one copy elsewhere (*recoverable*), and 100 with none (*unrecoverable*) |

Kim can't fetch an unrecoverable file, whatever her estimate says. So the run measures how quickly she stops trusting old confirmations apart from how quickly she finds and fetches what can still be recovered.

### What's recorded

Every hour, for each file: Kim's estimate and how old its newest confirmation is, against the reachable copies the harness counts. A sim-only record on Kim's node lists every `have`, piece check, fetch and pick, the last two with the newest confirmation in the estimate they used (`SimSettings::record_community_decisions`).

| Reported | How |
| --- | --- |
| **Unknown or stale** | Each day, the share of files with no estimate, and with an estimate older than 1, 3 and 7 days |
| **After a change** | For the files changed on days 3, 4 and 5: hours until Kim's estimate matches the reachable copies again |
| **Old confirmations dropped** | Day 5's 200 files: hours until Kim no longer counts them at target |
| **Recoverable found scarce** | The 100 recoverable files: hours until Kim counts each as scarce |
| **Recoverable copied** | The 100 recoverable files: hours until each has a new copy (Kim's or another subscriber's) |
| **Still counted at target at the end** | Of the 200, how many Kim still counts at target on day 10, recoverable and unrecoverable apart |
| **Old estimates used** | The share of fetch and release decisions made on an estimate older than a day |

Every time above is given as median, 90th percentile and maximum, **with the files for which it never happened by day 10 counted and shown apart**, not left out. For the files changed on days 3, 4 and 5, the report also counts those Kim never looked at again: no `have` and no piece check named them after the change. (Kim's node learns a copy is gone both ways: a peer's `have` answer that leaves the file out drops its claim without a check.) A file Kim never looks at again is the starvation an average would hide.

ADR 0047 keeps 600 checks a day and 2 a file until this is measured. The run reports what it finds. If estimates are mostly stale, the maintainer decides whether to change the limits, and the change gets its own review.

## The harness

`osp-hosting` in `osp-sim`, built like `osp-groups`: `osp-hosting grid|cell|scale|table --dir <empty directory>`, with `--target`, `--delay` and `--seed` for one cell. It writes one JSON line per hour and a `report.md` of the tables above. Real nodes only. Nothing is written to a node's database from outside, apart from day 5 of part 1b, where files are dropped through the node's own release (`Node::drop_community_file`, fixtures only), as an owner removing them would. The node changes are sim-only: `serve_share`, the decision record, the wait cap, and read-only accessors. The grid runs under `notes/run.sh`.

## What's reported

- The tables above, per cell and for part 1b.
- The target and delay chosen, and why, written into ADR 0047's choice 2.
- The harness command and the commit it ran on, so the run can be repeated.

## Results of the exploratory run (2026-12-03)

Exploratory, so nothing here is marked. The cells ran on d574eae (`osp-hosting cell`, 9 cells side by side under `notes/run.sh`, then the two finalists on seeds 147 and 247, 4 side by side). The tables were made afterwards by `osp-hosting table`, which analyzes each cell again from the hours and decisions it saved, with two fixes to the analysis made after the run: a loss is *never copied* only if no subscriber held the file at all, away or not (it had been put down as never copied when the other holders were away), and the loss columns count files, not losses (one file lost on four days had counted four times). Each cell took about 2.5 hours.

### Part 1a: the grid, seed 47

| Cell | Files lost after a retirement | All holders away | Never copied | Counted at target, then lost | New files still scarce after a day | Files with no reachable copy (mean from day 2) | Retired | Retired on Oscar's count |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 3 copies, 6 h | 2 | 6 | 0 | 8 | 6.2% | 1.5% | 111 | 13 |
| 3 copies, 24 h | 2 | 12 | 0 | 14 | 12.5% | 3.3% | 46 | 3 |
| **3 copies, 72 h** | **0** | 14 | 0 | 14 | 9.4% | 4.3% | 12 | 1 |
| 5 copies, 6 h | 2 | 0 | 1 | 2 | 43.8% | 0.5% | 349 | 252 |
| 5 copies, 24 h | 5 | 0 | 0 | 5 | 53.1% | 0.9% | 120 | 89 |
| 5 copies, 72 h | 0 | 7 | 0 | 7 | 59.4% | 1.1% | 38 | 31 |
| 8 copies, 6 h | 0 | 7 | 4 | 0 | 100% | 1.5% | 11 | 11 |
| 8 copies, 24 h | 0 | 12 | 6 | 0 | 96.9% | 2.6% | 8 | 7 |
| 8 copies, 72 h | 0 | 7 | 4 | 0 | 96.9% | 1.5% | 4 | 4 |

Every lost file stayed lost 17 to 20 hours, until Alice's next visit or a holder's return. No file was lost with Oscar's endpoints as its only copies: when he went, 0 to 4 files had only his copies, and each had another within an hour. Every cell filled 90% of the 16 budgets and accommodated scarce files in room a retirement freed.

- **Only 3 copies, 72 h qualifies** by the plan's rule. Delays of 6 and 24 hours lost files after retirements at targets 3 and 5. Target 5 asks more of 16 budgets of 20 files than they hold: about half the files are always under it, and half the new files are still scarce after a day. Target 8 hardly retires and leaves almost every new file scarce.
- **What target 3 costs:** more hours with no reachable copy of a file at all (1.5% to 4.3% of files on average, against 0.5% to 1.1% at target 5), from all of a file's 3 or so holders being away at once. Those losses no node's rule could avoid, and the plan doesn't count them against a cell; they're reported here.
- **How wrong the estimate is:** at target 3, about 20% of the node-file-hours counted at target were wrong (fewer reachable copies than the target), about 30% with Oscar's four counted as one. At target 5 a third were wrong, three quarters with Oscar as one. Almost all of it is nodes away and Oscar's endpoints; partial-file hosts are 0.4% to 2.2% at targets 3 and 5, and copies dropped by an owner's lowered budget 0.0%.

### The finalists, seeds 147 and 247

| Cell | Seed | Files lost after a retirement | of those, retired on Oscar's count | All holders away | New files still scarce after a day | No reachable copy (mean) | Retired | Retired on Oscar's count | Qualifies |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 3 copies, 72 h | 47 | 0 | – | 14 | 9.4% | 4.3% | 12 | 1 | yes |
| 3 copies, 72 h | 147 | 0 | – | 11 | 0.0% | 2.4% | 61 | 24 | yes |
| 3 copies, 72 h | 247 | 2 | 2 | 3 | 6.2% | 1.6% | 62 | 16 | **no** |
| 5 copies, 24 h | 47 | 5 | 4 | 0 | 53.1% | 0.9% | 120 | 89 | no |
| 5 copies, 24 h | 147 | 2 | 1 | 1 | 46.9% | 0.4% | 96 | 81 | no |
| 5 copies, 24 h | 247 | 2 | 2 | 2 | 46.9% | 0.6% | 109 | 80 | no |

(*Of those, retired on Oscar's count* is from the saved decisions: every retirement of the file in the 7 days before its loss passed its fresh check only by counting two or more of Oscar's endpoints as separate copies.)

**Neither finalist qualifies on all three seeds,** so by the plan the maintainer chose from the tables. On seed 247, 3 copies, 72 h lost 2 files after retirements, and both were retired on Oscar's count. File 42 was retired on day 4 after its fresh check passed on three endpoints, all of them Oscar's: one machine counted as three copies. He went on day 5, and the file was lost each time Alice left, four times by day 8. File 13 was retired on day 3 on one subscriber's copy and two of Oscar's endpoints, and lost on day 6. 5 copies, 24 h lost files after retirements on every seed, 9 in all, 7 of them on Oscar's count and 2 not.

**The maintainer's choice (2026-12-03): 3 confirmed copies elsewhere, and a random retirement delay of up to 72 hours,** for the formal acceptance runs. The Oscar losses stay in these results as a **known architectural limitation**, not as successful outcomes: a piece check can't tell several endpoints of one machine from independent copies (ADR 0047 §4.4), and retirements that pass on such a count can lose a file when that machine goes. The replica-independence problem goes to the P15 review before the public release ([roadmap](../06-roadmap.md)). 4.6 goes on without a new identity or machine-verification mechanism.

**Piece checks that timed out against a peer the harness knew was online:** 277 to 446 a cell on seed 47 (2.3% to 3.6% of checks), 187 to 249 on seeds 147 and 247. They're spread over every peer and almost all were against peers online the whole hour: the 1 s wait cap with 9 runs sharing one machine. Such a timeout drops one confirmation and holds nothing against the peer.

### Part 1b: estimates at scale

Seed 48, run beside the grid, so at the plan's 5 copies and up to 24 hours. 3,000 files; Kim's node makes 600 estimating checks a day.

| Day | No confirmation | Newest older than 1 day | Older than 3 days |
| --- | --- | --- | --- |
| 0 | 53.9% | 0.6% | 0.0% |
| 2 | 15.1% | 65.5% | 0.6% |
| 4 | 0.6% | 96.1% | 60.7% |
| 6 | 1.9% | 97.3% | 92.9% |
| 7 | 22.4% | 56.7% | 54.9% |
| 9 | 26.3% | 58.5% | 22.0% |

| Hours until | Files | Median | 90th | Max | Never by day 10 |
| --- | --- | --- | --- | --- | --- |
| Estimate matches the copies, day 3's 900 dropped | 900 | 24 | 51 | 145 | 713 |
| Estimate matches the copies, day 4's node gone | 1,800 | 0 | 29 | 122 | 1,479 |
| Estimate matches, day 5 recoverable | 100 | 0 | 8 | 48 | 11 |
| Estimate matches, day 5 unrecoverable | 100 | 2 | 23 | 98 | 9 |
| First stale confirmation dropped, recoverable | 100 | 7 | 74 | 98 | 36 |
| First stale confirmation dropped, unrecoverable | 100 | 11 | 97 | 98 | 9 |
| Counted under the target, recoverable and unrecoverable | 200 | 0 | 0 | 0 | 0 |
| A new copy, recoverable | 100 | 2 | 20 | 48 | 40 |

- **Estimates are mostly stale at this size.** From day 4 to day 6 the newest confirmation of nearly every file was over a day old, and most files whose copies changed on days 3 and 4 never had an estimate matching the copies by day 10. Kim's node did look at every changed file again: none was starved of `have`s and checks.
- **Day 5's 200 files:** Kim stopped counting all of them at the target at once, and none was still counted at it on day 10. 60 of the 100 recoverable files got a new copy, a median 2 hours later; 40 never did. Kim's budget was full from day 0 and none of her files had 5 confirmed copies elsewhere (a file had 3 to 4 on average), so she had nothing she could let go to make room.
- **Decisions on old estimates:** all 600 of Kim's fetch decisions were made on day 0, with no confirmation yet, while her budget filled. None was made on an estimate older than a day, as she made none after.
- **Piece checks:** 5,212, 898 of them to a peer out of reach, none of those online.

By the plan, the limits (600 checks a day, 2 a file) stay as they are, and whether to change them is the maintainer's decision, with its own review.
