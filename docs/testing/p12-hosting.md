# P12 4.6: community hosting, measured

**2026-12-10:** everything below measured stage 4 as first accepted, with every subscriber counting every file's copies to keep 3 of everything. [ADR 0047's amendment](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-10-ordinary-distribution-now-preservation-later) moves that work to a later preservation stage and makes stage 4 ordinary distribution. The results stay here unchanged, failed runs included, as the record of the design that was tried and why it changed. Stage 4's new runs will be added below them, under [their marks](#stage-4-as-amended-the-measured-runs-marks-accepted-2026-12-10), accepted on 2026-12-10. Since part B of the amended stage 4, nodes count copies only when told to: to repeat a run below, add `--counting` to its `osp-hosting growth` command. The fault world, the grid and the scale world count as before.

**Status:** exploratory run done 2026-12-03, [results below](#results-of-the-exploratory-run-2026-12-03): the maintainer adopted 3 confirmed copies and a delay of up to 72 hours, with the Oscar losses kept as a known limitation. The plan for it was accepted by the maintainer on 2026-12-03 with changes, all made below: a cell qualifies only if it also redistributes storage; retirements that counted Oscar's endpoints as independent copies are reported apart; the finalists are repeated on two more seeds; part 1b tells scarcity apart from recoverability and shows files never checked again. The measured run's [marks](#the-measured-run-marks-accepted-2026-12-03), written against the five aims of [ADR 0047](../decisions/0047-community-subscriptions-and-hosting.md#what-stage-4-must-establish), were accepted with revisions on 2026-12-03; the run comes next.

This is the measured run of ADR 0047 §4.6, stage 4 of the [P12 build plan](../42-p12-build-plan.md). It has two parts, in this order:

1. **The exploratory run** (this plan), labeled as such. It fixes the target and the delay (choice 2), and measures how wrong the scarcity estimate gets with partial-file hosts, stale confirmations and one operator behind several endpoints, and whether it stays useful with thousands of files. Nothing in it is marked. What it finds goes into ADR 0047 as the chosen target and delay, and into the measured run's marks.
2. **The measured run,** with marks written before it runs, from ADR 0047's scenarios (growth to 1,000 subscribers, 20 communities on one node, founders offline, many nodes letting go at once, lying subscribers, owners' limits, unsubscribing). [Marks accepted](#the-measured-run-marks-accepted-2026-12-03) on 2026-12-03, with the maintainer's revisions.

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

**The maintainer's decision (2026-12-03): the limits stay.** Stale estimates at this size are expected: with 3,000 files and 600 checks a day, checking each file against one source takes 5 days, and against three, 15. What matters is whether stale estimates lead to bad decisions, and a discretionary release already needs fresh checks, which guards against losing the last copies. The measured run reports what stale estimates cost in decisions (below). Before any raise, smarter use of the same budget is to be explored: a file with three aging confirmations needs a check more than one with fifteen recent ones, and a peer going offline, or saying it no longer holds files, could trigger checking its earlier confirmations again. The aim isn't a current inventory of the community, but information good enough for replication decisions within the node's resources.

## The measured run: marks (accepted 2026-12-03)

Written before the run, against [ADR 0047](../decisions/0047-community-subscriptions-and-hosting.md#what-stage-4-must-establish)'s five aims, as Doc 42 asks. The maintainer accepted them on 2026-12-03 with revisions, all made below. They aren't tuned now. A missed mark is reported as missed and explained, and any exception is named.

### Common to every part

- **Settings, unchanged for the run** (the maintainer, 2026-12-03): 3 confirmed serving endpoints elsewhere, a delay of up to 72 hours, 600 estimating checks a node a day and 2 a file, 2 community downloads at once on the node, 3 peer places a round. Budgets are set small (in MiB), so that shares fill within the run. That's an owner's setting, not a change to the node.
- **Time online counts.** A mark with a deadline applies to the nodes that were online for enough of it: at least the deadline's length in all, from the moment it starts. Nodes that weren't are reported apart, with their hours online, never left out.
- **Unavailable isn't lost.** A file with no reachable copy may still be held by a node that's away. Wherever files without a copy are counted, the report gives both: files with no reachable copy, and files with no copy held anywhere.
- **Real nodes on simnet,** with the harness's 1 s wait cap. Each report counts piece checks that timed out against a peer known to be online, as the exploratory run did.
- **One operator behind several endpoints isn't in the marked parts.** It's a known limitation (choice 2, P15). Part 3 runs it once more, reported and not marked, so the limitation stays visible.
- **Every part reports** availability (each hour, files with a reachable copy) and reachability (sampled fetches that succeed), and each node's CPU per round, peak memory, disk and traffic, split into records, media, `have` and piece checks, and relay bytes.
- **Seeds:** each part on one seed, given in its report. A part that misses a mark runs once more on a second seed, to tell a miss from bad luck. Both results are reported.

### Part 1: one community growing from 20 to 1,000 subscribers (aims 1 and 2)

Alice founds it and posts 20 files of 256 KiB a day. Subscribers join in waves, each through a contact who's an earlier subscriber picked at random, never Alice after the first 20: 20 on day 0, 100 by day 1, 300 by day 2 and 1,000 by day 3. The run goes to day 6. Each subscriber's budget holds about 40 files. Each day, 5% of subscribers go away for 6 to 48 hours.

| Case | Mark |
| --- | --- |
| The founder isn't the source | From day 3, at most 10% of the records and file bytes subscribers receive each day come from Alice's node |
| The founder's upload doesn't grow with the community | Alice's community upload on day 5 is at most 2× her upload on day 1, though subscribers grew 10×. Her upload in bytes each day is reported with the ratio |
| Newcomers find peers | Every subscriber online for at least 24 hours of its first day has at least 3 reachable peers other than Alice within 24 hours of joining |
| Newcomers get work | Every subscriber who joined by day 4 and was online for at least 24 hours by day 6 has served a checked record or a whole file to another subscriber by day 6 |
| Copies spread | On days 4 to 6, every file posted at least a day earlier has at least 3 reachable copies at 95% of hours |
| Shared fairly | The top 1% of subscribers by upload send at most 10% of the community's media bytes on day 5 |

**Size first.** The exploratory cells took about 2.5 hours for 21 nodes and 10 days. 1,000 nodes is a different scale. Before the run, a trial at 1,000 nodes for 2 hours of test clock measures the cost. If the 6 days would take more than about 24 hours, the maintainer chooses a shorter run or fewer subscribers. That changes the run's length, never a mark. The trial ran on 2026-12-03: at its slowest hour, 0.31 s for each node online, so the 6 days would take at most about 8 hours. The run keeps its size and length.

**Sampled fetches** (reachability, reported and not marked). Each hour a node outside the community, a new one each hour, fetches up to 10 files posted at least an hour before, picked at random. It tries up to 5 subscribers holding each file online, one at a time, never Alice, and waits up to 10 s for each. The report counts, by day, the fetches tried, fetched, with no subscriber copy online, and failed. A whole file a subscriber served only to this node isn't counted as work under "Newcomers get work".

### Part 2: one node in 20 communities, all catching up at once (aim 3)

Kim's node subscribes to 20 communities at once, each with 6 other subscribers who already hold it. One has 2,000 files of 64 KiB and 5,000 records, 4 have 200 files, and 15 have 10 to 20 files and a few dozen records. Kim's budget is a quarter of what all 20 want. Kim also follows 5 authors, who post one post with media each hour.

| Case | Mark |
| --- | --- |
| Small communities get what they ask | Every community wanting less than an even share holds all its records within 24 hours, and every file it should fetch under the scarcity rule: each file it lacks with fewer than 3 confirmed copies elsewhere. A file with 3 already isn't wanted, and not fetching it is no miss |
| The share holds | In every round, no community holds more than its share plus one file, except while releasing after its share shrank. The one file is never allowed past the owner's budget or a community's own limit: those hold at every round, with nothing over |
| Turns | Every community is pulled at least once every 2 rounds (6 minutes of test clock), all day 0 included |
| Fetch places | On day 0, every small community's first file starts fetching within 30 minutes |
| Ordinary work isn't behind | A followed author's new post and its media reach Kim's node at a 95th percentile within 10% or one round of the same run with no communities |
| Response times | 50 feed requests while every community catches up: the 95th percentile is within 10% or 20 ms of the same with none, whichever is larger |

### Part 3: the author and founders offline (aim 1)

One community, 50 subscribers, 200 files, with the exploratory run's churn: each day, 5 subscribers away for 6 to 48 hours, and 2 with lowered budgets for a day. Alice and the 2 other founders go offline for good at the start of day 3. On day 5, 5 new subscribers join through subscribers' contacts. The run goes to day 10.

| Case | Mark |
| --- | --- |
| Nothing lost for good | Every file with a subscriber's copy when the founders left is still held by some subscriber on day 10. Files with no reachable copy on day 10 (a holder away) are reported apart, with how many have no copy held anywhere |
| Founders not needed | After day 3, every subscriber's round still pulls and fetches from someone: no round of a subscriber with a reachable peer online ends with nothing tried but founders. Attempts to reach a founder are reported |
| New subscribers without founders | Day 5's subscribers hold every record and have caught up within 24 hours, and each holds its share of files within 48 hours |
| Hours with no copy | Reported per file: the hours with no reachable copy, and why (all holders away, or after a retirement). Not marked: the exploratory run showed they come from all holders being away at once at target 3 |

**Reported, not marked:** the same run with Oscar's 4 endpoints holding every file, going for good on day 7. Retirements that passed on his count, and the files lost after them. It's the known architectural limitation carried to P15, shown again so it stays visible.

### Part 4: many nodes letting go at once (aim 2)

The 50 subscribers of part 3, founders online, every budget full. On day 3, Alice posts 60 new files at once, so every share needs room the same evening. This runs three ways from a copy of day 3: as built (delay up to 72 hours); with no delay (every pick checked at once); and as built under disk pressure, with 10 subscribers below the 2 GiB floor (simulated) from day 3.

| Case | Mark |
| --- | --- |
| No loss from the stagger | As built: no file is lost after retirements, on any day to day 10 |
| The stagger matters | Files with fewer than 3 reachable copies, counted in both runs at the same hours: each hour from day 3 to day 10. Mark: as built has at most half as many as no delay, at the hour each run has the most. Reported for both: the files affected, how long each stayed under 3, and the bytes of room each run freed for new files. If neither run loses a file or leaves one under 3, the comparison is inconclusive, and the report says so: it isn't evidence that the stagger works |
| New files get copies | As built: every one of the 60 has 3 reachable copies within 72 hours |
| Disk pressure | Those nodes let go of community copies only (never own posts, replicas or distributions), most copied first, and fetch nothing until they're back over the floor. Files lost: reported, not marked, since releases under the floor have no check by design |

### Part 5: subscribers telling lies (aims 2 and 5)

The 50 subscribers of part 3, founders online. 5 of them claim every file in `have` and hold none. 2 more hold every file and serve wrong bytes for one in ten pieces. A run without them, on the same seed, is the comparison.

| Case | Mark |
| --- | --- |
| Lies don't stop a fetch | Each file's time to its third reachable copy is within 10% or 3 hours of the run without liars, whichever is larger, at the median and the 90th percentile |
| A lie is never a copy | No check passes on wrong bytes or on a copy that doesn't exist: no piece check of the 5 that hold nothing passes, and no check of a wrong piece from the 2 passes. Their right pieces pass, as they should. No release passes on a confirmation of a copy that doesn't exist |
| What lies cost the liar | A liar's claims aren't taken for 7 days after its first failed check of a fresh claim. A bad-data peer isn't a partner of the community within one failed check, for 30 days |
| No penalty without dishonesty | An honest subscriber may let a copy go or be out of reach: its confirmation and claim for that copy go, as they should. It never loses partner standing, and its claims are never refused, unless it served wrong bytes or couldn't back a claim it had just made |
| Work grants nothing | No partner, peer or check result changes any role, membership or vote (aim 5): only `community_partners` and the copies tables change |

### Part 6: owners' limits (aim 4)

Kim's node in part 3's community, with 5 other communities.

| Case | Mark |
| --- | --- |
| A lowered budget | When Kim halves her budget, by the end of that round her community bytes are within the new limit, and they stay within it at every round after |
| A community's limit | A limit of 1 MiB on one community: within it by the end of that round, and at every round after. **A limit of 0 means 0:** by the end of that round, no records, tombstones or media are charged to that community. Only its subscription row is kept, paused, so the owner can raise the limit later |
| Records filling a share | A community posting 500 records an hour fills its share: Kim's node never holds more than its share. Its deletes still arrive while the essential reserve has room. Once it's full of essential records, the community is marked out of date in that round and shows and serves nothing but its founding record |
| Pause | From the round it's paused, the community gets no request answered and sends none, and its holds stay |
| Over and over | Kim subscribes and unsubscribes 200 times, a minute apart. Measured after the first cycle and after the last: retained records, tombstones, records waiting, peer entries, and the database file's size. Mark: no community data accumulates, so every count after the last cycle equals the count after the first, apart from the remains of the latest unsubscription. The database file may grow only by SQLite's bounded overhead: at most 1 MiB past its size after the first cycle. Other subscribers' peer tables have at most one entry for her node |

### Part 7: unsubscribing, and coming back (aims 1 and 4)

From part 3's day 6: one subscriber unsubscribes normally, and one under the disk floor. On day 8 the first subscribes again.

| Case | Mark |
| --- | --- |
| At once | From the next request after unsubscribing, its node answers no `have`, `get` or file request for the community, and has released its holds |
| Other holds still serve | A file the leaver also holds for an ordinary reshare, and one it holds for another community it's subscribed to, are still served to a fetch after the unsubscription |
| Nothing is lost here | The outcome wanted in this 50-subscriber scenario: no file loses its last copy because of the unsubscription. It isn't a guarantee: an owner may leave without waiting for others to copy her files. So each file whose only copies were the leaver's is reported with why: too few copies before she left (a replication shortfall, reported as that), or copies elsewhere that the unsubscription itself removed or stopped serving (a failure of the unsubscribe mechanism, marked as a miss) |
| Coming back | Subscribing again, the node shows nothing of the community until it has caught up. A record deleted while it was away isn't shown at any point |

### Estimates and decisions (aim 2, across parts 1, 3 and 4)

At the maintainer's request, the run measures what stale estimates cost in decisions, not how current they are. A 3,000-file community is added to part 3, as in the exploratory part 1b, with target 3. Reported, and marked only where a mark says so:

| Measure | How |
| --- | --- |
| Scarce, counted as enough | For each file that becomes scarce (fewer than 3 reachable copies), the hours until each subscriber that counted it at target stops counting it so. Median, 90th percentile and maximum, with files where it never happened counted apart |
| Stale estimates keeping a recoverable file from copies | Recoverable files (at least one reachable copy) left under target for a day or more while some node with room counted them at target on a confirmation over a day old. **Mark: no recoverable file goes 72 hours without a new copy solely because of stale estimates** |
| Checks monopolized | The share of each day's estimating checks that go to the busiest 1% and 10% of files. Files that use their 2 checks a day every day |
| Never surveyed | Files no `have` or piece check named during the run. **Mark: every file is surveyed at least once in every 7 days of the node's time online**, the life of a confirmation |
| Asking apart from checking | Everything above is reported twice, for `have` surveys and for verified piece checks: asking about a file isn't verifying it's there |
| Cost | Per node and day: bytes and messages of `have` and piece checks, apart, the CPU time of the survey, and relay bytes |

### Not in this run

- Smarter use of the estimating budget (the maintainer's decision above): an exploration of its own, after this run, using what this run reports.
- Telling one machine's endpoints apart: P15.
- Real hardware: the costs are measured on x86_64. The ODROID M1S, due around 2026-12-07, repeats part 2's costs when it arrives.

## The measured run: results

### Part 1: one community growing to 1,000 subscribers

Seed 101 missed four marks, so the part ran again on seed 201, as the marks ask. Seed 101 ran on 2026-12-04 at 34e3ac4, seed 201 on 2026-12-05 at 42e412d, which changes only the analysis (a newcomer online all day measures a moment under 24 hours, and now counts as online 24 hours). Both reports are made by the analysis at 42e412d (`osp-hosting growth-table`). The command was `osp-hosting growth --dir <empty directory> --seed <seed>`, under `notes/run.sh`. Each run covered 144 hours of test clock and 120 files, in 5.8 and 7.0 hours of wall time, with peak memory of 9.7 and 9.5 GiB for 1,001 nodes.

| Case | Seed 101 | Seed 201 |
| --- | --- | --- |
| The founder isn't the source | **Missed:** 11.3% of file bytes from Alice on day 3, then 10.0% (9.96%) and 5.5%. Records at most 1.5% | Met: at most 4.9% of file bytes, 1.1% of records |
| The founder's upload doesn't grow | Met: 0.67× (64.2 MiB on day 5, 96.3 on day 1) | Met: 0.53× (55.1, 103.8) |
| Newcomers find peers | **Missed:** 578 of 951 | **Missed:** 577 of 955 |
| Newcomers get work | **Missed:** 926 of 999 | **Missed:** 915 of 999 |
| Copies spread | Met: 100 of 100 files, each at 100% of hours | Met: 100 of 100, each at 100% |
| Shared fairly | **Missed:** the top 1% sent 20.9% | **Missed:** 21.0% |

- **Reported apart:** 49 and 45 newcomers were away for part of their first day, online 15.5 and 13.0 hours of it at the median. Those that did reach 3 peers took a median of 10 and 11 hours (90th percentile 20, longest 23).
- **Alice's share by day** (seed 101 / seed 201). Her records fell to about 1% from day 2.

| Day | Subscribers | File bytes from Alice | Alice's upload (MiB) |
| --- | --- | --- | --- |
| 0 | 100 | 17.8% / 18.5% | 98.4 / 103.4 |
| 1 | 300 | 3.9% / 3.9% | 96.3 / 103.8 |
| 2 | 1,000 | 3.3% / 2.4% | 94.5 / 56.3 |
| 3 | 1,000 | **11.3%** / 3.4% | 154.4 / 54.3 |
| 4 | 1,000 | 10.0% / 3.3% | 77.9 / 44.0 |
| 5 | 1,000 | 5.5% / 4.9% | 64.2 / 55.1 |

- **Copies held** were far more than the target of 3, at a median of about 405 to 425 a file on days 2 and 3, falling to 126 to 149 on days 4 and 5. That's the rule working as written: a file is fetched while the node hasn't confirmed 3 copies elsewhere, and a newcomer starts with no confirmations, so every file it lacks counts as scarce to it until checks confirm otherwise. Copies are then let go after the delay.
- **New files:** most had a subscriber's copy within the hour they were posted. The longest wait was 6 hours on seed 101. On seed 201, one file waited 10 hours, and the last 3 files, posted 5 to 10 hours before the run ended, never got a subscriber's copy: only Alice held them. Sampled fetches found no subscriber copy online 1 time on day 4 on each seed, and 3 times on day 5 on seed 201. Every other sampled fetch succeeded: 1,384 and 1,381 over the run.
- **Cost on day 5,** all nodes together: records 829 and 754 MiB, files 606 and 682 MiB, `have` 1,087 and 903 MiB, piece checks 53 and 47 MiB, relay 0. From day 3 the `have` bytes are more than the file bytes. The mean home on disk was 15.6 and 16.8 MiB.

**Why the newcomer marks missed: how a newcomer learns of peers.** As built, and as ADR 0047 §4.2 says, Kim learns of peers like this, after joining through Bob:

1. Kim's first pull from Bob passes, so Bob is reachable to her. In one connection she introduces herself to Bob and asks him for referrals. Bob takes her as a potential peer. He answers the question with nothing, because he refers only to nodes that have served him a checked record, and she hasn't yet.
2. Kim asks a reachable peer for referrals once a day, so she asks Bob again a day later. The ADR says so: she's "told of others when she next asks, a day later".
3. Until then, Kim gains peers only when others introduce themselves to her and then serve her a checked record. That means newcomers who join through her, or nodes Bob refers her to once he has tried her.

So in her first day, Kim has 3 peers other than Alice only if at least 2 nodes find her that way. The runs show exactly that (newcomers whose contact wasn't Alice):

| Later newcomers who joined through her in her first day | Met, seed 101 | Met, seed 201 |
| --- | --- | --- |
| None | 278 of 501 | 276 of 522 |
| 1 | 134 of 261 | 135 of 251 |
| 2 or more | 163 of 170 | 163 of 163 |

The first 20 subscribers joined through Alice. 19 of them were online all their first day, and 3 of those met the mark on each seed, since Alice isn't counted.

The newcomers that served nothing (73 and 84) are the same problem at its worst. All of them joined on day 1 or 2 and had only their contact as a peer through their first day. No subscriber named them as a reachable peer or partner at the end, so no contact made one of them reachable in 4 or 5 days of daily introductions. Their contacts were among the best-known subscribers: a median of 110 and 100 others named each one, against 21 and 23 for the contacts of newcomers that served. A well-known Bob is referred widely, so new nodes may introduce themselves to him every day. He takes at most 8 introductions a day and holds at most 32 potential peers, and a full table drops the new one. Or he took Kim and his tries of her failed: 3 failed tries exclude her for 30 days. The run kept no debug logs, so it can't say which: **unresolved finding.**

The find-peers miss comes from the node as designed, not the harness. The harness picks each newcomer's contact at random among earlier subscribers online, as the marks describe. The contacts of the newcomers that served nothing had as many newcomers join through them that day as other contacts did (a median of 2). If Bob's tries of Kim failed on the timeouts below, part of the get-work miss could be the harness's.

**Why the founder's share missed on seed 101.** Alice holds every file, and a node fetching a file tries its reachable peers in random order, one at a time, so Alice serves the file whenever she comes first among those holding it. On seed 101's day 3 she served 509 whole files, spread over the day (at most 75 in an hour), against 150 on seed 201's day 3. Why seed 101's day 3 differs isn't established: **unresolved finding.** The second seed met the mark.

**Why sharing missed: unresolved finding.** On day 5, the top 1% of subscribers (10) sent 21% of the community's file bytes on both seeds. That day, only 393 and 404 of the 1,000 subscribers sent any file bytes at all. A subscriber's day-5 upload rises with the number of others that know it (a rank correlation of 0.6 with the number of subscribers naming it a reachable peer or partner). But the best-known 1% sent only 3.9% and 3.4%, so being well known doesn't explain the top 10. The day's file bytes include the sampled fetches, 240 files a day (60 MiB).

**Piece checks that timed out against a peer online** rose from 0 on day 0 to 27,376 and 29,479 on day 5, which is 36% and 40% of that day's checks. In the exploratory run they were 2% to 4%. Over the same days, the process's CPU time for a node's round rose from 16 ms to 154 and 194 ms, and it doubled from day 3 to day 5 with the number of nodes unchanged (from 73 to 154 ms, and from 92 to 194 ms). Whether the timeouts come from the harness's 1 s wait cap on a busier process, or from nodes answering more slowly as their tables grow, isn't established: **unresolved finding.** So is why a round's CPU time keeps growing at a constant size. A timeout drops one confirmation and holds nothing against the peer.

*Correction (2026-12-07):* the count named "timed out against a peer online" counted every unreachable check of a peer that was online, whether it ran out of time or failed otherwise. These runs didn't record which, so how many of these were timeouts isn't known. The diagnostic below records where each check stopped.

**Acceptance (the maintainer, 2026-12-06):** the run is accepted as completed. Part 1's missed marks stay missed, as unresolved findings, and the marks stay as written. Before part 1 runs again, a diagnostic establishes causes, not tuned settings. The target, the retirement delay and the peer limits stay unchanged until its evidence supports a specific amendment. It covers:

- **CPU and timeouts:** why a round's CPU time grows at a constant size, and whether the timeouts come from the harness or the nodes. It starts with 300 subscribers for 6 days, with CPU profiles on days 4 and 5, and scales to 1,000 if that doesn't reproduce the behaviour. It includes a comparison that isolates the cost of the simulator's decision record.
- **Newcomers' work:** introductions received and dropped by reason, potential-peer table occupancy, tries and their failures, and the causes of exclusions. It distinguishes temporary unreachability from dishonesty, and checks whether the 30-day exclusion falls on legitimate newcomers.
- **Sharing:** for records and for files, who was offered each piece of work, who held it and who served it.
- **Copies and surveys:** over-replication, fetches blocked by room, fetch decisions that moved nothing, connection attempts, and `have` traffic in both directions.

ADR 0047 is to be amended so that an unsuccessful referral ask doesn't use up a newcomer's daily turn: one first ask, then up to 6 unsuccessful retries a peer in any 24 hours, at least an hour apart. Stage 5 doesn't finalize its assumptions about newcomers' access to standing until legitimate newcomers are shown to have reasonable opportunities to do useful work.

### Part 1's diagnostic: runs A and B (2026-12-07)

Both runs had 300 subscribers for 6 days on seed 101, waits for a peer capped at 1 s, decisions recorded, CPU profiles at hours 96 and 120, and the harness pinned to 8 cores. Each was `osp-hosting growth --seed 101 --subscribers 300 --days 6 --wait-secs 1 --perf-hours 96,120`, under `notes/run.sh`, about 2 hours of wall time.

- **Run A** is the nodes as built, with the trace counters of #420 and nothing else changed. Its marks repeat the diagnostic's first run within noise.
- **Run B** is run A with the referral retry (ADR 0047 §4.2, amended 2026-12-07, #421) and nothing else changed.

| Mark (part 1's, at 300 subscribers) | Run A | Run B |
| --- | --- | --- |
| The founder isn't the source, from day 3 | Met: at most 5.9% of file bytes from Alice | **Missed:** 6.9%, 11.1% and 17.1% of file bytes on days 3 to 5 |
| The founder's upload doesn't grow | Met: 0.87× | Met: 1.60× |
| Newcomers find 3 peers other than Alice in their first day (of 284 online all of it) | **Missed:** 164, after 10 hours at the median | **Missed:** 215, after 2 hours at the median |
| Newcomers serve a record or a whole file (of 300) | **Missed:** 265 | **Missed:** 270 |
| Copies spread | Met | Met |
| Shared fairly: the top 1% sent at most 10% on day 5 | **Missed:** 14.5% | Met: 7.7% |

**What run A showed about fetching.** A fetch asked the node's reachable peers in random order, one at a time.

- **Failed fetches asked the wrong peers.** On day 5, 107,449 of 107,861 failed fetches were offered only peers that had already said they don't hold the file. No failed fetch was offered a peer known to hold it, and those peers delivered every time they were asked.
- **The files weren't scarce.** A node fetches a file while it has confirmed fewer than 3 copies elsewhere. On day 5, 111,662 of 111,938 picks were of files the picking node had confirmed no copy of, yet in about 85% of them 10 or more other nodes held the file online.
- **The same files were picked again and again.** On day 5, 9,299 pairs of a node and a file made the 111,938 picks; 6,263 pairs were picked 10 times or more, one of them 212 times.
- **Piece checks ran out of time only while connecting.** The checks that couldn't reach a peer that was online all failed after connecting, without running out of time (on run B's day 5, 1,343 of 1,344). The report's "timed out against a peer online" was a misnomer, as corrected above.

So the fetch problem is mainly choosing sources: the node ignored what it knew of each peer's copy. It doesn't come from scarcity. That's run C (below).

**What run B showed about referral retries.** A node asks a reachable peer for referrals, and with the amendment it asks again an hour later when the answer was empty.

- **The first retry does most of the work.** On day 5, 3,058 of 9,098 first retries brought a referral, and 4 of 260 sixth retries.
- **The node's 64 retries a day ran out on 89 to 164 nodes a day from day 3**, mostly nodes past their first day, and 17 newcomers in their first day. The 64 stays provisional.
- **CPU and traffic rose.** A node's round took 58.2 ms of CPU on day 5 against 46.0 in run A, `have` answers rose by a third, and peak memory went from 4.09 to 4.94 GiB. Referral connections didn't rise (33,697 against 36,316 on day 5).

**Open findings in run B.** Its missed marks are recorded as missed. They are findings still to be resolved, not exceptions.

- **The founder's share** missed for the first time. Alice's own upload rose: on day 5 she sent 115 whole files, against 48 in run A, while all subscribers together fetched 671 against 814. Her share rose both because she sent more and because there was less to share. Why she sent more isn't established. Run C records who fetched from her, what else they could have asked, and how many subscribers knew her.
- **Newcomers' peers.** 69 of the 284 still had at most 2 peers other than Alice after their first day. 34 of them joined in the last 6 hours of day 2, the day 210 newcomers arrived. Of their 510 introductions, 465 were turned away as too many: the subscribers they introduced themselves to had already taken their 8 introductions for the day. More retries can't help them: they made 415 retries in their first day, and 16 brought a referral. Run C records whose introductions took those 8 places and when, without changing the limit.
- **Newcomers' work:** 270 of 300 served a record or a file, against 265 in run A.

**Acceptance (the maintainer, 2026-12-07):** #421 is accepted, and the referral amendment kept. Run B is accepted as a completed diagnostic run. Its missed marks stay open findings to be resolved, not exceptions. Next is run C, on run B's settings and workload, with the choice of a file's sources (ADR 0047 §4.4, amended 2026-12-07) as its only change. Alongside it come Alice's upload and the introductions turned away, measured without changing any limit. No 1,000-subscriber run and no formal 5.6 run come before run C is reviewed.

### Part 1's diagnostic: run C (2026-12-07)

Run C is run B with the choice of a file's sources (ADR 0047 §4.4, amended 2026-12-07, #422) and nothing else changed: the same settings, seed and workload.

| Mark (part 1's, at 300 subscribers) | Run B | Run C |
| --- | --- | --- |
| The founder isn't the source, from day 3 | **Missed:** 6.9%, 11.1% and 17.1% of file bytes on days 3 to 5 | **Missed:** 15.1%, 18.5% and 18.4% |
| The founder's upload doesn't grow | Met: 1.60× | Met: 1.30× |
| Newcomers find 3 peers other than Alice in their first day (of 284 online all of it) | **Missed:** 215, after 2 hours at the median | **Missed:** 214, after 2 hours at the median |
| Newcomers serve a record or a whole file (of 300) | **Missed:** 270 | **Missed:** 264 |
| Copies spread | Met | Met |
| Shared fairly: the top 1% sent at most 10% on day 5 | Met: 7.7% | Met: 5.9% |

**What run C showed.**

- **Picking sources works.** Failed fetches on days 2 to 5 fell from 220,095 to 27,712. A node's round took about the same CPU (45.7 ms against 46.4).
- **Picks still repeat.** On day 5, 55% of picks were of a file the node had already picked that day, and 597 pairs of a node and a file were picked 10 times or more. A node fetches while it has confirmed fewer than 3 copies, so it goes on picking files that 3 or more online nodes hold. Exploring found a new holder in 0.5% of attempts.
- **The budgets are full of old files.** By the end, the files of days 0 and 1 were held by about 240 of 300 subscribers, and those of days 4 and 5 by 10 to 12. The median node held 43 files, 33 of them from days 0 and 1. Nothing was let go for room.
- **Alice's share is structural.** On days 4 and 5, Alice was the only known holder in 178 of the 180 transfers she made. She posts every file, so for a while she is often its only holder, and she's a reachable peer of about 100 subscribers against about 40 for a subscriber. Her upload in MiB stayed flat; her share rose as the others fetched less.
- **Newcomers' introductions are taken by settled nodes.** A contact's 8 introductions a UTC day were filled by settled subscribers within about 2 hours. 62 of the 70 newcomers short of peers were turned away every time they introduced themselves.
- **Busy peers were filed as out of reach.** On day 5, 1,209 of the 1,455 piece checks that couldn't reach a peer online ended with the peer closing the connection as busy (its 32 places for strangers taken). No path heard that close as busy, as ADR 0047 §4.2 (busy peers, amended 2026-12-07) describes.

**Open findings in run C.** Its missed marks are recorded as missed: the founder's share, newcomers' peers and newcomers' work. They stay open findings, not exceptions. The maintainer's review (2026-12-07) orders the corrections, one a run: run D hears busy peers as busy; run E stops settled nodes taking newcomers' introductions; scarcity comes after. Alice's mark doesn't change.

### Part 1's diagnostic: run D, busy peers (aims, set before it ran)

Run D is run C with busy peers heard as busy (ADR 0047 §4.2, amended 2026-12-07) and nothing else changed: the same settings, seed and workload, and the harness's rounds still all at once, so it compares with C. The 32 places for strangers stay.

**Its aims:**

1. **Busy is never filed as out of reach.** No piece check of a peer online is out of reach with a busy close as its innermost cause (run C: 1,209 on day 5), and no exclusion has a busy try among its failures.
2. **No busy peer loses its confirmation or gets the 2-hour leave-out.** A busy piece check of a confirmed copy keeps it confirmed, counted as kept.
3. **Asking again waits for the delay.** An endpoint that answered busy isn't asked again by any path until its wait ends. Busy answers that come while a wait is going on are only to asks made before it began.
4. **Every mark of part 1 is reported against run C,** met or missed, with no mark changed.

**What it records** (the report's "Busy peers" section, beside C's sections):

- busy answers by path (pull, try, `have`, referral, piece check, fetch), and those that came during a wait;
- waits begun (first, longer, at 30 minutes) and ended early by an answer;
- asks passed over during a wait, by path, and known holders left out of a fetch's sources;
- files not picked as their known holders were all waiting, apart from files with no source;
- confirmations kept through a busy check;
- potential peers dropped without an exclusion, and the Busy column of the tries;
- on the serving side, by day: connections refused as all 32 places were taken, community requests refused, the times a node's last place was taken, the nodes that refused any and those whose places were all taken, Alice's refusals, the most refusing nodes, and the most strangers one node held at once.

Run as before: `osp-hosting growth --seed 101 --subscribers 300 --days 6 --wait-secs 1 --perf-hours 96,120`, decisions recorded, pinned to 8 cores. No 1,000-subscriber run and no formal 5.6 run come before run D is reviewed.

### Part 1's diagnostic: run D (2026-12-07)

Run D is run C with busy peers heard as busy (ADR 0047 §4.2, amended 2026-12-07, #423) and nothing else changed: the same settings, seed and workload, and the harness's rounds still all at once. The 32 places for strangers stayed.

| Mark (part 1's, at 300 subscribers) | Run C | Run D |
| --- | --- | --- |
| The founder isn't the source, from day 3 | **Missed:** 15.1%, 18.5% and 18.4% of file bytes on days 3 to 5 | **Missed:** 12.5%, 21.1% and 16.7% |
| The founder's upload doesn't grow | Met: 1.30× | Met: 1.14× |
| Newcomers find 3 peers other than Alice in their first day (of 284 online all of it) | **Missed:** 214, after 2 hours at the median | **Missed:** 232, after 2 hours at the median |
| Newcomers serve a record or a whole file (of 300) | **Missed:** 264 | **Missed:** 280 |
| Copies spread | Met | Met |
| Shared fairly: the top 1% sent at most 10% on day 5 | Met: 5.9% | Met: 6.4% |

**Its aims, judged.**

1. **Busy is never filed as out of reach: met.** No piece check of a peer online was out of reach with a busy close as its cause (run C: 1,209 on day 5). Unreachable checks of a peer online on days 2 to 5: 0, 0, 15 and 16 (run C: 68, 160, 422 and 1,455). No potential peer was excluded, in either run.
2. **No busy peer loses its confirmation or gets the 2-hour leave-out: met.** 31 busy checks of a confirmed copy kept it confirmed (1 on day 4, 30 on day 5). The words noted against copies equal the unreachable piece checks and fetch attempts (on day 5, 2,993 and 4,394), so none of the 746 busy checks, or the busy fetch, added one.
3. **Asking again waits for the delay: met.** Every path asks whether an endpoint is waited for before asking it anything (pulls, tries, `have`, referrals, piece checks, a fetch's sources and the files picked). On every day no busy answer came during a wait and no wait ended early: no endpoint answered anything while it was waited for.
4. **Every mark is reported against run C,** above, none changed.

**What run D showed.**

- **Alice is the busy peer.** On day 5 she refused 1,347 of the 1,920 connections refused as busy and 4,637 of the 4,638 community requests, and her places were all taken 325 of the 378 times any node's were. The requests she refused hit her limit of 16 community connections served at once, not her 32 places for strangers. Of the day's 6,520 busy answers, 5,744 were to pulls of records; 149 waits reached 30 minutes.
- **Little else moved.** A node's round took 45.2 ms of CPU (run C: 45.7). Failed fetches on days 2 to 5: 28,204 (27,712). Picks still repeat: 51% of day 5's picks were of a file the node had already picked that day (55%), and 1,025 pairs of a node and a file were picked 10 times or more on days 3 to 5, as in run C. Alice sent 209, 113 and 97 whole files on days 3 to 5 (193, 81 and 99).
- **Keeping confirmations costs a little.** On day 5, `have` answers rose 6%, and a sampled node's database grew from 9.8 to 12.6 MiB, its rows of copies from 4,217 to 6,806.
- **Day 2's files spread slowly.** Of the files posted on day 2, the day 210 newcomers joined, 90% had a holder other than Alice within 6 hours and 3 holders within 16, the slowest 10 and 19 (run A: 3 and 6, the slowest 8 and 9; run B: 0 and 4, 2 and 8; run C: 3 and 6, 4 and 8). File 57 had no holder but Alice for 9 hours. At day 2's end 53 of 60 files had 3 reachable copies (run C: 57; runs A and B: 60). It passed: the files of days 3 to 5 spread as fast as in run C or faster, and the copies mark, from day 4, is met. In hours 59 to 65 Alice sent 9 whole files (run C: 115) while answering about as many `have` asks (495 against 511), her copies were piece-checked less (606 against 1,001), and the fetches almost never left her out for a wait. It ended at a UTC midnight, test hour 77.9: piece checks passed went from 167 in hour 76 to 4,404 and 14,116 in the next two, and Alice sent 48 and then 83 whole files.
- **The runs' UTC days didn't line up.** The harness's test clock started when each run was launched, so a UTC day, and with it each UTC day's allowance (a node's 600 estimating checks and 2 a file, the 8 introductions a subscriber takes, a node's tries), began at a different test hour in each run: during day 2's arrivals at hour 65.8 in run A, 63.9 in B, 58.2 in C and 53.9 in D. D's began earliest, and D is the one slow on day 2. One run doesn't establish that as the cause, and the busy waits may play a part. It weakens every comparison of marks between runs A to D, the newcomers' too: their introductions are counted by UTC day.

**Open findings in run D.** Its missed marks are recorded as missed: the founder's share, newcomers' peers and newcomers' work. They stay open findings, not exceptions. Also open:

- **27 checks of a peer online ended "closed"** (14 on day 4, 13 on day 5; run C: 54 and 246): the checking node's own side had closed the connection, and the run kept no record of how. They might be busy closes missed: a connection the pool hands over already closed shows only its last reason. Not established.
- **Day 2's slow spread,** above.

**For the scarcity review (the maintainer, 2026-12-07).** A request about a copy that goes unanswered (a `have` or a piece check that ran out of time or couldn't connect) says nothing of the copy; an explicit no (a `have` answer without the file, a piece check the peer couldn't back) does. Scarcity is to tell them apart. As built, a piece check that can't reach the peer ends the copy's confirmation and keeps its claim, and a `have` left unanswered while a copy is being released deletes the peer's row of that copy, claim and confirmation, as a no does (`release_checked` passes it to `note_claims` as holding nothing). Busy answers do neither since run D. Unchanged until the scarcity review. Whatever it decides, neither a busy answer nor an unanswered request is the fresh confirmation a release needs: only a piece check that passes then counts toward letting a copy go.

**Acceptance (the maintainer, 2026-12-07):** run D's aims 1 to 3 are accepted as met, with the 27 unexplained closes kept as an open finding. Its missed marks stay as recorded. The harness gets a fixed clock, and counts how a check's connection had closed. Run D is repeated on them (run D2), then run E on the same clock. The connection limits (32 places for strangers, 16 community connections served at once), the referral limits, the scarcity thresholds and the marks don't change.

### Part 1's diagnostic: run D2, run D on a fixed clock (aims, before it runs)

Run D2 is run D again: the nodes as in run D (#423), the same seed, workload and settings, the rounds still all at once. Two things change, neither of them what a node does:

- **A fixed clock.** The test clock starts at run C's start, 2026-12-07T13:47:48.382Z (`--clock-start`), so its UTC days begin at the test hours run C's did: 10.2, 34.2, 58.2 and so on. Every report now states its hour 0.
- **How a check's connection had closed.** An unreachable piece check that failed after connecting records whether its connection was still open when it failed, closed already when the connection pool handed it over (by the reason showing then, as a connection keeps only its last), or closed during the check (by the first reason heard). A reason is the peer's busy close, another close by the peer, one by the checking node, or otherwise (out of time, reset). Reported for checks of a peer online and of one away.

The report also gains a table of how soon each day's new files had holders other than Alice, the measure above. So run D2 against run C changes only the busy amendment, and against run D only the clock.

**Its aims:**

1. **Every mark of part 1 is reported against runs C and D,** met or missed, none changed.
2. **Run D's aims 1 to 3 are judged again.**
3. **Day 2's spread:** hours from posting to a first and a third holder other than Alice, by the day posted, against runs C and D, with Alice's whole files, `have` answers and piece checks served by hour through day 2's arrivals. If run D2 spreads day 2's files as run C did, the UTC day's placement is the likelier cause; if as run D did, the busy waits are. One run suggests a cause, it doesn't establish one, and is reported as such.
4. **The checks that end "closed":** how their connections had closed. A busy close among the unreachable ones would be a busy answer missed.

Run: `osp-hosting growth --seed 101 --subscribers 300 --days 6 --wait-secs 1 --perf-hours 96,120 --clock-start 2026-12-07T13:47:48.382Z`, decisions recorded, pinned to 8 cores. Run E follows on the same clock. No 1,000-subscriber run and no formal 5.6 run come before runs D2 and E are reviewed.

### Part 1's diagnostic: run D2 (2026-12-07)

Run D2 is run D on the fixed clock (#424): the same nodes, seed, workload and settings. Its hour 0 was 2026-12-07T13:47:48.6Z, so its UTC days began at test hours 10.2, 34.2, 58.2, 82.2 and so on, as run C's did. It took 2.1 hours of wall time.

| Mark (part 1's, at 300 subscribers) | Run C | Run D | Run D2 |
| --- | --- | --- | --- |
| The founder isn't the source, from day 3 | **Missed:** 15.1%, 18.5% and 18.4% of file bytes on days 3 to 5 | **Missed:** 12.5%, 21.1% and 16.7% | **Missed:** 11.5%, 21.5% and 26.6% |
| The founder's upload doesn't grow | Met: 1.30× | Met: 1.14× | Met: 1.61× |
| Newcomers find 3 peers other than Alice in their first day (of 284 online all of it) | **Missed:** 214, after 2 hours at the median | **Missed:** 232, after 2 hours at the median | **Missed:** 213, after 2 hours at the median |
| Newcomers serve a record or a whole file (of 300) | **Missed:** 264 | **Missed:** 280 | **Missed:** 268 |
| Copies spread | Met | Met | Met |
| Shared fairly: the top 1% sent at most 10% on day 5 | Met: 5.9% | Met: 6.4% | Met: 6.8% |

**Its aims, judged.**

1. **Every mark is reported against runs C and D,** above, none changed.
2. **Run D's aims 1 to 3 are met again.** No piece check of a peer online was out of reach with a busy close as its cause, and no potential peer was excluded. 22 busy checks of a confirmed copy kept it confirmed (2 on day 4, 20 on day 5), and the words noted against copies equal the unreachable piece checks and fetch attempts (on day 5, 2,443 and 3,459), so none of the busy checks or fetches added one. No busy answer came during a wait, and no wait ended early.
3. **Day 2's files spread as in run C.** If D2 spread them as C did, the UTC day's placement was the likelier cause of D's slow day 2, and it did. One run suggests that; it doesn't establish it. Waiting for a UTC midnight isn't gone, though: in all three runs it comes back on day 3, in the midnight stall below.

   | Files posted on day 2 | Run C | Run D | Run D2 |
   | --- | --- | --- | --- |
   | Hours until 90% had 1 / 3 holders other than Alice | 3 / 6 | 6 / 16 | 1 / 4 |
   | The slowest file, to 1 / 3 holders | 4 / 8 | 10 / 19 | 2 / 16 |
   | With 3 reachable copies at day 2's end (of 60) | 57 | 53 | 59 |

   Runs C and D are measured here by #424's table, re-rendered from their saved data.
4. **The checks that end "closed" weren't busy answers missed.** There were 12 on day 4 and 12 on day 5 (run D: 14 and 13). Every one had been closed by the checking node itself before the connection pool handed it over. None was closed as busy, and none by the peer. They are recorded below as a separate defect.

**What run D2 showed: the midnight stall.** In all three runs, from test hour 73 the nodes went on picking files to fetch, but almost no fetch completed until the next UTC midnight. In hours 60 to 72 fetches completed at about 180 to 420 an hour.

| | Run C | Run D | Run D2 |
| --- | --- | --- | --- |
| UTC midnight after hour 73 (test hour) | 82.2 | 77.9 | 82.2 |
| Hours with fewer than 50 fetches completed | 73 to 83 | 73 to 77 | 73 to 83 |
| Fetches completed an hour in them | 1 to 42 | 1 to 26 | 0 to 17 |
| Files picked an hour in them | 427 to 491 | 464 to 533 | 479 to 552 |
| Piece checks passed an hour in them | 234 to 537 | 167 to 372 | 119 to 506 |
| Piece checks passed as the UTC day turned | 19,911 in hour 82 | 4,404 and 14,116 in hours 77 and 78 | 19,880 in hour 82 |
| Fetches completed an hour after | 198 and 162 (hours 84, 85) | 89, 299 and 443 (hours 78 to 80) | 73 and 238 (hours 84, 85) |

- **Run C stalls as D and D2 do,** and it doesn't have the busy amendment, so the busy waits don't cause the stall.
- **Some new files waited for the midnight too.** Of the files posted in hours 73 to 81, 3 of 9 waited until hours 83 and 84 to reach 3 holders other than Alice in run C (files 61, 63 and 66), and 6 of 9 waited until hours 82 to 84 in D2. The rest reached 3 holders within 2 hours. In run D, 4 of the 5 posted in hours 73 to 77 waited until hour 78. D2's slowest file of day 2 (file 58, posted in hour 66) also waited until hour 82. Why more of D2's new files waited than C's isn't known: the busy waits may play a part, or the two runs may differ on their own, which run E's repeat measures.
- **Run D's slow day 2 also ended at a UTC midnight,** though it wasn't this stall. D's slow files were posted in hours 59 to 67, 5 to 13 hours into its UTC day, while fetches of older files went on completing at about 200 to 300 an hour. Five of the seven reached 3 holders in hour 78, just after its next midnight (77.9).
- **Alice sent few whole files during the stall,** 0 to 4 an hour after its first hour, while answering about 60 to 75 `have` asks an hour, about as many as before it.
- **A likely mechanism, not established.** A node may make 2 estimating piece checks of a file a UTC day, and 600 in all. Once they are spent it can't confirm copies, so every file it holds fewer than 3 confirmed copies of stays wanted, at the same rank: the fewest confirmed first, at random among equals. Its fetches then go to old files that many others hold but that it has to explore for, and those fail: on day 3, 7,818 fetches failed, all with none sent. A new file from Alice is one among hundreds in that draw. With 2 checks a file a day, a node also can't reach 3 confirmations of a file in one UTC day by checks alone. The runs don't count checks refused by either allowance, or files left out before checks are chosen, so which allowance ran out isn't recorded. Nor is it known why the stall starts at hour 73 in all three runs. Picks of a file with no peers to fetch from also start in hour 72, 80 an hour in runs C and D and 120 in D2, and stay at that rate: not explained.

**Also in run D2.**

- **Alice's share rose further.** On day 5 she sent 137 whole files (run C: 99, D: 97) while the other subscribers sent 378 (440 and 485). Her share rose both because she sent more and because the others fetched less. She was still the busy peer: on day 5 she refused 2,185 of the 2,714 connections refused as busy, and all 5,347 of the refused community requests.
- **Little else moved.** A node's round took 45.8 ms of CPU (run C: 45.7, D: 45.2). Failed fetches on days 2 to 5: 23,845 (27,712 and 28,204). 57% of day 5's picks were of a file the node had already picked that day (55% and 51%).

**Open findings in run D2.** Its missed marks are recorded as missed: the founder's share, newcomers' peers and newcomers' work. They stay open findings, not exceptions. So does the midnight stall, in runs C, D and D2.

**A separate defect, lower priority: the connection pool hands over connections already closed.** 24 piece checks on days 4 and 5 were given a connection the checking node had itself closed. The pool (iroh-util 0.7's `ConnectionPool`) dials again when a peer's connection has closed by the time a request reaches it, so these closed after that, or by a path it doesn't cover. Which isn't established. Such a check counts as unreachable, which ends the copy's confirmation, so a peer online loses a confirmation it shouldn't. 24 of the days' 113,568 checks.

**Acceptance (the maintainer, 2026-12-07):** run D2 is accepted. Its missed marks and the midnight stall stay open findings. Run E comes next, before any change to scarcity, and adds diagnostics of the check allowances. After run E, the same binary runs again with the same clock, seed, workload and settings, to measure how much two runs differ on their own. The scarcity amendment then gets targeted exploratory runs, then full measured runs and their repeats, to establish that the correction works reliably before stage 4.6 is completed. The pool's closed connections are a separate, lower-priority defect. The resource limits and the marks don't change.

### Part 1's diagnostic: run E, introductions apart from asks for referrals (aims, before it runs)

Run E is run D2 with one change to what a node does: introductions apart from asks for referrals (ADR 0047 §4.2, amended 2026-12-07). A node introduces itself only while it has fewer than 4 usable reachable peers. At 4 it stops, and it starts again after an hour with fewer. It still asks for referrals as before. The founder's endpoint is counted as any other. An introduction is answered accepted, already known or deferred. An accepted or known introduction isn't sent to that peer again for 24 hours. A deferred or unanswered one may be sent again an hour later, at most 7 times in 24 hours. The receiver's limits and checks don't change, and the mark is still 3 peers other than Alice. The seed, workload, settings and fixed clock are D2's, so run E against run D2 changes only the introductions.

The harness gains diagnostics, none of them changing what a node does:

- **Introductions sent,** counted where they were sent: by answer, by why one wasn't sent (the node had its peers, the peer had acknowledged it, or it was too soon or too often), the times nodes stopped and resumed, and the subscribers still introducing themselves at each day's end.
- **Who reaches whom,** at each day's end: the groups of subscribers joined by reachable peers with Alice left out, the largest, the subscribers outside it and those with no subscriber as a peer; how many subscribers name each one a peer, and the share of those names that goes to the most named 1%; and the subscribers naming Alice.
- **The checks' allowance.** By day, the survey rounds, the files due a check in them, and of those the ones left out before any check was chosen, as the node's 600 were spent or the file had had its 2; then the checks taken, and those refused as one allowance was spent meanwhile. By hour, over the nodes online: those with all 600 spent, the checks left on the median node, the files that had had their 2, and the files left out.
- **Picks by the file's age,** and by the copies the picking node had confirmed against the nodes holding the file online at the last hour's end.
- **Estimates against holders,** at each hour's end: pairs of a node online and a file it lacks and wants (fewer than 3 copies confirmed elsewhere), and of them those 3 or more other nodes held online.
- **Each download's eligible sources:** the known holders among them, and all of them.

**Its aims:**

1. **Every mark of part 1 is reported against runs C, D and D2,** met or missed, none changed.
2. **Run D's aims 1 to 3 are judged again.**
3. **Introductions keep to the amendment.** None is sent while the node has 4 usable reachable peers, none to a peer that accepted or knew it in the last 24 hours, and none to a peer more than once an hour or 7 times a day. Introductions sent and turned away, against run D2, and newcomers' first-day peers and the hours to them, against all three runs.
4. **The subscribers stay one graph.** At each day's end, any group of subscribers that reaches the others only through Alice, any subscriber with no subscriber as a peer, and how evenly they're named, are reported. Run E is the first run to record this, so no earlier run compares.
5. **The midnight stall is described, if it recurs.** Hour by hour through day 3: which allowance was spent, how many files were left out before checks were chosen, what the picks went to by the file's age and its holders online, and how many wanted pairs were of files 3 or more others held online. One run suggests a mechanism; it doesn't establish one.

Run: `osp-hosting growth --seed 101 --subscribers 300 --days 6 --wait-secs 1 --perf-hours 96,120 --clock-start 2026-12-07T13:47:48.382Z`, decisions recorded, pinned to 8 cores. Then the same binary file runs again with the same command (run E's repeat), so the differences between the two measure how much runs differ on their own. Nothing about scarcity changes before both are reviewed.

### Part 1's diagnostic: run E (2026-12-07 and 08)

Run E is run D2 with introductions apart from asks for referrals (#427), on D2's fixed clock: hour 0 was 2026-12-07T13:47:48.6Z, so its UTC days began at test hours 10.2, 34.2, 58.2, 82.2, 106.2 and 130.2. The same binary file ran three times with the same command. Run e2 is the measured run and e3 its repeat, one after the other on an idle machine; run e ran earlier while the machine was in use, and is a third sample. Each took about 2 hours of wall time.

| Mark (part 1's, at 300 subscribers) | Run C | Run D | Run D2 | Run e2 | Run e3 | Run e |
| --- | --- | --- | --- | --- | --- | --- |
| The founder isn't the source, from day 3 (file bytes on days 3 / 4 / 5) | **Missed:** 15.1 / 18.5 / 18.4% | **Missed:** 12.5 / 21.1 / 16.7% | **Missed:** 11.5 / 21.5 / 26.6% | **Missed:** 8.8 / 24.7 / 16.3% | **Missed:** 11.4 / 27.0 / 17.6% | **Missed:** 8.9 / 19.0 / 18.8% |
| The founder's upload doesn't grow | Met: 1.30× | Met: 1.14× | Met: 1.61× | Met: 0.82× | Met: 1.00× | Met: 0.88× |
| Newcomers find 3 peers other than Alice in their first day (of 284 online all of it) | **Missed:** 214 | **Missed:** 232 | **Missed:** 213 | **Missed:** 280 | **Missed:** 280 | **Missed:** 279 |
| Newcomers serve a record or a whole file (of 300) | **Missed:** 264 | **Missed:** 280 | **Missed:** 268 | Met: 300 | Met: 300 | Met: 300 |
| Copies spread | Met | Met | Met | Met | Met | Met |
| Shared fairly: the top 1% sent at most 10% on day 5 | Met: 5.9% | Met: 6.4% | Met: 6.8% | Met: 7.8% | Met: 6.8% | Met: 9.6% |

**Its aims, judged.**

1. **Every mark is reported against runs C, D and D2,** above, none changed. Newcomers' work is met for the first time, in all three runs. The founder's share and newcomers' peers are missed in all three.
2. **Run D's aims 1 to 3 are met again,** in all three runs. No piece check of a peer online was out of reach with a busy close as its cause, and no potential peer was excluded. Busy checks of a confirmed copy kept it confirmed (e2: 3 on day 4 and 52 on day 5; e3: 6 and 102). One busy answer in e2 came during a wait, on day 2, to an ask made before the wait began, as run D's aim 3 allows. The unreachable checks of a peer online that failed after connecting had all been closed by the checking node before the pool handed them over (e2: 43 on days 2 to 5; e3: 27; e: 58): the pool defect recorded under run D2.
3. **Introductions keep to the amendment.** The sending nodes counted each introduction sent and each one not sent, by why. The receivers' counts agree with theirs every day in all three runs: taken with accepted, known with known, and too many and full with deferred. The harness doesn't check the rules pair by pair; they hold by the node's code and its tests. 301 times in e2 a node stopped introducing itself at 4 peers, and none started again. At day 5's end no subscriber was still introducing itself.

   | | Run D2 | Run e2 | Run e3 |
   | --- | --- | --- | --- |
   | Introductions received, days 0 to 5 | 98,193 | 914 | 910 |
   | Turned away as too many | 48,040 | 10 | 6 |
   | Newcomers with 3 peers other than Alice in their first day (of 284) | 213 | 280 | 280 |
   | Hours to them: median / 90th | 2 / 10 | 2 / 4 | 2 / 4 |

4. **The subscribers stayed one graph.** At every day's end in all three runs, with Alice left out, the subscribers formed one group, with none outside it and none without a subscriber as a peer. The most named 1% held 2.5% to 6.9% of the names (the most on day 0, with 30 subscribers). On day 5 the median subscriber was named a peer by 52 others in e2 and 50 in e3, but by 19 in run e: the run with the machine in use came out with fewer peers named, the reason the measured pair ran on an idle machine.
5. **The midnight stall recurred, and didn't end at a UTC midnight.** From hour 75 to 77, fetches completed fell below 50 an hour and stayed there to the run's end, while the nodes went on picking files.

   | | Run e2 | Run e3 | Run e |
   | --- | --- | --- | --- |
   | Hours with fewer than 50 fetches completed | 75 to 143 | 77 to 143 | 76 to 143 |
   | Fetches completed an hour in them | 1 to 40 | 1 to 38 | 1 to 45 |
   | Files picked an hour in them | 123 to 1,224 | 208 to 892 | 249 to 1,179 |
   | Nodes with all 600 checks spent, in any hour | 0 | 0 | 0 |
   | Checks left on the median node at hour 143 | 371 | 371 | 375 |
   | File-rounds due a check left out as the file had had its 2, days 3 / 4 / 5 | 98.3 / 98.0 / 97.7% | 98.3 / 98.0 / 97.7% | 98.3 / 98.0 / 97.7% |
   | Wanted pairs of a file 3 or more others held online, hours 72 to 143: the median hour (the least) | 97% (85%) | 100% (87%) | 100% (91%) |
   | Picks of a file with no copy confirmed elsewhere, days 3 / 4 / 5 | 93 / 99 / 100% | 93 / 99 / 99% | 94 / 99 / 100% |
   | Downloads with no known holder among their sources, days 3 / 4 / 5 | 92 / 99 / 99% | 93 / 99 / 99% | 94 / 99 / 99% |

   - **It isn't the node's 600.** No node spent its 600 checks in any hour of the three runs. Run D2's likely mechanism is ruled out.
   - **The file's 2 a UTC day is the allowance that binds.** About 98% of the file-rounds due a check on days 3 to 5 were left out as the file had had its 2 that day, the same in all three runs to 0.1%, and it refused another 22,000 to 35,000 checks a day once they were chosen.
   - **The files wanted were mostly well held.** Nearly every wanted pair from hour 72 was of a file 3 or more other nodes held online. Nearly every pick on days 4 and 5 was of a file the picking node had confirmed no copy of, and nearly every download had no known holder among its sources, so it explored peers nothing current was known of. Those said they didn't hold it or weren't reached: on day 5 of e2, 17,091 and 17,876 of 34,973 attempts. A node that didn't know where a file was treated it as a file to fetch.
   - **A midnight resets the file's 2, but no fetches follow.** In the hour each UTC day turned (test hours 82, 106 and 130), 30,500 to 36,700 checks passed and the wanted pairs fell (e2, hour 82: from 7,381 to 3,728), then climbed back through the day. Fetches completed in those hours: 1 to 34. In runs C, D and D2 fetches came back for an hour or two after the midnight that followed hour 73 (D2: 73 and 238 in hours 84 and 85); in run E they didn't. Why isn't known.
   - **New files still spread.** Copies spread is met in all three runs. In e2, files posted on days 3 to 5 had 3 holders other than Alice 0 to 2 hours after posting at the median and 2 to 7 hours at the 90th, and the sampled fetches got 239 to 240 of 240 a day.
   - **What it cost.** Failed fetches on days 2 to 5: 53,683 in e2 and 48,127 in e3, against D2's 23,845. Fewer picks found no peers to fetch from (D2: 2,872, 2,742 and 1,518 on days 3 to 5; e2: 479, 480 and 6), so more fetches started, and failed. And as the other subscribers fetched few whole files (e2: 111 on day 4 and 137 on day 5, Alice 115 and 73), Alice's share of file bytes stayed over 10%.
   - **Hour 72, partly explained.** The picks with no peers to fetch from that began at hour 72 come at 20 an hour, one node's rate. In run E, 400 of day 3's 479 were subscriber 272's, in its first day, stranded when its only contact went away (below). It made 400 in runs C and D2 too, beside other newcomers'. Why the stall itself begins at hour 72 isn't known. In that hour the nodes online fell from 298 to 283 as day 3's absences began, the first after the last subscriber joined in hour 71, and picks rose from 215 to 1,007 (e2). The timing coincides; no cause is established.

**The newcomers that stayed short.** Two are the same subscribers in every run since run C, and two circumstances account for all of them.

| Subscriber | Joined (test hour) | Short in | Its contact in its first day |
| --- | --- | --- | --- |
| 28 | 21 | C, D, D2, e, e2, e3 | 23: online 3 of the 24 hours, away from hour 24 for more than a day |
| 272 | 68 | C, D, D2, e, e2, e3 | 173: online 4 of the 24 hours, away from hour 72 for about 46 hours |
| 251 | 66 | D2, e2, e3 | 126: online all of it |
| 250 | 66 | e2 | 104: online all of it |
| 287 | 70 | e3 | 252: online all of it |
| 220, 260, 290 | 62, 67, 70 | e | 218, 177 and 7: online all of it |

- **A contact away (28 and 272).** The seed fixes who joins when, through whom, and who goes away when, so these two meet the same absence in every run: a reproducible gap, not variation between runs. Each introduced itself to its contact, which took it, asked it for referrals once or twice, was answered empty, and then had no one else to ask until its contact came back. Subscriber 272 is the node behind the picks with no peers to fetch from on day 3: 400 in its first day, in runs C, D2 and E. Six newcomers online all their first day had a contact away for more than half of it, the same six in every run; four of them found their peers anyway.
- **A contact online that answered empty (the others).** A subscriber refers only its reachable peers, and only to a reachable peer. A potential peer becomes reachable when the subscriber pulls from it and the first thing asked, the community's founding record, checks out, whether or not the subscriber held it already; only a record it lacked counts as work (ADR 0047 §4.2). These newcomers' contacts took their introductions and answered all 7 asks of the day empty, so none completed such a pull from the newcomer in its first day. Why isn't known: whether the contact didn't try the newcomer, or tried and failed, isn't recorded pair by pair. It's looked into apart from scarcity, without widening who is answered and without letting a founding record count as work. (Corrected 2026-12-08: this paragraph first said a newcomer had to serve its contact a record the contact lacked.) All of them joined in hours 62 to 70, the last hours of the joining. In e2 and in e3, 2 of the 51 that joined in hours 66 to 71 with a contact online stayed short, and none of the 227 that joined earlier with a contact online. Which of the late ones stay short varies from run to run.

**Also in run E.**

- **Two runs on their own differ about this much.** Between e2 and e3: the founder's share on day 3, 8.8% and 11.4%; Alice's upload ratio, 0.82× and 1.00×; picks on day 5, 22,307 and 16,570; failed fetches on days 2 to 5, 53,683 and 48,127. Fetches completed on days 3 to 5 (1,243, 226 and 210; 1,187, 246 and 202), introductions sent (914 and 911) and newcomers with their peers (280 and 280) came out nearly the same.
- **A node's round took 47.2 ms of CPU in e2 and 47.9 in e3** (D2: 45.8).

**Open findings in run E.** Its missed marks are recorded as missed: the founder's share and newcomers' peers. They stay open findings, not exceptions. So do the stall from hour 72, which no longer ends at a UTC midnight, the newcomers whose only contact is away, those whose contact answers empty, and the pool's closed connections.

**Acceptance (the maintainer, 2026-12-08):** run E is accepted, and the introductions amendment stays. The two overnight runs establish a substantial and reproducible improvement in newcomers' participation without splitting the network. The short newcomers are looked into without delaying scarcity. Scarcity comes next, as an ADR proposal before any implementation, keeping three decisions apart: which files need investigating, their availability uncertain; which need another copy, on evidence that justifies one; and which copies can be released, on enough freshly verified copies elsewhere. Release stays strict: unverified claims are never enough to delete a copy that may be needed. The proposal addresses the file's 2 checks a day, repeated unsuccessful picks, too many copies of the back catalogue, and the hour-72 transition. Alternative policies are explored in smaller controlled runs before another full measured run, with dishonest claims, busy holders, files really scarce, subscribers leaving, and budgets nearly full. The marks, the 3-copy target and the release delay don't change unless a separate design review finds a reason. Measured runs keep the fixed clock and an idle machine, and the chosen correction is repeated before any run at 1,000 subscribers.

### Room for several files (2026-12-09)

ADR 0051's exploratory runs found files posted once the budgets were full getting few copies. A diagnostic then followed each such file at each subscriber (`late.rs`), in part 1's world at 60 subscribers for 5 days (seed 101, run E's fixed clock), under variants A and B.

**What it found.** Each late file's record and a holder were known within hours, and nearly every node held room for it, but few fetched it. The plan held room for one file at a time, so a node waited for one copy to be let go (0 to 72 hours) before the next file could come. On days 3 and 4 the 60 nodes picked 33 to 41 copies a day to go, against the 60 copies a day the 20 new files needed. At the end, 89% (A) and 92% (B) of the copies held were past the target. No release was cancelled, so the leading guess, claims expiring before the release, didn't hold. Under B, files eligible for a day or more took room first: by day 4 a median of 12 sat ahead of each new file, and no file posted on day 4 got a copy besides Alice's.

**Room for 8 files.** The same world, with room for 1 file and for 8:

| | A, room for 1 | A, room for 8 | B, room for 1 (the diagnostic) | B, room for 8 |
| --- | --- | --- | --- | --- |
| Files with 3 reachable copies at the end, of 100 | 81 | 100 | 57 | 100 |
| Copies spread: files a day old with 3 reachable copies at 95% of hours, of 80 | **Missed:** 74 | Met: 80 | **Missed:** 52 | Met: 80 |
| Copies let go / of them, those that left their file under 3 copies | 81 / 0 | 518 / 0 | 77 / – | 512 / 0 |
| Files let go by two or more nodes in the same hour | 2 | 51 | – | 42 |
| The founder isn't the source: file bytes on day 4 | 15.0% | 26.2% | 8.7% | 32.1% |
| Downloads unneeded | 2,192 | 2,456 | 2,327 | 2,614 |

- Files posted on days 3 and 4 reached 3 holders within 3 hours at the most under A and within 1 hour under B. B's files ahead fell to a median of 0.
- The new files' copies came fast, but past the target: under A with room for 8, late files ended with about 16 copies each, and their first copies came from Alice's node. On day 4, 126 of the 241 whole files fetched came from her, 81 of them with no other holder known to the fetcher. That is why the founder's share rose.

**The fault world.** ADR 0051's fault world, variant A, for 7 days on seeds 51 and 52, with room for 1 file and for 8:

| | Seed 51, room for 1 | Seed 51, room for 8 | Seed 52, room for 1 | Seed 52, room for 8 |
| --- | --- | --- | --- | --- |
| Copies let go / of them, those that left their file under 3 copies | 40 / 0 | 148 / 0 | 29 / 0 | 135 / 0 |
| Let go, then the file had none reachable within a day | 1 | 2 | 0 | 0 |
| Files lost at the end | 1 | 1 | 1 | 1 |
| New files: hours to a third holder (median) | 16 | 0 | 22 | 0 |
| File-hours with no reachable copy | 933 | 815 | 388 | 367 |
| Files under the target after the correlated departure (never back) | 22 (17) | 31 (18) | 17 (6) | 20 (8) |
| The founder's share of file bytes | 67.6% | 57.3% | 71.4% | 55.4% |
| New copies unneeded | 20 | 95 | 22 | 76 |

- The file lost in every run is the world's older file, whose only holder left before anyone copied it.
- Seed 51's correlated departure took 3 nodes with room for 1 and 4 with room for 8. Seed 52's took 2 in both.
- Honest holders answered "not held" to more checks (9 and 16 with room for 1, 22 and 23 with room for 8): each had let its copy go after it claimed it. In 5 of them, the copy went less than 10 minutes before the check, so a claim made in those minutes could have been taken for a lie (ADR 0051's 10-minute rule). The runs don't keep the claims' times, so 5 is the most it could be.

**Decided (2026-12-09):** room for 8 files is the node's default ([ADR 0047 §4.4, amended](../decisions/0047-community-subscriptions-and-hosting.md)). Left open: copies of new files far past the target, the founder's share, and the 10-minute rule's effect on honest holders.

### The claim hold and the per-file upload limit (2026-12-09 and 10)

These runs failed, and they're kept as the evidence for the change of direction that followed them.

**What was tried.** Two amendments of 2026-12-09 ([ADR 0047 §4.4](../decisions/0047-community-subscriptions-and-hosting.md)):

1. **The claim hold.** Kim's copy waiting to go stays until 11 minutes after she last named it in a `have` answer, so Jimmy, checking her claim, never hears "not held" within the 10 minutes in which he would take it for a lie.
2. **The per-file upload limit.** Alice's node sends at most 1 or 3 whole copies of one file an hour, and answers busy past that, so later fetchers copy from the first holders.

**What the hold did.** Every `have` answer that named the copy started the hold again, whoever had asked. Each subscriber asks each of its peers about every file of the community once an hour, so the busier the community, the less often a copy is ever left unnamed for 11 minutes:

- In part 1's world at 60 subscribers, each node was asked about 45 times an hour by day 4, and named each copy it held about every 80 seconds. Copies picked to go almost never went: they kept their room, and new and late files found none.
- In the fault world, with 23 nodes asked about 11 times an hour each, copies went hours late (the median wait from being picked to going rose by 4 hours on seed 51 and 11 on seed 52), and fewer new copies were made.

The cause is in the rule itself, not in the run: a node asked about a copy more often than every 11 minutes can't let it go.

**The fault world.** Variant A, room for 8 files, 7 days, without the hold (the runs above) and with it:

| | Seed 51 | Seed 51, hold | Seed 52 | Seed 52, hold |
| --- | --- | --- | --- | --- |
| Copies let go | 148 | 116 | 135 | 93 |
| New copies useful | 60 | 45 | 85 | 61 |
| File-hours with no reachable copy | 815 | 949 | 367 | 798 |
| "Not held" from honest holders, after a copy let go by the checked path | 17 | 2 | 6 | 8 |
| Of them, the copy let go less than 10 minutes before the check | 4 | 1 | 1 | 0 |
| "Not held" after a copy let go for the owner's lower budget | 5 | 5 | 17 | 13 |
| "Not held" after unsubscribing | 0 | 2 | 0 | 2 |

The hold did what it was for on the checked path, and wasn't meant to cover the owner's limits or unsubscribing. The "not held" answers the earlier runs couldn't place were all copies let go for the owner's lower budget, which the world sets on one node at the start of each day.

**Part 1's world.** 60 subscribers, 5 days, seed 101, variant A, room for 8 files. Without the hold (the run above), and with it under three upload limits:

| | No hold, no limit | Hold, no limit | Hold, 3 copies an hour | Hold, 1 copy an hour |
| --- | --- | --- | --- | --- |
| Copies let go | 518 | 80 | 112 | 94 |
| Files with 3 reachable copies at the end, of 100 | 100 | 79 | 82 | 76 |
| Files with no reachable copy at the end | 0 | 9 | 2 | 7 |
| New files' copies 6 hours after posting (median) | 10 | 4 | 4 | 4 |
| Fetches failed | 1,009 | 1,407 | 1,835 | 4,297 |
| Alice's upload (MiB) | 143.2 | 110.6 | 102.4 | 90.0 |

- With the hold, 558 copies were picked to go in the run without a limit; 80 went, none were cancelled, and the rest were still waiting at the end.
- The limit cut Alice's upload by 7% at 3 copies an hour and by 19% at 1, with 30% and three times as many failed fetches, and didn't change how fast new files spread. As every one of these runs had the hold, they can't choose the limit's number.

**Decided (2026-12-10):** the hold is off by default, a setting for tests only ([ADR 0047 §4.4, amended](../decisions/0047-community-subscriptions-and-hosting.md)). Reviewing these runs, the maintainer asked why every subscriber polls every other about every file. Ordinary subscribers counting each file's copies to keep 3 of everything is what made both the hold and the 10-minute rule necessary. The review that followed moves long-term preservation to administrative nodes in a later stage; stage 4 keeps ordinary distribution. The per-file limit waits for that stage 4.

## Stage 4 as amended: the measured run's marks (accepted 2026-12-10)

Stage 4 is now ordinary distribution ([ADR 0047, amended 2026-12-10](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-10-ordinary-distribution-now-preservation-later)). Nobody counts copies, so the marks of 2026-12-03 above don't fit it: they stay as the record of the design tried first. These replace them for the amended stage. They're written against the amended aims, and each mark reads from counters and recorded decisions the nodes and the harness write, built with parts B to F. The maintainer accepted them on 2026-12-10 with decisions and clarifications, all made below. Every result above stays as it is. A missed mark is reported as missed and explained, and any exception is named; no mark is changed after its run.

**The aims, as amended.**
1. Content doesn't depend on its author or the founders being online.
2. Content spreads by real demand.
3. Small communities get fair resources.
4. Subscribers keep control of their hardware.
5. Useful work never grants authority by itself.

### Common to every part

- **Settings, as built, unchanged for the run:**
  - **Distribution.** A post's files count as new for 7 days. A community's round fetches at most 2 files.
  - **The first fill.** A file counts once 3 peers were asked about it; the deadline is 48 hours of the node's online time. A round asks at most 3 questions, each about up to 256 files, and each peer at most hourly.
  - **The growing wait.** 2 hours, then 4, then 8, and the guard every 4th round.
  - **Hosting notifications.** They go after up to an hour; a node queues at most 1,024. An author's node keeps 64 announcers a file and checks 60 an hour. It names 3 an answer, 16 a file a day, and 8 a day to one asker.
- **The per-file upload limit: 3 whole copies of one file an hour,** in every part (the maintainer, 2026-12-10: provisional). The node has none unless set, and the runs of 2026-12-09 and 10 couldn't choose it, as all had the claim hold. Part 1 also runs once with no limit, reported apart: Alice's upload per new post, and how soon new posts spread, with and without it.
- **Authors post as their nodes' owners,** with valid signed profiles, so parts D and E run. Every node sends hosting notifications. Part 1 runs once more with none (`--no-notifications`), reported apart: what named holders add. Each control differs from part 1's run in that one setting only, with the same seed, settings and workload.
- **Owners open files** (viewing demand, new to the harness). Each subscriber online opens 5 files a day, at random hours: 3 posted in the last 2 days and 2 older, each picked at random (the maintainer, 2026-12-10). Without it, nothing would tell viewing from automatic prefetch. Concentrated popularity, a few files most owners open, is a later scenario of its own ([below](#not-in-this-run-1)).
- **Time online counts.** A mark with a deadline applies to the nodes online for enough of it: at least the deadline's length in all, from its start. The others are reported apart, with their hours online, never left out.
- **Unavailable isn't lost.** Wherever files without a copy are counted, the report gives two numbers: files with no reachable copy, and files with no copy held anywhere. Every part counts both across the whole catalogue, not only the files a mark covers, for the preservation stage (9b) to start from.
- **Real nodes on simnet,** a round every 3 minutes of test clock, with the 1 s wait cap.
- **Amended 2026-12-13** (the maintainer): ordinary worlds keep every node online from the time it joins, as nodes are always on and a node offline is a fault. Outages, seeding then leaving, and the troll are tested only as faults, in scenarios of their own. The worlds below that send 5% of the subscribers away each day ran that way, and their results and missed marks stay as they are.
- **A permanent assumption since 2026-12-20** ([ADR 0006](../decisions/0006-desktop-first-always-on-node.md#amendment-2026-12-20-continuous-operation-is-a-permanent-assumption)): home nodes run continuously, as network infrastructure. Nothing in this stage's worlds or results changes: Alice's outage, seeding then leaving and the troll were already scenarios of their own, and what they found stays recorded as found in a fault.
- **Seeds:** each part on one seed, given in its report. A part that misses a mark runs once more on a second seed, and both results are reported. Parts 1 and 8 run again on a second seed when they meet their marks too, where the time allows (the maintainer, 2026-12-10).
- **Every part reports:**
  - availability: each hour, files with a reachable copy;
  - reachability: the sampled fetches;
  - the run's peak memory, and each node's disk and traffic, split into records, media, `have`, profiles, hosting notifications and relay bytes.
  - CPU is reported, not marked.
- **Transfers by cause**, in every part that has posts, reported:
  - viewing demand: files opened, and the fetches that causes;
  - automatic prefetch: the first spread and the first fill;
  - distribution: whole files sent, by why the receiving node wanted them;
  - what last kept each copy that turnover let go, and each copy still held at the end. How much of what stays was kept by automatic fetches alone.

### Part 1: one community growing from 20 to 1,000 subscribers (aims 1 and 2)

The world of 2026-12-03, with owners opening files. Alice founds it and posts 20 files of 256 KiB a day. Subscribers join in waves through earlier subscribers: 20 on day 0, 100 by day 1, 300 by day 2 and 1,000 by day 3. The run goes to day 6. Each subscriber's budget holds about 40 files. Each day, 5% go away for 6 to 48 hours. Harness: `osp-hosting growth`, with opening files to add.

| Case | Mark |
| --- | --- |
| The founder isn't the source | From day 3, at most 10% of the records and file bytes subscribers receive each day come from Alice's node |
| The founder's upload doesn't grow with the community | Alice's community upload on day 5 is at most 2× her upload on day 1, though subscribers grew 10×. Reported with her upload per new post |
| New posts reach subscribers | On days 3 to 6, each new post's file is held, within 6 hours of posting, by 95% of the subscribers online for those 6 hours |
| Newcomers find peers | Every subscriber online for at least 24 hours of its first day has at least 3 reachable peers other than Alice within 24 hours of joining |
| Newcomers get work | Every subscriber who joined by day 4 and was online for at least 24 hours by day 6 has served a checked record or a whole file to another subscriber by day 6 |
| Shared fairly | The top 1% of subscribers by upload send at most 10% of the community's media bytes on day 5 |
| Asks that fail stay under the old survey | Each day, subscribers' failed asks average at most 1,100 a subscriber, the timed survey's questions. The most any one node made is reported, by cause and outcome. So is what the asks cost, failed and not: messages, connections opened, bytes and CPU time a subscriber a day |

**Size first.** A trial at 1,000 nodes for 2 hours of test clock measures the cost before the run, since ordinary distribution's costs aren't the counting design's. If the 6 days would take more than about 24 hours, the run has fewer subscribers, not fewer days (the maintainer, 2026-12-10): the days of turnover and of a grown community stay whole. A smaller run is reported as that, and part 1's acceptance at 1,000 stays open. That changes the run's size, never a mark.

### Part 2: one node in 20 communities, all catching up at once (aim 3)

Kim's node subscribes to 20 communities at once, each with 6 other subscribers who already hold it. One has 2,000 files of 64 KiB and 5,000 records, 4 have 200 files, and 15 have 10 to 20 files and a few dozen records. Kim's budget is a quarter of what all 20 want. Kim also follows 5 authors, who post one post with media each hour. Harness: new.

| Case | Mark |
| --- | --- |
| Small communities get what they ask | Every community wanting less than an even share holds all its records within 24 hours, and the files of its posts of the last 7 days |
| The share holds | In every round, no community holds more than its share plus one file. The owner's budget and a community's own limit hold at every round, with nothing over |
| Turns | Every community is pulled at least once every 2 rounds, day 0 included |
| Fetch places | On day 0, every small community's first file starts fetching within 30 minutes |
| Ordinary work isn't behind | A followed author's new post and its media reach Kim's node at a 95th percentile within 10% or one round of the same run with no communities |
| Response times | 50 feed requests while every community catches up: the 95th percentile within 10% or 20 ms of the same with none, whichever is larger |
| 20 fills at once | Reported: each community's fill questions a round, and all of them together |

### Part 3: the author and founders offline (aim 1)

One community, 50 subscribers, 200 files, owners opening files, the churn of 2026-12-03: each day, 5 subscribers away for 6 to 48 hours, and 2 with lowered budgets for a day. Alice and the 2 other founders go offline for good at the start of day 3. On day 5, 5 new subscribers join through subscribers' contacts. The run goes to day 35, so the introductions (below) are measured 30 days after they join. Harness: new.

| Case | Mark |
| --- | --- |
| Content in circulation stays | Every file opened or posted in the 7 days before the founders left that a subscriber held then is still held by a subscriber on day 10. A file whose last copy turnover let go for a wanted file is reported with why: too little room for what was wanted (a shortfall, reported as that), or turnover breaking its rule (a miss) |
| Founders not needed | After day 3, no round of a subscriber with a reachable peer online ends with nothing tried but founders. Attempts to reach a founder are reported |
| New subscribers without founders | Day 5's subscribers hold every record within 24 hours. Each one's first fill ends within 48 hours of its online time, with its room full or every file asked about |
| A file outside Kim's peers | With Alice away, so she names nobody: Kim, one of day 5's subscribers, opens a file that only 2 subscribers hold, neither among her peers. She holds it within 72 hours of her online time |
| The introductions connect the community | Of the subscribers holding each file opened in the last 7 days, how many each newcomer has among its reachable peers, 1, 7 and 30 days after joining. Mark: after 7 days, every newcomer online for at least half of them has a holder of 95% of those files among its reachable peers |
| Hours with no copy | Reported per file: the hours with no reachable copy, and why (all holders away, or let go by turnover) |
| The whole catalogue | Reported each day to day 35, of all 200 files and those posted since: files with no reachable copy, and files with no copy anywhere, with when and why each last copy went. Not marked: keeping files nobody opens is the preservation stage's work, and these counts are where it starts |

### Part 4: turnover under pressure (aim 2)

Replaces "many nodes letting go at once", as releases no longer wait. The 50 subscribers of part 3, founders online. Files are 256 KiB, and each subscriber's budget holds 80 of them, full of older files by day 3. On day 3 Alice posts 60 new files at once, so every node needs room for them the same evening. 80 is room for the 60 and a day's opened files besides, so a node can hold all 60 at once by letting older copies go under its rule. It runs again with 10 subscribers below the disk floor (simulated) from day 3, and once with room for 40 files, which can't hold the 60 at once, reported and not marked. Harness: new.

| Case | Mark |
| --- | --- |
| New files come | Delivery: each of the 60 is fetched whole and checked within 24 hours by 95% of the subscribers online for those 24 hours |
| New files stay | Retention: 24 hours after the post, 95% of the subscribers online for those 24 hours hold all 60 at once. With room for 40, reported: how many each holds at once, and what turnover let go for them |
| Turnover keeps its rule | No copy used since a wanted file was posted or opened is let go for it. Read from each `TurnedOver` decision's last use, against the file it made room for (the `Fetch` that follows it in the round): zero means zero |
| Least wanted first | Of the copies let go, the share last used as they came or by an automatic fetch, against those last used for viewing. Reported |
| Disk pressure | Those nodes let go of community copies only, never their own posts, and fetch nothing until they're back over the floor. Files left with no copy: reported |

### Part 5: subscribers telling lies (aims 2 and 5)

The 50 subscribers of part 3, founders online. 5 of them say in every `have` answer that they hold every file, and hold none. 2 more hold every file and serve wrong bytes for one in ten pieces. A run without them, on the same seed, is the comparison. Under ordinary distribution a `have` answer is only a hint for the first fill, so a lie can only change the order a newcomer fetches in. Harness: the fault world's liars, in part 3's world.

| Case | Mark |
| --- | --- |
| Lies don't stop a spread | Each new post's time to reach 95% of the subscribers online, at the median and 90th percentile, within 10% or one hour of the run without liars, whichever is larger |
| Bad bytes never kept | No wrong piece is ever kept. A bad-data peer isn't a partner within one failed piece, for 30 days |
| No penalty without dishonesty | An honest subscriber that lets a copy go, or is out of reach, never loses partner standing, and its answers are never refused. Only wrong bytes count against a node |
| Work grants nothing | No partner, peer, fill answer, hosting notification or name changes any role, membership or vote |

### Parts 6 and 7: owners' limits (aim 4), and unsubscribing and coming back (aims 1 and 4)

As accepted on 2026-12-03 ([part 6](#part-6-owners-limits-aim-4) and [part 7](#part-7-unsubscribing-and-coming-back-aims-1-and-4) above), unchanged: nothing in them counts copies. Under "Nothing is lost here", a file is lost only by the unsubscription itself (a miss) or by too few copies before it (a shortfall, reported as that). Harness: new.

### Part 8: asks that fail (aims 1 and 2)

New with part F. 50 subscribers, founders online, owners opening files, 7 days on one seed. Besides Alice, 4 subscribers are authors who post 4 files a day each at random hours, through the whole run, the troll's day and Alice's outage included. It runs three ways from the same start, with the same seed and posts: as is, with a troll, and with an honest author's outage. Harness: new, built on `growth`'s world at 50 subscribers.

- **The troll.** On day 2, Tom, a subscriber, posts 20 files at once and pulls his cable for good before anyone fetched one.
- **The honest outage.** On day 2, Alice posts 5 files and goes away for 24 hours before anyone fetched one. She comes back without posting for 12 hours, then posts again.

| Case | Mark |
| --- | --- |
| The troll costs little | Each day, subscribers' failed asks with the troll average at most 1,100 a subscriber. All nodes' failed asks a day are reported against the run without him, with what they cost: messages, connections opened, bytes and CPU time |
| Failures don't delay other authors | In the troll's run and in Alice's outage, the 4 other authors' new posts reach 95% of the subscribers online at a median and 90th percentile within 10% or 15 minutes of the run as is, whichever is larger |
| An honest author's files come back | Within 9 hours of Alice's return (the longest wait, 8 hours, and an hour), 95% of the subscribers online then hold each of her 5 files. Within an hour of her next post, all of them that are online |
| No failed file is starved | No subscriber online for the 24 hours after Alice's return has never received one of her 5 files by then. A subscriber that received one and let it go since, for other files' room, had it delivered: it's counted apart, never as starved (amended 2026-12-12). Reported for each: the subscribers that never received it, those that received it and let it go, the rounds from her return to its pick, whether the guard picked it (`FailedPicked`), and the guard's rounds with nothing to pick |

**Amended 2026-12-12** (the maintainer, after [part 8's small worlds](#part-8s-small-worlds-2026-12-11-and-12)): the mark first read "still lacks one of her 5 files then". In the small worlds every subscriber it counted had received the file and let it go a few hours later for newer posts' room: turnover in a full budget, not starvation. The mark now judges delivery. Received means held at a round's end since her return.

### Part 9: a newcomer to a large catalogue (aim 2)

The node test `community_large_catalogue` shows the bounds on 600 files. Here: a community of 20,000 files of 16 KiB, posted over 30 days, held by 40 subscribers, each holding 2,000 picked at random. Kim joins with room for 500. Harness: new, and the fill's `Fetch` decisions gain the peers asked about each file.

| Case | Mark |
| --- | --- |
| Within the allowance | Kim's fill asks at most 3 questions a round, each peer at most once an hour, at most 256 files a question. Reported: questions in all, and against the timed survey's 1,100 a day |
| Unknown isn't scarce | No file is fetched for the fill before 3 peers were asked about it, read from each pick's decision |
| It ends | The fill ends within 48 hours of Kim's online time: full, covered, or out of time. Reported: when its room filled, how many files it knew, held by none or by one, and how many stayed unknown |
| Few holders first | Reported: of the files it fetched, how many of the peers asked held each, against the known files it didn't fetch. What it knows grows round by round, so this is reported, not marked |

### The order

Part 1 first: it's the stage's main claim, and its harness exists. Then part 8, which tests part F. The rest follow, each with its harness built and checked on a small world first. Each part's results go below as it runs, misses included.

### Not in this run

- Keeping files for good, admins' nodes and the keeper list: the preservation stage (9b).
- Telling one machine's endpoints apart: P15.
- Concentrated popularity: a few files most owners open, to see whether what's kept follows demand (the maintainer, 2026-12-10). A later scenario of its own; this run picks opened files at random.
- Real hardware: costs are measured on x86_64. The ODROID M1S on the LAN repeats a node's costs from part 2 in a later step.

### Part 1's results (2026-12-10 and 11)

Four runs of the same world at 1,000 subscribers for 6 days, one after another, from evening to the next afternoon on the maintainer's desktop (the later ones alongside its ordinary use), from main at 577699d (#449), on run E's fixed clock: hour 0 was 2026-12-07T13:47:48.6Z. The size trial put the 6 days at about 9 hours at most, so the run is at full size. Each took 3.6 to 4.5 hours of wall time. The two controls differ from the run on seed 101 in one setting each: no per-file upload limit, and no hosting notifications. The kernel log showed no crashes.

| Mark | Seed 101 | Seed 201 | Control: no upload limit | Control: no notifications |
| --- | --- | --- | --- | --- |
| The founder isn't the source: Alice's share of the file bytes subscribers received, at most 10% from day 3 (her highest day) | Met: 2.6% | Met: 2.6% | **Missed:** 13.1% | Met: 2.8% |
| The founder's upload doesn't grow: day 5 at most 2× day 1 | Met: 2.00× | Met: 1.66× | **Missed:** 3.85× | **Missed:** 2.32× |
| New posts reach subscribers: from day 3, each file held within 6 hours by 95% of the subscribers online for them (of 59 files) | **Missed:** 50, the lowest 63.2% | **Missed:** 44, the lowest 78.5% | Met: 59, the lowest 96.8% | **Missed:** 44, the lowest 67.5% |
| Newcomers find 3 peers other than Alice within 24 hours (of those online all their first day) | **Missed:** 937 of 951 | **Missed:** 939 of 955 | **Missed:** 927 of 951 | **Missed:** 939 of 951 |
| Newcomers serve a record or a whole file (of 999) | Met: 999 | Met: 999 | Met: 999 | Met: 999 |
| Shared fairly: the top 1% sent at most 10% on day 5 | Met: 4.7% | Met: 4.5% | Met: 7.5% | Met: 4.2% |
| Failed asks average at most 1,100 a subscriber a day (the highest day) | Met: 781 | Met: 876 | Met: 113 | Met: 1,046 |

Alice's records were at most 1.0% of what subscribers received from day 3 in all four runs.

**What the runs show.**

1. **The per-file upload limit trades Alice's load for how fast new posts spread.** With the limit, Alice's node sent 25 to 30 whole copies a new post on day 5, against 15 on day 1. Without it, it sent 150 against 38, and her node was again a main source: 10.8% to 13.1% of the file bytes on days 3 to 5. In exchange, every new post reached 95% of the subscribers within 6 hours. With the limit, 9 posts of 59 missed it on seed 101 and 15 on seed 201. The control ran once, on one seed. It points at the limit as a cause of the late posts but doesn't establish it. The limit (3 copies an hour, provisional) stays as set.

   | Alice's whole copies a new post | Seed 101 | Seed 201 | No upload limit | No notifications |
   | --- | --- | --- | --- | --- |
   | Day 1 | 15.1 | 15.2 | 38.4 | 13.7 |
   | Day 5 | 29.9 | 25.2 | 150.1 | 32.1 |

   Asks failed about 7 times less often without the limit (113 a subscriber on day 5, against 781). With it, a new file's first holders answer busy past 3 copies an hour, and more asks reach peers that don't have it yet. The node that asked most on day 5 heard "not held" for 942 of its 1,051 failed asks, all about new posts' files.
2. **What named holders add is small.** In the 6 days, Alice's node named other holders 404 times, and named holders sent 134 whole files. Without hosting notifications, failed asks were higher every day: 1,046 a subscriber on day 5, against 781 with them on the same seed and 876 on seed 201. Alice's upload ratio was 2.32× against 2.00×. The new posts on time, 44 against 50, are within what the two seeds differ by: seed 201 had notifications, and also 44.
3. **Newcomers' peers: close, missed in every run.** 12 to 24 newcomers a run ended their first day with at most 2 peers other than Alice. The rest had 3 within 2 hours at the median and 5 at the 90th percentile. At 300 subscribers (run e2), 280 of 284 had them.
4. **Nothing was lost, and no late file stuck.** In every run, every hour, every file had a reachable copy, and every one of the 1,385 sampled fetches from outside the community worked. Of the files posted on days 2 to 4, subscribers that had joined before held 99.9% of them by the end: all but 27 to 36 of 51,534 pairs, most of them subscribers that never saw the file's record. The only files not widely held at the end were the last two, posted too late to be judged. On seed 201 the last, posted 5 hours before the end, was held by 320 subscribers then, against 955 on seed 101: a slow start like the files that missed, not one the run's end caused.
5. **Cost.** Peak memory 11.3 to 12.0 GiB for the 1,001 nodes; 39 to 46 ms of CPU a node's round. The most failed asks one node made in a day: 1,434 on seed 101, 1,477 on seed 201, 223 without the limit, 1,660 without notifications. The mark is on the average, so these are reported, not marked.

The maintainer's review is next. No mark changes; the misses stay missed.

### Part 8's small worlds (2026-12-11 and 12)

Step 4 of [ADR 0047's order of work](../decisions/0047-community-subscriptions-and-hosting.md#order-of-work): part 8's world at 20, 50 and 100 subscribers, to see the amendment of 2026-12-11 at work and choose its numbers. Main at dbc8601, seed 7, 5 days, on part 8's clock (hour 0 was 2026-12-07T13:47:50Z). The authors and Tom had a subscriber's 11 MB budget, not Alice's, and the six numbers their starting values. Each size ran its three cases from the same start: as is, the troll, and Alice's outage. The three sizes ran side by side on separate cores, 26 to 65 minutes a case. These were exploratory runs, not the measured run. The kernel log showed no crashes.

**What the network does now.** The 20-subscriber world is the first small world's ([#453](https://github.com/Jayotis/open-social-p2p/pull/453)), which ran on the code before the amendment:

| At 20 subscribers | First small world | Now |
| --- | --- | --- |
| Subscribers behind on the community's records at the end | 14 of 15 ordinary subscribers | none, at any hour, in any of the nine runs |
| New posts from day 3: share of the subscribers online holding one 6 hours after its post (median) | 22% to 28% | 100% |
| Wanted files that found no room | about 10,000 a day | none |
| Failed asks a subscriber on the troll's day | 2,182 | 636 |
| Times Tom's files were picked again after failing | 23,498 | 4,530 |
| Copies let go on days 3 and 4 with the troll, against without him | 2.4 and 7.6 times as many | 0.95 times as many, and none for a file that then never came |
| Authors' own posts refused | the run stopped at hour 85 on one | none |

At every size, no record and no wanted file was passed over for room. The subscribers' nodes let copies go for records 39 to 1,367 times a run, and for wanted files 2,242 to 14,569 times, and every file a copy went for came. The authors' nodes held 43 others' copies from about hour 30, a full 11 MB, and posted for three and a half days more with nothing refused. So part 8's larger budget for them is gone ([room in order](../decisions/0047-community-subscriptions-and-hosting.md#as-built-room-in-order)).

**What Tom costs no longer grows with the community.** Each subscriber's node picked his files again about 230 times in the 70 hours after his cable went: 4,530 times at 20 subscribers, 11,527 at 50, 23,131 at 100. His day's failed asks a subscriber were 636, 689 and 737. Each of his files waits at each node 15 minutes after a fetch that brought nothing, then twice as long after each, up to 8 hours.

**Part 8's marks, as read in these worlds:**

| Mark | 20 | 50 | 100 |
| --- | --- | --- | --- |
| The troll costs little: failed asks a subscriber, his worst day, at most 1,100 | Met: 636 | Met: 689 | Met: 737 |
| Failures don't delay other authors: the troll (median / 90th percentile, minutes, against as is) | Met: 9 / 36 against 9 / 24 | Met: 24 / 27 against 24 / 27 | **Missed:** 27 / 54 against 27 / 30, 45 allowed |
| The same, Alice's outage | Met: 24 / 24 | Met: 24 / 27 | Met: 27 / 33 |
| An honest author's files come back: 95% within 9 hours of her return, all within an hour of her next post | Met: 18 of 18, then 18 of 18 | Met: 46 of 46, then 47 of 47 | Met: 93 of 93, then 94 of 94 |
| No failed file is starved, as the mark read then | **Missed:** 5 to 12 lacking a file, of 17 | **Missed:** 10 to 23, of 43 | **Missed:** 6 to 32, of 88 |

**Why "starved" missed: delivery, then turnover.** Every subscriber counted as lacking one of Alice's files at hour 97 had received it. All of them held each of her 5 files from her return to at least hour 86. Each let the file go between hours 89 and 96, most in hours 95 and 96, for newer posts' room. Their budgets were full, and 36 posts a day kept coming. Her files had come about 20 hours earlier, and turnover lets the least lately used copies go first. The mark stays missed as it was read. The maintainer accepted the explanation and [amended the mark](#part-8-asks-that-fail-aims-1-and-2) to judge delivery; the harness now counts never received apart from received and let go.

**Why the troll's 90th percentile missed at 100 subscribers: not yet traced.**
- Seven of the 46 other authors' posts were more than 15 minutes slower with the troll, two of them by far. Subscriber 2's posts at hours 88 and 105 took 132 and 252 minutes to reach 95%, against 30 and 27 without him. Without him, 94 nodes held each at the end of its first hour; with him, 3 and 4.
- Tom's files come back at every node in the same hours. Every node took his records at about the same time, so each file's wait doubles in step everywhere. His files were picked again in waves at hours 51, 52, 54, 58 and 66, then every 8 hours: 74, 82, 90, 98, 106 and 114. That was the same at every size.
- The post at hour 105 went out an hour before a wave. The one at hour 88 was slow in its first hour, before the next wave, so the waves don't explain all of it.
- A node fetches at most 2 files a round in a community, and a new post whose first try failed joins the failed files, ordered by when each last failed. That could put it behind Tom's. It's a possible cause, not a traced one: these runs didn't save each node's decisions.

The maintainer asked for the cause before any change. Two corrections are possible, neither approved:
- a bounded, seeded random spread of each file's wait, so unavailable files don't come due across the community at once;
- telling a new post that failed once from a file pursued for days, without letting an author who posts unavailable files take the fetches.

The same case ran once more with the nodes' decisions recorded: [the trace](#the-trace-of-the-trolls-slow-posts-2026-12-12).

**The six numbers:**

| Number | Starting value | In these worlds |
| --- | --- | --- |
| A file's own wait, and its cap | 15 minutes, doubling to 8 hours | Worked: Tom's cost stays flat a subscriber and under the mark at every size |
| Sources a fetch asks at most | 8 | Never reached: no fetch had more than 8 sources to ask |
| Short source waits, and how many a file gets | 15 minutes, 3 | Never used: no evidence came that a file exists |
| A stalled part goes after | 6 hours | Never used: no fetch stopped partway |

Evidence that a file exists comes, in ordinary distribution, only from part of a file received in a fetch that stopped. No fetch stopped partway in any of the nine runs, so no evidence came, and the short waits never started. New posts spread well without them up to 100 subscribers. The maintainer's choices: keep 15 minutes and 3 short waits, and 6 hours, provisionally; don't piece-check claims yet; and test the three numbers that never came into play in a small world built to bring each about, not in more ordinary worlds.

**Other figures.**
- From day 3, part 1's new-posts mark (each new post held within 6 hours by 95% of the subscribers online) was met at 50 subscribers in all three cases. At 100 it held for 66 of 69 posts as is, 68 of 69 with the troll and all 55 with Alice's outage. At 20 it held for 38 of 69: there, 95% of 18 subscribers means all 18, and the lowest was 16 of 18.
- The whole catalogue, for the preservation stage (9b): at the end, 12 to 16 of about 180 files were held by no subscriber, as is, and none to 4 with Alice's outage. All were Alice's, still on her node, and most were posted in hours 50 to 67. No owner opens those in this world, since owners open only files all three cases post, so turnover let them go first.
- Cost: 22 to 43 ms of CPU a node's round; peak memory 0.4 to 2.0 GiB for the whole world.

### The trace of the troll's slow posts (2026-12-12)

The 100-subscriber troll case ran again on the same code, seed and clock, with each node's decisions recorded (`osp-hosting fails --trace`). For files posted in the last 12 hours, that includes each wanted file a round passed over and why: its own wait, its sources busy, no source, or the round's fetches taken by files before it. With the troll, the other authors' posts reached 95% in a median of 27 minutes and 36 at the 90th percentile, against 54 in the first troll run and 30 as is. The kernel log was clean.

**1. Tom's batch took every node's fetches for about half an hour. Reproduced in both troll runs, and traced.**
- The other authors' posts at hours 50 to 55 were slow both times: 84, 45, 45, 30 and 33 minutes to 95% in the trace, and 81, 54, 48, 45 and 57 in the first run.
- A node fetches at most 2 files a round in a community, and the new posts' files it hasn't tried go newest first. Tom's 20 files, posted at hour 30 and taken by every node at hour 50, were the newest. So each node spent about 11 rounds, two files a round, trying them before anyone else's post.
- At the 88 subscribers that got subscriber 2's hour-50 post more than 30 minutes late, its first fetch came 36 minutes after the post (the median). In the rounds it was passed over as the fetches were taken, 1,948 of the 2,072 fetches that went ahead of it were Tom's.
- An author posting files nobody can send, batch after batch, could hold up every node's new posts for as long as he went on.

**2. The first run's slow posts at hours 88 and 105 didn't come back.** They took 27 and 33 minutes, against 132 and 252. Tom's files still came due in waves every 8 hours, but no post near a wave was slow. The first run saved no decisions, so those two can't be traced. They stay as written, unexplained. Nothing here supports spreading the files' waits at random, or ranking a new post whose first fetch failed above long-failed files: no new post was held behind them.

**3. A busy author's post waited on itself, with or without the troll.** Subscriber 3's hour-76 post reached 13 of the 91 subscribers online more than 30 minutes late, taking 57 minutes to 95%. At subscriber 12:
- The first fetch asked three peers at random, which said they didn't hold it, and the author's node, which answered busy: it sends at most 3 copies of a file an hour.
- The next fetch left the author's node out, as it was waiting out its busy delay. Three more peers said no. Nobody asked was busy, so the fetch counted as bringing nothing, and the post waited 15 minutes, later 30.
- Only the sources asked were judged, though the amendment says a busy peer may hold the file and doesn't make it wait longer. The run as is had 63- and 57-minute posts too, at hours 55 and 60, probably the same, but it recorded no decisions.

**The maintainer's decisions (2026-12-12):** both causes are corrected, as [ADR 0047's amendment of 2026-12-12](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-12-authors-in-turn-and-a-busy-source-left-out) describes, each with a regression test:
- among the new posts' files not yet tried, the authors take turns, by signed identity, the turns going on from round to round;
- a known source left out of a fetch only for its busy delay counts as busy, and the file waits only until that delay ends.

The random spread of waits and the priority of a new post's failed first fetch are deferred. Next: the targeted node tests of the three numbers never used, then this case and its control again on the corrected code; if they meet the marks, the measured runs. Regenerated reports no longer overwrite a run's own: `osp-hosting *-table` prints the report, and writes it only to a new directory given with `--out`. The finished runs' directories are read-only.

### The three numbers, brought about (2026-12-12)

The small worlds never used three of the six numbers. The maintainer asked for a small world built to bring about each, not more ordinary worlds. Each is a node test at the number as built, with a second subscriber, Lee, as the control: the same world, the mechanism turned off.

| Number | Test | At the number as built (Kim) | Control (Lee) |
| --- | --- | --- | --- |
| Sources a fetch asks at most: 8 | `community_cycle_sources` | Nine peers claim file a without holding it; Alice's node holds it. Kim's node asks 8 of the nine, not Alice's: the fetch is cut and brings nothing, so a waits 15 minutes, then comes from the ninth and Alice's. | No limit: asks all ten, Alice's last, and a comes at once. |
| Short waits: 15 minutes, 3 a file | `community_short_waits` | Alice's node sends part of b, then goes away, so b is known to exist. Bob's node, which doesn't hold b, is asked again 16, 32 and 63 minutes on, as b's own wait allows: three short waits, then the 2 hours of a first ordinary no. | No short waits: Bob's node waits 2 hours from its first no. |
| A stalled part goes after: 6 hours | `community_stalled_part` | A part with no bytes for 6 hours 10 minutes, whose file waits out its own wait, goes first for file 5's room. | Parts never stall: file 1, the copy used least lately, goes, and the part stays. |

What they found:
- **The 8 sources and the short waits work as built.** Two first drafts of the tests were wrong, not the code. A claim of a file no post names is forgotten, so the claims must come after the post. Evidence from a fetch is noted before its answers, so a peer's no in that same fetch is already a short wait.
- **A defect in the stalled part, fixed.** A part that had stalled still stayed whenever some ready peer might send its file, even while the file waited out its own wait and so couldn't be tried. In a community of any size some ready peer always might, so the 6 hours would almost never have taken effect. The amendment says a stalled part stays only if its own file may be tried in that round. Now a part whose file is waiting goes as stalled. The test fails without the fix: Kim's node let file 1 go and kept the part.
- **Seen in passing, not changed:** a node with no ready peer for a community picks files but fetches none that round. It asks neither the authors' nodes nor the named hosts, though they don't depend on its peers, and the trace records the pick as a fetch. It came up as Alice's node, the test's only other peer, was away. Whether it matters is for the maintainer.

Next: [part 8's 100-subscriber troll case and its control, on the corrected code](#the-troll-at-100-subscribers-on-the-corrected-code-2026-12-12).

### The troll at 100 subscribers, on the corrected code (2026-12-12)

The small worlds' troll case at 100 subscribers missed its mark. This repeats it and its control on main at 2500b8e, with authors in turn, a busy source left out counted as busy, and the stalled-part fix. The world is the same: seed 7, 5 days, part 8's clock, each author on a subscriber's 11 MB budget. The run as is came first, then the troll, one after the other in the daytime on the maintainer's desktop, alongside its ordinary use, pinned to 6 cores, with the trace on. They took 53 and 61 minutes. The kernel log showed no crashes. Like the small worlds, this is exploratory, not the measured run.

| Run | Code | Median as is | 90th as is | Median, troll | 90th, troll | Mark |
| --- | --- | --- | --- | --- | --- | --- |
| Small world (12-11) | dbc8601 | 27 | 30 | 27 | 54 | **Missed** |
| Trace (12-12) | dbc8601, traced | – | – | 27 | 36 | – |
| Corrected (12-12) | 2500b8e | 18 | 24 | 18 | 24 | Met (allowed 33 / 39) |

Minutes from a post to 95% of the subscribers online, for the 4 other authors' 46 files posted from hour 50. None failed to get there.

- **The troll costs little: met.** On its worst day, day 2, the troll's run had 679 failed asks per subscriber online, against 266 as is. The small world had 737 against 238.
- **New posts came faster as is too.** In the small world, files waited 8,438 times in the run as is. Here they waited 448 times on their own and 7,937 times for a busy source. Most new posts that waited were waiting for their author's node at its upload limit. Now a post waits only until that node's busy delay ends, not 15 minutes and then 30.
- **Three posts were still slow with the troll.** Three files posted at hours 50 and 51, as Tom posted his 20, took 42 minutes against 18 to 24 as is. At each subscriber they reached late, the first fetches brought nothing and the file waited. After that it was a failed file, behind the new posts the node hadn't tried. By then only Tom's files hadn't been tried, so with no other author waiting, his turns took both fetches of each round until each of his 20 had been tried once, about half an hour. Most of the three files came right after that; a few sooner, as a peer's claim put them back in their place. This is the priority of a new post's failed first fetch, which the maintainer deferred on 12-12. The mark was met with it.
- **The small world's slow posts at hours 88 and 105 weren't slower than as is this time.**

Next: the measured runs, part 8 and then part 1, on the same binary.

### Part 8's results (2026-12-12)

Part 8's measured run, on main at 2500b8e: the world of [part 8](#part-8-asks-that-fail-aims-1-and-2) at 50 subscribers for 7 days, seed 108, on run E's fixed clock (hour 0 was 2026-12-07T13:47:49.8Z). Its three cases ran one after another in the daytime on the maintainer's desktop, alongside its ordinary use (a browser, video), pinned to 8 cores, with the nodes' decisions recorded: as is (66 minutes), the troll (82) and Alice's outage (69). Times are rough for that reason. Measured runs go overnight from now on, when the desktop isn't in use. The kernel log showed no crashes. Before each case's event, its post records were handed to three subscribers, then the cable went before any round could fetch a file, as the part describes.

**All four marks met:**

| Mark | Result |
| --- | --- |
| The troll costs little: failed asks a subscriber online, each day, at most 1,100 | **Met.** His worst day, day 2: 653, against 160 as is |
| Failures don't delay other authors: median and 90th percentile within 10% or 15 minutes of as is (minutes to 95%; allowed 27 / 33) | **Met.** As is 12 / 18; the troll 12 / 21; Alice's outage 12 / 15 |
| An honest author's files come back: 95% within 9 hours of her return, all within an hour of her next post | **Met.** Each of her 5 files: 45 of 45, then 45 of 45 |
| No failed file is starved: none never received by a subscriber online the 24 hours after her return | **Met.** None never received; 77 received and let go since, counted apart |

What the network did:
- **Tom's files cost each subscriber about the same as in the small worlds.** His 20 files were picked again 16,803 times in the run, 2,874 of them by the starvation guard. On his day, failed asks a subscriber were 653, against 689 in the small world at 50.
- **Alice's files came back as soon as she did.** Every subscriber online through the 9 hours after her return held all 5 of her files, and every one held them again an hour after her next post.
- **The other authors' posts reached 95% of the subscribers online in 12 minutes at the median, in every case.** 7 of the 77 judged files never reached 95%: 1 as is, 6 with the troll and none with Alice's outage. Each was posted at hours 156 to 160, on the run's last day. They count as slower than any; the 90th percentile met the mark with them.

**What the last days showed: the files the owner opened filled the room.** This is part 1's new-posts mark, reported in each case's report, not part 8's. It is the same in all three cases.
- Six hours after posting, a new post was held by a median 98% to 100% of the subscribers online on days 3 and 4, 87% to 96% on day 5 and 28% to 36% on day 6. Each case missed the mark, for 57 of 141 files as is and with the troll, and 45 of 127 with Alice's outage.
- The posts did arrive. As is, all 36 of day 5's posts reached 95% of the subscribers online at some hour in their first 6, and 21 of day 6's 33. Subscribers let them go within hours for the next ones.
- At the end, read from each node's database, the median subscriber held 26 files it had opened and 3 copies fetched on its own, in all three cases. Six of the 50 held only files they had opened. Its room for files had shrunk from 43 files on day 2 to 29, as the records grew.
- From hour 148, wanted files found no room: 6,581 times as is, 20,513 with the troll and 1,604 with Alice's outage, and never before. The 7 files that didn't reach 95% came in those hours.
- The files Kim opened rank above the copies her node fetches on its own, and only another opened file may take their room. Nothing bounded how much they take, at about 5 opened a day. The maintainer decided a bound the same day: [the files the owner opened take at most half the room for media](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-12-a-bound-on-the-files-the-owner-opened). Most of the rest of the 11 MB was membership vouchers ([below](#membership-vouchers-storage-2026-12-12)).

Part 1's other marks, as each case reports them:
- Newcomers with 3 peers other than Alice within 24 hours: 45 of 47 in each case, missed.
- Newcomers serving a record or a whole file: 50 of 50 in each, met.
- Alice's share at most 10% from day 3: met with the troll and with her outage, missed as is.
- Her upload on day 5 at most 2× day 1's: 2.85×, 3.02× and 2.40×, missed in each.

Part 1's world, not this one, judges these. Here 4 other authors post 16 files a day besides Alice's 20.

Other figures:
- **The whole catalogue at the end:** 34 files held by no subscriber as is, 56 with the troll (his 20 among them) and 9 with Alice's outage. All the others' were Alice's, still on her node. Keeping files for good is the preservation stage's (9b).
- **Cost:** 53 to 57 ms of CPU a node's round, growing from 29 on day 0 to 100 on day 6; peak memory 1.2 to 1.3 GiB for the whole world.

**Part 1 waits.** The maintainer paused its launch until the bound on opened files and the voucher findings are reviewed. Its configuration is kept unchanged.

### Membership vouchers' storage (2026-12-12)

In part 8's measured run, a subscriber's records took 3.85 MB of its 11 MB, and 3.55 MB of that was membership vouchers ([ADR 0048](../decisions/0048-community-standing-and-sponsorship.md#52-membership-vouchers)). The maintainer asked for this to be investigated from existing measurements before part 1 runs again.

**What was read.** Part 1's runs at 1,000 subscribers deleted each node's home after its report, so their databases are gone. What remains is every subscriber's database from four worlds, read without changing anything:
- the small worlds at 20, 50 and 100 subscribers (main at dbc8601, seed 7, 5 days);
- part 8's measured run as is (2500b8e, 50 subscribers, 7 days).

Part 1's hourly counts bound what it could have held.

| | 20, 5 days | 50, 5 days | 100, 5 days | 50, 7 days (part 8) |
| --- | --- | --- | --- | --- |
| Vouchers a subscriber holds (median) | 304 | 1,235 | 2,082 | 2,057 |
| Their bytes in the budget (median) | 0.46 MB | 2.12 MB | 3.65 MB | 3.55 MB |
| Valid at the end | all | all | all | all |
| Expired, or superseded by a renewal | 0 | 0 | 0 | 0 |
| Named as another voucher's basis | 121 | 440 | 634 | 1,038 |
| Enough to prove every member's standing at the end | 157 (52%) | 531 (43%) | 796 (38%) | 1,115 (54%) |
| Issuer and member pairs, of all possible | 304 of 420 | 1,235 of 2,550 | 2,082 of 10,100 | 2,057 of 2,550 |
| Vouchers an issuer signed (median / most) | 16 / 19 | 26 / 36 | 26 / 49 | 41 / 48 |
| The subscriber's database on disk (median) | 4.6 MB | 12.9 MB | 20.5 MB | 20.0 MB |

**How many each subscriber holds, and how many are valid.** Each holds the whole community's vouchers: at 50 subscribers every one held the same 1,235, and at 100 the median held all 2,082. All of them were valid at the end. A voucher is valid for 30 days and renewed after 20, and these runs lasted 5 to 7, so none had expired or been renewed. A second voucher from the same issuer for the same member in the same 10-day period is dropped on arrival, so none is stored.

**How many are kept as evidence.** A voucher names the issuer's own vouchers as its basis: why the issuer was a member when signing. Until a certified roster anchors the chain (stage 7.3), every voucher a kept one names is kept too. In part 8, 1,038 of the 2,057 were named by another. 1,285 vouchers named 8 basis vouchers, the most allowed, though 2 are enough.

**Whether every subscriber needs every voucher.** Not to prove standing now. Two valid vouchers a member from different issuers, and the vouchers they name, prove every member's standing at the end: 38% to 54% of what each subscriber held. That's the latest two, not the smallest set possible. The rest are spares: when one issuer's voucher lapses, another carries the member. Each node does need vouchers for members it never meets, because it derives every member's standing itself (ADR 0048, choice 4: anyone may verify membership).

**What the storage grows with.** Working relationships: an issuer vouches for each member whose node served it on 3 days in the last 30, once its own owner is a recognized member. It doesn't grow with membership as such.
- In these worlds most members serve most others, so pairs approach every member vouching for every other: 72% and 81% of all possible pairs after 5 and 7 days at 20 and 50 subscribers. At 100, 21% after 5 days, still rising: 1,609 were signed on day 4.
- Over time, each working pair renews every 20 days, and the chain is kept until stage 7.3. So a steady community grows by about one voucher per working pair every 20 days.
- ADR 0048 estimated 150 to 300 vouchers a month for 100 members, about 400 bytes each, about a megabyte a year. Measured at 100 members: 2,082 in 5 days, about 1,750 bytes each.

**Why a voucher is 1,750 bytes, not 400.** On average, in part 8:
- the signed content, encoded: 1,051 bytes (base64 of JSON with hex IDs, most with 8 basis IDs);
- the signer's key certificate, repeated in every record: 485 bytes;
- the signature: 88 bytes;
- the signer: 66 bytes.

**At 1,000 subscribers.** Part 1 can't have held many. Its hourly counts record each record sent in answer to a pull. In part 8 those match the vouchers: 568 records a subscriber on day 3, when 534 vouchers and about 36 posts were new. In part 1 on 577699d, a subscriber received at most about 370 records besides posts in the 6 days, at most 0.64 MB even if all were vouchers. The vouching rules haven't changed since. At 1,000 members, vouching starts slowly: an issuer must be recognized itself, and each member needs 3 days of work with each issuer. So vouchers don't threaten part 1's 6 days. What they come to in a community of 1,000 after weeks hasn't been measured: it depends on how many members each node works with regularly at that size.

**What the database holds.** One subscriber in part 8, 20.1 MB on disk:
- **The records' signed bytes,** which the budget counts: 3.85 MB, 19%.
- **The records table in all:** 7.3 MB. Each row also keeps its ID, community and author as hex text.
- **The vouchers' dependencies:** 4.9 MB. That's 13,000 links between vouchers, each stored three times (a table and two indexes) as two 64-character hex IDs.
- **The walk's verdicts:** 1.7 MB, and 1.1 MB of indexes on them.
- **The rest:** about 2 MB.

The budget counts the 3.85 MB; the disk holds about five times as much.

**Nothing changes yet.** These are findings for the maintainer. The questions they raise are ADR 0048's:
- How many vouchers should a member's standing rest on?
- How many basis vouchers should a voucher name?
- Should every record carry its key certificate?
- What should vouchers cost a subscriber at 1,000 members after a month?

### The bound in part 8's world (2026-12-12)

The [bound on the files the owner opened](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-12-a-bound-on-the-files-the-owner-opened), in part 8's world as is: 50 subscribers for 7 days, seed 108, on the same clock, with the bound and its two fixes (#467). It's the exploratory control agreed before part 1, not a measured run: it ran for 65 minutes in the evening, alongside the desktop's ordinary use. The kernel log showed no crashes. Part 8's troll and outage cases weren't run again: nothing here suggests the bound changes what they measure.

**New posts stay with the subscribers now.** Before the bound, on days 5 and 6 a new post reached nearly every subscriber within its first hours, then went to make room for the next. With it, the posts stay:

| Day posted | Held by 95% at 6 hours, before | With the bound | Held at 6 hours by the median post, before | With the bound |
| --- | --- | --- | --- | --- |
| 3 | 36 of 36 | 36 of 36 | 100.0% | 100.0% |
| 4 | 36 of 36 | 36 of 36 | 97.8% | 97.8% |
| 5 | 12 of 36 | 36 of 36 | 87.0% | 98.0% |
| 6 | 0 of 33 | 33 of 33 | 29.8% | 100.0% |

Part 1's new-posts mark, as it reads in this world: 141 of 141 files from day 3 (**met**), against 84 of 141 before. New files had more reachable copies 6 hours after posting: in the 10th percentile 41 subscribers, against 12. Wanted files found no room 0 times, against 6,581 on day 6 before.

**The files Kim opened take about half of her room.** Each day's end, the median subscriber, in MB:

| Day | Room | Records (vouchers) | Opened: keeping their place / past it | Automatic copies |
| --- | --- | --- | --- | --- |
| 2 | 10.9 | 0.2 (0.1) | 2.2 / 0.0 | 8.5 |
| 4 | 10.8 | 2.0 (1.8) | 4.2 / 0.2 | 4.2 |
| 6 | 11.0 | 3.7 (3.4) | 3.5 / 0.0 | 3.8 |

**Unchanged:**
- **The files owners open.** Each day the owners opened as many files as before, their nodes fetched them as often, and as many whole files were sent for them: 158 on day 6, against 165.
- **The other authors' files.** Each reached 95% of the subscribers online in a median 12 minutes, 90th percentile 18, as before. None failed to get there, against 1.
- **The whole catalogue.** At the end, 34 of 252 files had no reachable copy, as before. Keeping every file of the catalogue is [preservation's](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-10-ordinary-distribution-now-preservation-later) work, not this stage's.

Part 1's other marks, as they read in this world:
- **Alice's share** from day 3 is within 10% (**met**), where it wasn't before.
- **Her upload** on day 5 was 2.67 times day 1's, against 2.85 (still **missed**).
- **Newcomers:** 45 of 47 had 3 peers within their first day, as before.

Next: part 1 on seeds 101 and 201, overnight, on main at 441f0d3.

### Part 1 after the bound (2026-12-12 and 13)

Part 1 again, with the [bound on the files the owner opened](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-12-a-bound-on-the-files-the-owner-opened): the same world of 1,000 subscribers for 6 days, on seeds 101 and 201, from main at 441f0d3 (#467), on run E's fixed clock. The two runs went one after the other, overnight on an idle desktop, and took 4.4 hours each. The kernel log showed no crashes. The two controls (no upload limit, no notifications) weren't run again.

| Mark | Seed 101 | Seed 201 | Before the bound: seed 101 / 201 |
| --- | --- | --- | --- |
| The founder isn't the source: Alice's share of the file bytes subscribers received, at most 10% from day 3 (her highest day) | Met: 2.5% | Met: 2.3% | 2.6% / 2.6% |
| The founder's upload doesn't grow: day 5 at most 2× day 1 | Met: 1.76× | Met: 1.67× | 2.00× / 1.66× |
| New posts reach subscribers: from day 3, each file held within 6 hours by 95% of the subscribers online for them (of 59 files) | **Missed:** 50, the lowest 69.4% | **Missed:** 55, the lowest 80.5% | 50, the lowest 63.2% / 44, the lowest 78.5% |
| Newcomers find 3 peers other than Alice within 24 hours (of those online all their first day) | **Missed:** 931 of 951 | **Missed:** 938 of 955 | 937 of 951 / 939 of 955 |
| Newcomers serve a record or a whole file (of 999) | Met: 999 | Met: 999 | 999 / 999 |
| Shared fairly: the top 1% sent at most 10% on day 5 | Met: 4.4% | Met: 4.3% | 4.7% / 4.5% |
| Failed asks average at most 1,100 a subscriber a day (the highest day) | Met: 721 | Met: 713 | 781 / 876 |

Alice's records were at most 1.0% of what subscribers received from day 3, on both seeds.

**What the runs show.**

1. **The same marks met and missed as before, on both seeds.** In part 1's world the bound has little to hold back. Subscribers open 5 files a day, and by day 5 the files Kim opened took 4.2 MB of her 10.9 MB, within the half of the room the bound allows. Records took 0.1 MB. Part 1's subscribers never become members, so no membership vouchers are signed, unlike in part 8's world.
2. **Which new posts miss changes from run to run.** Seed 101 missed 9 files, as before, but only 2 of them had missed before. Seed 201 missed 4, against 15 before; 3 of the 4 missed before too. Every file that missed reached 95% by the end of its 7th or 8th hour.
3. **The first hour is slower; by the third, the posts catch up.** The median new post from day 3, as a share of the subscribers online for it, at the end of each hour after it was posted:

   | Hour | 1 | 2 | 3 | 4 | 5 | 6 |
   | --- | --- | --- | --- | --- | --- | --- |
   | Seed 101 | 16% | 53% | 89% | 99% | 99% | 99% |
   | Seed 201 | 12% | 63% | 94% | 99% | 100% | 100% |
   | Before the bound, seed 101 | 53% | 67% | 98% | 98% | 99% | 99% |
   | Before the bound, seed 201 | 46% | 58% | 95% | 96% | 97% | 98% |

   The slowest tenth of the posts were further behind at hour 3 (20% and 43%, against 80% on both seeds before), and had caught up by hour 6 (92% and 98%, against 93% and 94%).
4. **Why: subscribers fetch new posts' files almost blind.** A new post's record reaches the subscribers within the hour. A node first knows who else holds the file 34 to 40 hours after the post, long after it has fetched the file. On day 3, 975 of 198,609 fetches (seed 101) and 961 of 179,634 (seed 201) started out knowing a holder; the rest asked peers picked at random, and 84% and 81% of those asks were answered "not held". Alice's node named other holders 538 and 561 times in the 6 days. Her 32 places for strangers were all taken about 15,000 times a day. Subscribers' nodes almost never refused a request, and refusals for the per-file limit aren't counted on the serving side. The figures and their causes are in [ADR 0047's amendment of 2026-12-13](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-13-holders-announce-inside-the-community), which the maintainer decided after reading these runs: holders tell their peers when they come to hold a new post's file.
5. **Nothing was lost.** At every hour's end, every file had a reachable copy, and at each day's end all 120 had 3. All 1,385 sampled fetches from outside the community worked, on each seed.
6. **No short wait began, and no evidence was kept,** as in every run since they were added. The amendment of 2026-12-13 leaves them to consolidation.
7. **Cost.** Peak memory 11.7 GiB for the 1,001 nodes, against 11.3 to 12.0 before. CPU: 45 ms a node's round, against 39 to 46.

No mark changes; the misses stay missed. Next: the [holders announce](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-13-holders-announce-inside-the-community) amendment in the small worlds, then part 1 again.

### The small worlds with holders announcing (2026-12-13)

[ADR 0047's amendment of 2026-12-13](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-13-holders-announce-inside-the-community), tried in part 8's world: 50 subscribers, 5 days, seed 7, run E's clock, one binary from main at 6eaf39b. Each change ran against the world without it, then with the others: announcing; the author's first spread; both; both with a holder's own first spread; and no per-file limit, with and without announcing. Every world but the last two had the limit of 3 copies a file an hour. Each ran as is, with the troll and with Alice's outage. The world with both also ran with Alice going away after seeding, with and without hosting notifications. That's 23 runs, in 3 lanes of 4 cores, from 12:27 to 21:41, with the desktop in use playing video. Every run exited cleanly, the kernel log showed no crash, and no fetch or piece check timed out against a peer online. As in every world before these, each day 5% of the subscribers went away for 6 to 48 hours.

| World | Alice's part of the file bytes, days 2–4 | Other authors' posts to 95%: median / 90th (minutes) | Failed asks a subscriber a day | Newcomers with 3 peers in their first day (of 47) |
| --- | --- | --- | --- | --- |
| Without announcing | about 6% | 12 / 18 | 120–187 | 47 |
| Announcing | about 8% | 9 / 12 | 30–50 | 41 |
| The author's first spread | about 25% | 6 / 6 | 47–72 | 47 |
| Both | about 30% | 6 / 378 | 1–3 | 39 |
| Both, and a holder's own first spread | about 29% | 6 / 375 | 0–2 | 40 |
| No per-file limit, without announcing | about 26% | 6 / 6 | 46–71 | 47 |
| No per-file limit, announcing | about 29% | 6 / 6 | 0–2 | 39 |

The runs as is; the newcomers' counts with the troll or the outage were 36 to 42 where announcing, 47 elsewhere.

**Part 8's marks.**

- **The troll costs little:** met in every world. On the troll's worst day, failed asks were 655 a subscriber without announcing, 110 announcing, 83 with the first spread too.
- **Failures don't delay other authors:** met with the troll in every world. With Alice's outage, **missed** in every world announcing (announcing; both; both and a holder's spread; no limit, announcing), met in the other three.
- **An honest author's files come back** and **no failed file is starved:** met in every world.
- **Part 1's newcomers' mark,** read from the same runs and not judged here: missed in every world announcing, met in every other.

**What the runs show.**

1. **Announcing does what it was for, in asking.** Failed asks fell by three quarters, and to almost none with the first spread too. Nodes first tried a holder other than the author 5 minutes after a post at the median, against hardly ever without announcing.
2. **Announcing turned newcomers away.** An announcement from an endpoint the receiving node doesn't know counts as an introduction, and a node takes 8 introductions a community a UTC day from everyone together. Established subscribers announcing to nodes that didn't know them used them up. Sub-0020's 8 were gone by hour 16; without announcing it took 6 all day. Sub-0036 and Sub-0045, which joined through it at hours 17 and 21, were refused as "too many" 21 and 14 times. It refers only to nodes it knows, so they got no referrals, and each had one peer. When Sub-0012 and Sub-0020 went away at hour 24, 4 newcomers whose only peer led through them got no records for 36 to 44 hours while online. Those 4 account for every slow post of the other authors and every outage case missed.
3. **Alice's node wasn't last.** Her own announcement made her node an announced source, asked among the holders: 15 to 17% of her copies. Of all her copies to subscribers, 80 to 90% went to fetches offered no other known holder, while 8 to 10 of the fetching node's peers held the file. She was asked first for 85 to 98% of her copies, against 15% without announcing.
4. **Her share didn't fall.** In a world of 50, her first group is most of the world. With no limit and no announcing she already sent about 21 copies a post in its first half hour.
5. **At 50, the first spread alone is no per-file limit:** the same share and the same speed.
6. **A holder's own first spread changed little.** A day after a post, the median file had 11 reachable copies other than Alice's, against 8.
7. **Going away after seeding.** Alice's 30 minutes online got her 5 files to 42 or 43 of the 45 subscribers online within an hour, with hosting notifications and without. The ones missing were newcomers cut off as in 2. This world shows no difference that part E makes.

No mark changes; the misses stay missed. The maintainer's decisions on these runs, and the changes proposed from them, are in [ADR 0047's second amendment of 2026-12-13](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-13-second-the-author-last-and-holders-found-sooner). From now on, ordinary worlds keep every node online; outages are tested only as faults, in scenarios of their own.

### The small world, every node online, after the corrections (2026-12-14)

Parts 1 to 3 of [ADR 0047's second amendment of 2026-12-13](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-13-second-the-author-last-and-holders-found-sooner) (#478): announcements from senders a node doesn't know dropped, the author's node asked last, no routine absences. Part 8's world as before: 50 subscribers, 5 days, seed 7, run E's clock, no per-file limit, one binary from main at 642ad75. Every node stays online from the time it joins; only the fault scenarios take one away. Three worlds: holders announcing with the author's first spread, as built; neither, the world before the amendments, as reference; and announcing without the first spread, for the maintainer's question whether a first spread's fair share of places is still needed. The first two ran as is, with the troll and with Alice's outage, and announcing also with Alice going away after seeding; the third ran as is. That's 8 runs, in 3 lanes of 4 cores, from 00:11 to 01:46, about a quarter of the wall time the same runs took with nodes going away. Every run exited cleanly, the kernel log showed no crash, and no connection failed before hour 50, when the fault scenarios take nodes away.

| World | Alice's part of the file bytes, days 1–4 | Other authors' posts to 95%: median / 90th (minutes) | Failed asks a subscriber a day, days 1–4 | Newcomers with 3 peers in their first day (of 50) |
| --- | --- | --- | --- | --- |
| Announcing, with the first spread | 27–29% | 6 / 9 | 1–3 | 50 |
| Neither | 24–30% | 6 / 6 | 69–82 | 50 |
| Announcing, without the first spread | 27–28% | 6 / 6 | 1–2 | 50 |

The runs as is; the newcomers' counts were 50 in every case.

**Part 8's marks.**

- **The troll costs little:** met in both worlds that ran it. On the troll's worst day, failed asks were 78 a subscriber announcing and 562 not.
- **Failures don't delay other authors:** met with the troll in both. With Alice's outage, **missed** announcing (90th percentile 75 minutes, 24 allowed) and met not announcing (9). With Alice going away after seeding, announcing, **missed** too (156 minutes).
- **An honest author's files come back** and **no failed file is starved:** met in both.

**Part 1's marks,** read from the same runs and not judged here:

- **The founder's share** (from day 3, at most 10% of the file bytes from Alice's node): **missed** in every world and case, at 27 to 30%.
- **New posts reach subscribers** (from day 3, each held within 6 hours by 95% of the subscribers online): met in every run but one. Announcing, with Alice going away after seeding, **missed**: 54 of 55 files, the lowest file 96, posted at hour 73, at 94%.
- **Newcomers find peers** and **newcomers get work:** met in every world and case, all 50 with 3 peers after 2 hours at the median and 4 at the most.

**Confirmed by the runs.**

1. **Alice is asked when nobody near has the file.** On days 2 to 4, 2 to 7 of her copies a day went to fetches that knew her node from her own announcement, against 97 to 130 in the same world with nodes going away (no per-file limit, announcing, 2026-12-13). The fetching node's peers holding the file numbered 0.2 to 0.7 on average, against 2.6 to 2.8.
2. **Newcomers find their peers** in every world, announcing or not, now that no node goes away.
3. **Her share didn't fall at 50.** In every world a post's author sends about 24 whole copies in its first half hour, about half the subscribers, while its node is the only holder. Then announcing, about 2 more a post in the next 5½ hours; not announcing, none. Alice sends about 600 whole copies a day in every world, about 30 for each of her 20 posts.
4. **The first spread made no difference at 50.** Without it: the same share, the same speed and the same newcomers.
5. **Going away after seeding.** Alice's 30 minutes online got her 5 files to all 50 subscribers within an hour.
6. **Every timeout was against a node away on purpose.** No connection failed before hour 50.

**Not explained or not verified.**

- **That the absences caused the newcomers' misses of 2026-12-13.** It's what the runs suggest, as nothing else changed for newcomers but the dropped announcements of unknown senders; no run separates the two.
- **Why announcing makes authors send about 2 more copies a post after the first half hour.** Not traced.
- **Whether her share falls in larger worlds.** At 50 her first half hour reaches half the world, so it can't; that's for the comparison at 100 and 250.
- **The other authors' slow posts while Alice is away or just back** (a fault scenario's finding, not a gate). Announcing, 6 to 9 subscribers, mostly the same in the outage and the seeding, saw a post's record within the hour and didn't start to fetch it for 1 to 5 hours, in hours 66 to 81. In the outage they also fetched her 5 files 1 to 3 hours after her return, where not announcing they fetched them as she came back. The explanation of 2026-12-13, newcomers cut off by absences, doesn't cover it: no node was cut off. The cause isn't known. As the maintainer decided on 2026-12-14, a miss that shows only in a fault scenario doesn't steer or hold up ordinary distribution; it waits for the work on faults.

**The first spread (the maintainer, 2026-12-14).** No benefit from it has been shown. It stays in the comparisons at 100 and 250, and if they confirm it isn't needed, removing it is favoured.

#### The files no subscriber held at the end

The report counted 26 of 181 files, announcing, as having "no copy anywhere". That label was wrong. The count is of the subscribers' copies: the harness reads each node's copies held for the community and leaves out every file a node holds as its own post's. So an author's node never counts as a holder of its own post, and the count is of files **held by no subscriber**. The analysis now says so, and from the next run on it also counts those still whole at their author's node.

Each of those files, read from the nodes' databases at the end of the runs:

| Run | Held by no subscriber | Whose | Ever held by subscribers | Its author at the end | At the author's node | Deleted |
| --- | --- | --- | --- | --- | --- | --- |
| Announcing, as is | 26 | Alice's | each by 45 to 50 | online, subscribed | all 26, whole | none |
| Announcing, troll | 45 | 25 Alice's, 20 Tom's | Alice's by 45 to 50; Tom's by none | Alice online; Tom away since he pulled his cable, still subscribed | all 45, whole | none |
| Announcing, outage | 4 | Alice's | each by 45 to 50 | online, subscribed | all 4, whole | none |
| Announcing, seeding | 2 | Alice's | each by 45 to 50 | online, subscribed | both, whole | none |
| Neither, as is | 29 | Alice's | each by 45 to 50 | online, subscribed | all 29, whole | none |
| Neither, troll | 50 | 30 Alice's, 20 Tom's | Alice's by 45 to 50; Tom's by none | as with announcing | all 50, whole | none |
| Neither, outage | 4 | Alice's | each by 45 to 50 | online, subscribed | all 4, whole | none |
| Without the first spread, as is | 25 | Alice's | each by 45 to 50 | online, subscribed | all 25, whole | none |

"At the author's node": the bytes on its disk, held as its own post's file, the post's record live and no tombstone for it.

**Confirmed.**

- **No author's original disappeared** in any run. Every file no subscriber held was still whole at its author's node, held as its own post's, its record live; none was deleted. None of the other 4 authors' files is among them.
- **Ordinary turnover can't take an author's own copy.** It lets go only copies held for the community, and never a file the node holds as its own post's (`turnover_order`). The hold on an author's own post's file goes when the author deletes the post (`release_own_post_files`). The other ways a node forgets a file are its owner's acts, blocking or hiding, or a file nothing names any more; none of them is turnover.
- **Every subscriber let the same files go.** Announcing, as is, each of the 26 was held by 45 or more subscribers until 14 to 21 hours after it was posted, then by none 5 to 39 hours later (12 at the median). They're her posts of hours 50 to 83, which only the run as is posts: of the 30 posted then, 26 ended with no subscriber copy and 4 with one. In every run, the files of Alice's counted were among those only some cases post.
- **No owner opened any of them.** Owners open only files every case posts, so these were automatic copies at every subscriber.
- **Each subscriber's room is at most about 44 files** (11 MiB of 256 KiB files, less its records: announcing, as is, every subscriber held 42 or 43 files at the ends of days 1 to 3, and 36 at day 4's, with 350 copies let go for records over the run), and the community posts 36 a day, so the room holds about a day and a quarter of posts.
- **Tom's 20 files** never left his node: he pulled his cable before anyone fetched one, as the scenario has it.

**Not verified.**

- **Why every subscriber picked the same files.** Turnover lets go the least lately used automatic copy first, then the oldest to come, at random only among equals, and every subscriber fetched a new post within minutes of the others. Files opened somewhere may be used again when they're served; these never were. That would put the same files first at every node, but no node's choices were traced.
- **Whether it matters beyond this world.** It comes from a room of a day and a quarter of posts; real nodes hold far more. While Alice is online her files can be fetched from her node; if she went away, these would have no reachable copy until she came back.

**The maintainer's answer (2026-12-14).** Ordinary turnover isn't required to keep a subscriber's copy of a file that would otherwise be left only at its author's node. Ordinary distribution gets no copy counting, coordinated releases or mandatory retention back. Guaranteed preservation belongs to the separate preservation stage, with voluntary hosting commitments and storage allowances of their own.

**The synchronized turnover, recorded.** In this world every subscriber let the same never-opened files go within hours of each other, so turnover kept no variety among what subscribers held. Whether diversity in subscribers' storage capacities and viewing habits naturally keeps more varied content is to be measured later. The turnover mechanism doesn't change for it, and current work doesn't wait for it.

No mark changes; the misses stay missed.

### What the route correction costs, at 50 (2026-12-14)

The correction of 2026-12-14 (#485) fetches community files through viewing endpoints, as ADR 0047 requires: automatic distribution's apart from files the owner opened. This run measured its cost against the old route (`--fetch-from-media`, each node's media endpoint) as a control. It used part 8's world with every node online, no per-file limit, holders announcing as built, and the case as is. Settings: 50 subscribers, 5 days, seed 7, run E's clock, one binary from main at 6c1e130. Each route ran with no cap and files of 256 KiB, and again with every node's upload capped at 20 Mbit/s and files of 4 MiB. All four runs exited cleanly; the kernel log showed no crash.

**Delivery is the same on both routes.** With no cap, other authors' posts reached 95% of the subscribers in 6 minutes at the median and the 90th percentile on both. Capped, all 69 new posts reached 95% within 6 hours on both.

| Run | Alice's part of the file bytes, days 1–4 | Alice's upload a day (MiB) | Failed asks a subscriber a day | Connections the downloads opened |
| --- | --- | --- | --- | --- |
| No cap, viewing endpoints | 26.4–29.8% | – | – | 16,346 |
| No cap, media endpoint | 26.1–30.7% | – | – | 15,930 |
| Capped, viewing endpoints | 9.5, 10.4, 9.9, 8.1% | 827, 912, 879, 710 | 31–33 | – |
| Capped, media endpoint | 8.3, 9.1, 8.1, 6.8% | 723, 792, 716, 598 | 27–30 | – |

- **No cap: no cost shown.** Alice's part is the same and connections are 2.6% more. Nodes leased 9,244 viewing endpoints for automatic fetches and 257 for opened files, and no lease waited.
- **Capped: a cost, cause not known.** On viewing endpoints Alice's node sent about 1 point more of the file bytes, about 100 to 120 MiB more a day. Subscribers failed about 4 more asks a day each and asked about 4 more sources. Busy attempts in failed fetches came to about 1,450–1,600 a day, against 1,250–1,500. No lease waited and none failed (15,861 automatic, 764 opened).
- **Viewing endpoints made:** about 298,000 in each run, about 1,170 a node a day, mostly for pulls. This was so before the correction.

**What happens next.** The capped cost is recorded in `backlog.md` and doesn't block the comparisons. It isn't accepted as a cost of privacy until its cause is known. A diagnostic counts each busy refusal by cause and repeats the capped pair on a second seed. It counts which limit was full, the places and upload left free, the places kept for a part's next request, and the peers-table writes for new endpoints. Nothing in the node's behaviour changes until the cause is known, and nothing may give the asking node a lasting identity.

**A correction to the sizing.** A 20 Mbit/s cap gives 8 transfer places, not 13: `MAX_TRANSFERS` clamps them. Half, 4, go to strangers. On viewing endpoints every subscriber is a stranger to the serving node, as no follower or device is known by its endpoint.

### The comparison at 100 subscribers (2026-12-14 and 15)

Part 8's world with every node online, no per-file limit, holders announcing, the case as is: 100 subscribers, 5 days, seed 7, run E's clock, community files through viewing endpoints, one binary from main at ca11451 (#486). Six worlds, each with no cap and files of 256 KiB, and again with every node's upload capped at 20 Mbit/s and files of 4 MiB: holders announcing, as built then (with the author's first spread); the world before the amendments, as reference; announcing with peer recovery; with the author's help; with both; and announcing without the author's first spread. That's 12 runs, from 16:04 to 01:10: about 50 minutes each uncapped and 3 hours capped. Every run exited cleanly and the kernel log showed no crash. The disk peaked at 221 of 240 GB used.

**Distribution works in every world.** From day 3, every new post reached 95% of the subscribers within 6 hours (69 of 69 in each run). No file was lost: the 23 to 30 files no subscriber held at the end were all whole at their author's node.

| World | Alice's part of a post's first-half-hour copies: no cap / capped | Minutes to 95%, Alice's posts' median (other authors' 90th): no cap / capped | Failed asks a subscriber a day, days 1–4: no cap / capped | Alice's part of the file bytes, days 1–4: no cap / capped |
| --- | --- | --- | --- | --- |
| Announcing, with the first spread | 50% / 20% | 9 (9) / 21 (32) | 7 / 42–47 | 23–25% / 11–13% |
| Before the amendments | 37% / 25% | 8 (26) / 12 (53) | 88–92 / 187–199 | 18–19% / 12–14% |
| + peer recovery | 42% / 17% | 9 (9) / 15 (27) | 5–6 / 41–48 | 21–23% / 8–13% |
| + the author's help | 44% / 18% | 9 (12) / 15 (32) | 4–6 / 43–49 | 21–23% / 10–13% |
| + both | 41% / 16% | 8 (9) / 15 (24) | 4–6 / 42–47 | 20–23% / 8–13% |
| Announcing, without the first spread | 49% / 31% | 9 (11) / 12 (15) | 5–7 / 23–27 | 24–26% / 16–18% |

Alice's part of a post's copies is her node's whole copies of her posts to subscribers, of all their copies, for the posts with a day left in the run; the other authors' posts give about the same parts. Capped, her part is lower in every world because the cap limits her upload, so compare within a column.

**Confirmed by the runs.**

1. **Announcing pays for asking.** Failed asks fell about twelvefold uncapped and fourfold capped. Before the amendments, Alice's part was lower, but the other authors' posts were slow to reach the last subscribers.
2. **Peer recovery and the author's help each lower Alice's part** without costing delivery or asks: by 6 to 9 points uncapped, 2 to 4 capped, and capped her posts reached 95% sooner (15 minutes at the median, against 21). With peer recovery, Alice's part of the copies from 30 minutes to a day fell from about 50% to 0%; the other authors', from 91% to 17%.
3. **After a day, copies still come mostly from the author** (84 to 93% in every world with announcing): the older posts nobody near holds any more.
4. **The author's first spread: no effect uncapped, a trade capped.** Uncapped, without it Alice's part, speed and asks were the same. Capped, it lowered her part of the first half hour from 31% to 20% and of the file bytes from 16–18% to 11–13%, about 800 MiB a day, but posts took 21 minutes to reach 95% instead of 12, and failed asks went from 23–27 to 42–47 a day.
5. **No fetch waited for a viewing endpoint** in any run; the downloads couldn't make 3 to 32 of their 30,000 to 113,000 connections in each.

**Part 1's marks,** read from the same runs and not judged here:

- **The founder's share** (from day 3, at most 10% of file bytes from Alice's node): **missed** in every run, at 18 to 26% uncapped and 11 to 18% capped.
- **New posts reach subscribers:** met in every run.
- **Newcomers find peers:** met in 10 runs; **missed** before the amendments uncapped and with peer recovery capped, 99 of 100 in each. In both, one newcomer had at most 1 peer by the end of its first day. Not traced.

**Not explained or not verified.**

- **Why the first spread slows delivery under a cap.** Its share of Alice's places turns strangers away as busy, and they wait or ask elsewhere; no run separated that from the rest.
- **Whether Alice's part keeps falling with more subscribers.** It's lower at 100 than at 50 only capped; that's for the comparison at 250.

### What the route correction costs, on a second seed (2026-12-14)

The capped pair of [the route's cost at 50](#what-the-route-correction-costs-at-50-2026-12-14) again, on seed 11, with every server's busy refusals counted by cause (#487, a diagnostic that changes nothing a node does): 50 subscribers, 5 days, holders announcing with the author's first spread, the case as is, every node's upload capped at 20 Mbit/s and files of 4 MiB, one binary from main at f3aed2e. Both runs exited cleanly; the kernel log showed no crash.

| Route | Minutes to 95%, Alice's posts: median / 90th | Failed asks a subscriber a day, days 1–4 | Alice's upload a day (MiB), days 1–4 | Refused at the first spread's share: every node / Alice | Refused after waiting for places | Strangers' connections refused at once | Peers-table rows written for new endpoints |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Viewing endpoints | 12 / 14 | 31–34 | 667–804 | 6,298 / 3,715 | 114 | 1,536 | 15,453 |
| Media endpoint | 12 / 14 | 28–31 | 611–876 | 5,662 / 3,119 | 64 | 2,373 | 2,257 |

- **Seed 11 shows the same small cost as seed 7:** 3 to 4 more failed asks a subscriber a day on viewing endpoints, with delivery the same. No lease waited.
- **Where the extra refusals land:** almost all at Alice's node, at her first spread's share of her places (596 of the 636 more).
- **The refusals together are about the same** on both routes, about 7,950 against 8,100. On the media endpoint more of them came at connecting, as strangers' connections refused at once; on viewing endpoints they got through and were refused at the first spread's share.
- **Writing the peers table isn't the cost.** Viewing endpoints write 7 times as many new rows, but all the writes took 36 seconds in the whole run, against 30.
- **At the refusals after a wait, the strangers' half was the limit full:** on average 4 of all the places were free and none of the strangers', and the cap let out 99.7% of what it could during the waits.

**Not established.** Why a fetch through a viewing endpoint is more often refused at the first spread's share than turned away at connecting. With the first spread removed (the maintainer, 2026-12-15) that refusal goes too; whether the cost goes with it is for the next capped pair.

### The maintainer's decisions (2026-12-15)

On the comparison at 100 and the second seed:

1. **The author's first spread is removed.** Her node serves her new posts' files as it serves any.
2. **Holders announcing and peer recovery stay;** peer recovery is on by default.
3. **The author's help stays an experiment,** off by default, until the comparison at 250 is complete.
4. **An external USB drive** may hold the runs if the comparison at 250 needs more disk.

### The scaling series: 50, 100 and 250 subscribers (2026-12-15)

Part 8's world after the maintainer's decisions of 2026-12-15: holders announcing and peer recovery on, the author's first spread gone. Every node online, no per-file limit, the case as is: 5 days, seed 7, run E's clock, community files through viewing endpoints, one binary from main at 9095c1d (#488). At 50, 100 and 250 subscribers, as built and with the author's help. Each ran with no cap and files of 256 KiB, and again with every node's upload capped at 20 Mbit/s and files of 4 MiB. At 50, capped, the old route through each node's media endpoint ran as a control. That's 13 runs, from 08:26 to 23:24, from 21 minutes each at 50 uncapped to about 6¼ hours at 250 capped. Every run exited cleanly and the kernel log showed no crash. The disk peaked at 109 of 240 GB used.

**Distribution works at every size.** From day 3, every new post reached 95% of the subscribers within 6 hours (69 of 69 in each run), the lowest at 98% or more. No file was lost: the 24 to 30 files no subscriber held at the end were all whole at their author's node. Failed asks stayed far under the bound of 1,100 a subscriber a day: 52 at the most.

As built:

| Subscribers | Alice's part of the file bytes, days 1–4: no cap / capped | Alice's upload a day, days 1–4 (MiB): no cap / capped | The community's (MiB): no cap / capped | Alice's part of a post's first-half-hour copies: no cap / capped | Minutes to 95%, Alice's posts' median (other authors' 90th): no cap / capped | Failed asks a subscriber a day, days 1–4: no cap / capped |
| --- | --- | --- | --- | --- | --- | --- |
| 50 | 24–27% / 14–17% | 140 / 1,346 | 526 / 8,681 | 51% / 32% | 6 (9) / 9 (9) | 0–2 / 17–20 |
| 100 | 20–23% / 13–17% | 234 / 2,521 | 1,017 / 16,491 | 41% / 28% | 8 (9) / 9 (12) | 4–6 / 22–23 |
| 250 | 21–25% / 17–21% | 598 / 7,748 | 2,475 / 39,996 | 39% / 30% | 12 (33) / 27 (36) | 15–19 / 43–52 |

With the author's help:

| Subscribers | Alice's part of the file bytes: no cap / capped | Alice's upload a day (MiB): no cap / capped | Alice's part of a post's first-half-hour copies: no cap / capped | Minutes to 95%, as above: no cap / capped | Failed asks a subscriber a day: no cap / capped | `who_hosts` asked a subscriber a day, more than as built: no cap / capped |
| --- | --- | --- | --- | --- | --- | --- |
| 50 | 24–28% / 16–18% | 146 / 1,492 | 52% / 34% | 6 (9) / 9 (9) | 0–2 / 18–20 | 16 / 17 |
| 100 | 21–23% / 12–16% | 234 / 2,475 | 42% / 26% | 8 (9) / 9 (12) | 4–6 / 23–28 | 18 / 24 |
| 250 | 17–21% / 14–20% | 496 / 7,075 | 31% / 26% | 12 (18) / 18 (36) | 8–10 / 35–41 | 27 / 32 |

Alice's part of a post's copies counts the posts with a day left in the run. The community's upload is every node's file bytes sent. The `who_hosts` questions count those the help asks first and part E's own: as built, only part E's.

**Confirmed by the runs.**

1. **As built, Alice's part falls from 50 to 100, not from 100 to 250.** From 50 to 250, her upload grew 4.3 times uncapped and 5.8 times capped, against 4.7 and 4.6 times for the community's. Capped, from 100 to 250, hers grew 3.1 times and the community's 2.4. By the ADR's measure, her upload growing much more slowly than the community's, as built doesn't meet the aim at 250.
2. **Her first half hour grows with the community.** Her node is a new post's only holder at first, and every subscriber asks for it within minutes. Her copies of a post in its first half hour grew from 19 at 50 to 31 at 100 and 73 at 250, uncapped. Her part of them fell only from 51% to 41% and 39%.
3. **After a day, 72 to 91% of a post's copies still come from her node,** at every size. These are owners opening old posts that no subscriber holds any more, as found on 2026-12-14: the room holds about a day and a quarter of posts.
4. **Capped at 250, posts spread more slowly.** Her node stayed the main source from 30 minutes to 3 hours (29% of those copies, against at most 1% at 50 and 100). Her node turned askers away as busy 13,022 times, all at the strangers' half of its places, with the cap letting out 97% of what it could.
5. **The author's help pays only at 250.** There, against as built, it lowered:
   - Alice's part of the file bytes, by about 4 points uncapped and 2 capped;
   - her upload, by 17% and 9%;
   - failed asks, by about 45% and 20%;
   - the minutes to 95%: the other authors' slowest posts uncapped, 33 to 18, and Alice's posts' median capped, 27 to 18.

   Delivery was the same. At 50 and 100 it changed nothing measurable, and capped at 100, failed asks were 0 to 6 higher.
6. **What the help costs: `who_hosts` questions to the author's node.** It adds 16 to 32 a subscriber a day, the most at 250. Beside about 2,000 community connections a subscriber a day, that's 1 to 2% more. Uncapped, the answers that named a holder were 1% at 50, 7% at 100 and 28% at 250, and the questions that failed were 1%, 17% and half (21,827 of 42,503). Capped, they failed about as often: half at 250 (31,043 of 61,008). Uncapped at 250, strangers' connections refused at once rose from 39,309 to 58,583.
7. **The newcomers' mark at 250:** 249 of 250 in three runs, all 250 with the help uncapped. In each miss, one newcomer had at most 1 peer by the end of its first day. In both capped runs, its contact had taken its 8 introductions for the UTC day before it joined. All 7 of the newcomer's introductions were turned away as too many, and its referral asks were answered empty. Uncapped, as built, its one introduction was taken and it still had at most 1 peer.
8. **Delivery matches the comparison at 100.** At 100, as built matches that comparison's peer recovery, less its first spread. Uncapped, Alice's part was the same (41% of the first half hour, against 42%). Capped, it was higher (28% against 17%), but posts were quicker (9 minutes to 95% at the median, against 15) and failed asks fewer (22–23 against 41–48). That's the trade the comparison found for the first spread.

**The route's cost under a cap, without the first spread.** At 50, capped, viewing endpoints against each node's media endpoint:

| Route | Minutes to 95%, Alice's posts: median / 90th | Failed asks a subscriber a day, days 1–4 | Alice's upload a day (MiB), days 1–4 | Alice's part of the file bytes | Refused after waiting for places: every node / Alice | Strangers' connections refused at once | Peers-table rows written for new endpoints |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Viewing endpoints | 9 / 9 | 17–20 | 1,238–1,448 | 14–17% | 3,147 / 1,861 | 1,198 | 12,625 |
| Media endpoint | 9 / 9 | 14–18 | 1,113–1,339 | 13–15% | 2,937 / 1,759 | 1,759 | 2,417 |

- **Smaller, not gone.** Viewing endpoints cost about 2 more failed asks a subscriber a day, against 3 to 4 with the first spread on seeds 7 and 11, and about 85 MiB more a day from Alice's node. Delivery was the same and no lease waited.
- **The same shape as on seed 11.** On the media endpoint more askers were turned away at connecting; on viewing endpoints they got through and were refused after waiting, now at the strangers' half of the places. At the refusals after a wait, on average 4 of all the places were free and none of the strangers', and the cap let out 99.5% or more of what it could, so the upload was full either way. Refusals of both kinds together were fewer on viewing endpoints (4,345 against 4,696).

**Not explained or not verified.**

- **Why Alice's part stops falling between 100 and 250.** Item 2 is what the copies show; why asking her last doesn't spread the first half hour better isn't traced.
- **Why the help's questions fail at 250.** Half failed, and strangers' connections refused at once rose by half. That they're turned away at her node's door is what the counts suggest, not traced.
- **The newcomer uncapped at 250,** whose one introduction was taken: not traced. With the two misses at 100, that's 5 runs since every node stays online with one newcomer short, each with at most 1 peer.
- **Why viewing endpoints still cost 2 failed asks a day** with fewer refusals in all.
- **Pulls timing out at 250 with every node online:** 1,032 of 1.7 million, against 88 at 100 and none at 50, with pulls' connect times growing with the world (on day 4, 39 ms on average at 50, 85 at 100, 135 at 250). That points at the host's load, 250 nodes on 4 cores, but isn't verified.
- **One seed** for every comparison here.

No mark changes; the misses stay missed: the founder's share in every run, and the newcomers' mark in three at 250.

### The last run at 1,000 subscribers (the plan, before it runs)

The maintainer, 2026-12-16: one more measured run at 1,000 subscribers before 4.6 closes, on the architecture as selected, not the matrix of variants again. The runs at 1,000 of 2026-12-10 to 13 came before holders announcing, peer recovery, the author asked last and the private download route. The author's upload growing faster than the community's may become a named exception, but only after this run. The maintainer accepted this plan the same day, with the changes made here.

**The world.** Part 1's: Alice founds the community and posts 20 files a day, and subscribers join through earlier subscribers, the first 1 in 50 through Alice, until there are 1,000 on day 3. The run goes to day 6, on seed 101 and run E's clock. Owners open 5 files a day each, and every node stays online throughout.

**Four founding members:** Alice and the first 3 subscribers to join (`--founding-members 4`), where part 1 had Alice alone. A membership voucher counts only from a member, traced back to the founding members (ADR 0048 §5.2). Alice, the only author, holds every file and needs nothing from anyone, so her node never credits anyone's work. With Alice alone, no subscriber could become a member and no voucher would ever be made. 4 is ADR 0050's minimum roster, not the size a community is meant to have. The 3 others are ordinary subscribers in every other way: they post nothing and fetch as everyone does.

**The architecture.** Every setting is the node's own default:
- holders announce, with peer recovery;
- the author's node is asked last, and new posts' authors take turns;
- community files come through viewing endpoints;
- there's no per-file limit, and opened files take at most half the room for media;
- failed asks back off, and busy peers count as busy;
- a newcomer's way in, as [amended on 2026-12-16](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-16-a-newcomers-way-in).

The author's help is on or off as the maintainer decides from the seeds at 250.

**Upload: capped only.** Every node's upload is capped at 20 Mbit/s and files are 4 MiB, with each subscriber's budget scaled to hold the same number of files. In the scaling series, the cap is where nodes run out of upload. At 250, capped, Alice's node turned askers away as busy 13,022 times. With the author's help, a holder her node named was busy for 6,710 of 12,058 tries capped, against 471 of 5,842 uncapped. So an uncapped run alone can't show how the network behaves under realistic upload. The earlier runs at 1,000 were uncapped, with files of 256 KiB.

**Size first.** A trial of 2 hours at 1,000 nodes, all joined at once, says how long the run would take and how much disk it needs. At 250, capped, a node's home peaked at about 170 MB, so 1,000 need about 170 GB. If the trial says much more than a day, the maintainer is asked before the run starts.

**Marks.** Part 1's marks as amended on 2026-12-10, [above](#part-1-one-community-growing-from-20-to-1000-subscribers-aims-1-and-2-1), unchanged. The maintainer asked for particular attention to five things, read from them:

| What | Read from |
| --- | --- |
| Newcomers connect | The mark "Newcomers find peers", with the introductions turned away as too many and the newcomers whose contact's day was already full |
| Subscribers can do verified work | The mark "Newcomers get work", and stage 5's own tables (below) |
| Fair distribution | The mark "Shared fairly" |
| Delivery | The mark "New posts reach subscribers", and no file lost |
| The author's contribution | The marks "The founder isn't the source" and "The founder's upload doesn't grow with the community", with her part of each post's first half hour |

**Verified work and membership: measured, not marked** (the maintainer, 2026-12-16). Nodes in these worlds already note work, ask its endpoint `worker` and credit days (ADR 0048 §5.1). Work stays work a node asked for, needed and checked: nothing is made, and no transfer is added, to meet a membership figure. Whether membership develops and lasts is for stage 5's longer measured run to establish. This run reports, from the nodes' own tables, each read with one query a node and counted in the harness:
- **How verified work is spread:** days credited to each subscriber, and how many nodes credit it.
- **Credit from members, apart from credit from any node:** two ordinary subscribers crediting each other doesn't make a membership. A voucher needs an issuer who is a member, so the run counts, for each subscriber, the nodes crediting 3 days of its work, and of them the nodes whose own node derives them members at the end.
- **Valid vouchers:** each subscriber's issuers of vouchers Alice's node found valid, and the total each hour.
- **Membership's growth, and the time to it:** each hour, the subscribers most of about 20 sampled nodes derive recognized members, and for each, the hours from joining to the first such hour.
- **3 UTC days and 72 hours apart:** a voucher counts work on 3 UTC days, which a subscriber who joins late in a day can reach in a little over 48 hours. Each figure is given for subscribers present on 3 UTC days or more, for those present 72 hours or more, and for the rest.

Checked on a small world of 30 subscribers, seed 7:
- With Alice the only founding member, 4 days, no subscriber became a member.
- With 4 founding members, 5 days, every subscriber was credited with work by another node, by 23 nodes at the median. Of the 27 besides the founding members:
  - 12 were credited with 3 days by at least 2 nodes, and 3 by at least 2 members;
  - none held 2 valid vouchers yet: Alice's node held 8 at the end, 5 of them between founding members;
  - none was a member by the end. A run of 4 days had one.

Vouchers come after the credit: a member's node signs them on its own schedule, and they must then reach the others and be walked.

**Also reported:**
- records reaching subscribers, as the hours' count of subscribers behind;
- records' share of a subscriber's room at the end, where membership vouchers grow with working relationships ([above](#membership-vouchers-storage-2026-12-12));
- failed asks, pull timeouts and memory.

### The last run at 1,000 subscribers (2026-12-17)

The plan above, run once on main at b4a9838 (after [a newcomer's way in](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-16-a-newcomers-way-in)). It used seed 101 and run E's clock, with 4 founding members. Every node's upload was capped at 20 Mbit/s, files were 4 MiB, and every node stayed online. The author's help was off and hosting notifications on, both the node's defaults then. The size trial put the 6 days at 17.4 hours at most. The run took 12.0 hours. It exited cleanly and never stopped for disk, its 1,001 homes came to 161 GB at the end, and the kernel log shows no crash.

**Distribution works at 1,000.**
- **Nothing was lost.** Every file of the 120 had 3 reachable subscriber copies at every hour's end. All 1,385 sampled fetches from outside the community worked.
- **Every late file arrived.** Every file posted from day 2 on was held, at the end of some hour, by every subscriber that had joined before it was posted: 71,534 such pairs of a file and a subscriber. That's each subscriber having had each file at some point, not copies held at once: at the end, subscribers held 40,000 copies, 40 each, what their room takes.
- **New posts spread quickly.** From day 3, 57 of 59 new posts were held by 95% of the subscribers within 6 hours. All 39 of days 4 and 5 were, and the lowest of all was at 88.8%.
- **Records kept up.** No subscription was behind on its records in any hour.
- **Failed asks were low:** 34 a subscriber a day at the most, against a bound of 1,100.
- **Upload was shared:** the top 1% of subscribers sent 4.3% to 5.4% of the file bytes each day from day 2.

| Mark | Result |
| --- | --- |
| The founder isn't the source: from day 3, at most 10% of the records and of the file bytes subscribers received come from Alice's node | **Missed:** file bytes 11.7%, 15.6% and 16.4% on days 3 to 5. Records were 1.2% to 1.3% |
| The founder's upload doesn't grow: day 5 at most 2× day 1 | **Missed:** 5.25× |
| New posts reach subscribers: from day 3, each file held within 6 hours by 95% of the subscribers online for them | **Missed:** 57 of 59. The lowest, posted at hour 72 (the first of day 3), was at 88.8% |
| Newcomers find 3 peers other than Alice within 24 hours | **Missed:** 994 of 1,000 |
| Newcomers serve a record or a whole file | Met: 1,000 of 1,000 |
| Shared fairly: the top 1% sent at most 10% on day 5 | Met: 4.3% |
| Failed asks average at most 1,100 a subscriber a day (the highest day) | Met: 34 |

**The five things the maintainer asked about.**

1. **Newcomers connect.** 994 of the 1,000 had 3 reachable peers other than Alice within their first day. It took 2 hours at the median, 4 at the 90th percentile and 14 at the most. The 6 short ended with at most 2.
   - **Their introductions:** 20 in all, of which 6 were taken, 3 were to nodes that knew them already and 11 were turned away as too many.
   - **Their contacts:** one newcomer joined through Alice after she had taken her 8 introductions for the UTC day, and she turned it away every time.
   - **The rest:** the other 5 each had an introduction taken and still stayed short. Their referral asks were nearly all answered empty: 52 of the 6 newcomers' 57. (Corrected on 2026-12-17: this said 4, counting the newcomer Alice turned away twice.)
   - **Across the run:** subscribers turned away 231 introductions as too many on UTC days 0 to 3, and none after. On those days, 1, 6, 22 and 24 receivers took their 8.
2. **Subscribers can do verified work.** Every subscriber served a record or a whole file. Stage 5's tables follow, reported, not judged:
   - **Credit is spread wide.** 995 of the 1,000 were credited with work by another node: by 51 nodes at the median, and with 71 days counted over all the nodes crediting it.
   - **Credit from members is rare.** Of the 997 subscribers besides the founding members, 647 were credited with 3 days by 2 or more nodes, but only 3 by 2 or more members. Of the 4 founding members, Alice's node holds every file and credits nobody. The other 3 are 3 fetchers among 1,000.
   - **Vouchers and membership came slowly.** Alice's node held 17 valid vouchers at the end. One subscriber held valid vouchers from 2 members. One was a member at the end, 59 hours after joining, and the only one.
   - **Days present don't split the figures.** Every subscriber had been present on 3 UTC days and for 72 hours by the end, since joining ended on day 3. So the other rows are empty.
3. **Fair distribution.** Met each day, as above.
4. **Delivery.** As above. Day 2 isn't marked: on that day 700 subscribers joined, and 1 of its 20 posts reached 95% within 6 hours, the median at 90% and the lowest at 85%. Every one was held by 99.6% or more at some hour's end within its 6 hours.
5. **The author's contribution.** Alice's node sent 13,518 to 14,948 MiB a day from day 2, 12% of all the file bytes over the run.
   - **Growth.** From day 1 (300 subscribers) to day 5 (1,000), her upload grew 5.25 times. The community's file bytes grew 2.26 times (40,280 MiB to 90,952). By the ADR's measure, her upload growing much more slowly than the community's, the aim isn't met.
   - **Her part by a post's age.** Of each post's copies, she sent:
     - 12.1% in its first half hour (4,330 of 35,932);
     - 5.2% from then to 3 hours;
     - 15.8% from then to a day;
     - 17.0% after a day.

     At 250, capped, in part 8's world, she sent 30% of a post's first-half-hour copies, and 72 to 91% of its copies after a day ([above](#the-scaling-series-50-100-and-250-subscribers-2026-12-15)).
   - **Only she was known.** On day 5 her node sent 3,735 whole files. For 3,542 of them she was the only holder the fetching node knew. For 1,754 of the 3,735, none of the fetcher's reachable peers held the file online at the last hour's end. Those include nearly all of the 1,731 sent in a post's first hour, when nobody held it yet at the hour's start ([below](#questions-on-the-last-run-at-1000-from-its-saved-results-2026-12-17)). On day 5 she was a reachable peer of 466 subscribers at a time, against 50 for the average subscriber.
   - **Hers was the only node to turn askers away.** From day 3 it refused 52,000 to 54,000 strangers' connections a day, as all its 32 places for them were taken. No other node refused any. Over the run it also refused 29,471 requests as busy after waiting for places. During those waits, the cap let out 95% of what it could.

**Also reported.**
- **Records in a subscriber's room.** At the end they took 0.2 MB of 160 at the median, and vouchers 0.0.
- **Pulls timing out.** From day 3, 3.2% to 3.7% of pulls timed out, 47,000 to 54,000 a day of about 1.48 million. A pull's mean time to connect grew from 21 ms on day 0 to 401 ms on day 5. That points at the load of 1,001 nodes on one machine, as at 250. It isn't verified.
- **Memory and CPU.** The process peaked at 11.3 GiB. A node's round took 84.9 ms of CPU. A node's home averaged 198 MiB at the end.
- **What hosting notifications added.** Hosts Alice's node named sent 820 whole files in the 6 days, 0.6% of the 127,438 fetched. The maintainer has since removed them with the author's help (2026-12-17). This run had them on as the default then.

**Against the earlier runs at 1,000 (2026-12-10 and 11): not like for like.** Those ran:
- uncapped, with files of 256 KiB;
- with a per-file upload limit;
- with Alice the only founding member;
- with 5% of subscribers away each day;
- before holders announcing, peer recovery, the author asked last and the private download route.

On seed 101 then:

| | Seed 101 then | This run |
| --- | --- | --- |
| Alice's part of the file bytes, from day 3 at the most | 2.6% | 16.4% |
| Alice's upload, day 5 against day 1 | 2.00× | 5.25× |
| New posts at 95% within 6 hours (the lowest) | 50 of 59 (63.2%) | 57 of 59 (88.8%) |
| Newcomers with 3 peers within a day | 937 of 951 | 994 of 1,000 |
| Shared fairly, day 5 | 4.7% | 4.3% |
| Failed asks a subscriber a day, highest day | 781 | 34 |
| Peak memory | 11.3–12.0 GiB (the four runs) | 11.3 GiB |
| CPU a node's round | 39–46 ms (the four runs) | 84.9 ms |

**Not explained or not verified.**
- **Why Alice was the only holder known,** why 5 newcomers stayed short after an introduction was taken, and the 2 posts of day 3 under 95%: looked into from the saved results [below](#questions-on-the-last-run-at-1000-from-its-saved-results-2026-12-17).
- **Pulls timing out:** host load is suspected, not verified.
- **One seed.**

No mark changes. The misses stay missed: both of the founder's marks, new posts in 2 of 59, and newcomers in 6 of 1,000.

### Questions on the last run at 1,000, from its saved results (2026-12-17)

The maintainer reviewed the run the same day: its distribution, availability, fairness and verified-work results are encouraging. Before 4.6 is accepted, five questions follow, answered from the run's saved results and logs:
- no new run;
- no new mechanism;
- no production change.

The marks and the misses stay as they were. After these answers, the maintainer decides whether the remaining misses become accepted exceptions or need targeted corrections.

**What was read.**
- **The run's saved state:** each newcomer's first day, each file's posting time, Alice's copies of each file by its age, stage 5's tables, the late files' pairs, and each day's counts.
- **Its hours:** which subscribers held each file and which were online at every hour's end, and the hour's counts.
- **The node's code** at the run's commit.

Each node's home was deleted after the report, as in every run at 1,000. With them went each copy's last use and the sources each fetch knew. Where an answer needs those, it says so.

#### 1. Alice's upload: copies absent, or holders not found

The fetching nodes recorded 15,438 whole files from Alice's node over the run.

**Copies were genuinely absent only in a post's first hour.** Posts go up as their hour starts. 7,124 of her copies (46%) went out in a post's first hour, when at the hour's start no subscriber held it. By that hour's end, 95% or more held each post. So not every one of those copies met an absence at the moment it was sent, and the hourly record can't split them further.

From the hour after posting on, every file was held at every hour's end by at least 26 subscribers online. For the median file, the fewest was 137. So none of her other 8,314 copies (54%) met an absence of reachable copies in the community.

**After a post's first hour, the fetcher's own peers held it, and it didn't know.** The table below gives Alice's sends from day 3, with the fetching node's reachable peers at the last hour's end. A send in a post's first hour counts as having none of them holding it, since nobody held it at the hour's start.

| Day | Alice's sends | In the post's first hour | Later | Later, with a holder among the fetcher's reachable peers | The fetcher knew another holder |
| --- | --- | --- | --- | --- | --- |
| 3 | 3,381 | 1,762 | 1,619 | at least 1,433 | 168 |
| 4 | 3,523 | 1,784 | 1,739 | at least 1,720 | 173 |
| 5 | 3,735 | 1,731 | 2,004 | at least 1,981 | 193 |

So from day 4, almost every copy she sent after a post's first hour went to a node whose own reachable peers held the file online. That node knew no holder but her.

Day 2 differs. Of her 2,949 later sends, up to 2,734 went to fetchers none of whose peers held the file. These were that day's newcomers, most with fewer than 3 peers, catching up on older posts.

**Why the fetcher knew only Alice: the node's own rules, in its code.**
- **Announcing.** A holder announces a new post's file once, when it comes to hold it, to up to 8 of its reachable peers at random. Every subscriber fetches every new post within about the first hour, so a post's announcements nearly all go out then.
- **Taking announcements.** A node takes announcements only from its established peers. 446,422 of the 691,329 announcement messages (65%) were dropped as from a sender the receiver didn't count as one.
- **Forgetting them.** A node keeps an announced source for 24 hours (`SOURCE_ANNOUNCED_FOR_MS`). After a day, no node knows any announced source of a post, unless a node announced it later on fetching it for the first time.
- **Recovery skips opened files.** Recovery asks a peer which of some files it holds. It never asks about a file the node has a use row for (`community_use`, read by `recovery_candidates`): one it fetched before, or one its owner opened. The row stays while the file is new, 7 days, and opening a file writes it. So a file the owner opens never gets a recovery question.
- **`have` questions** aren't used: 0 in the run.

So when an owner opens a post more than a day old, the author's node is the only source its node can know. The exceptions are confirmed sources, and hosts the author's node named; these sent 304 and 255 files on day 5. This is a limit of how holders are found, not of where the copies were. Alice's copies sent after a post's first day: 5,577 of 15,438 (36%).

Within a post's first day, it isn't in the saved results which rule left each fetch with only Alice:
- announcements dropped;
- holders that told other peers at random;
- known sources that had let the file go.

That needs each fetch's known sources, which were in the deleted homes.

**By why the files were wanted.** The reason for each send isn't saved, so a post's age, and the days when nobody joined, stand in for it. On days 4 and 5 no one joined, and automatic fetches came to about one a subscriber for each new post: 19,965 and 19,974 done.

| Day | Sent to posts in their first 6 hours: new posts, fetched automatically | Sent to older posts: mostly owners opening them | Owners' opened files fetched from anyone |
| --- | --- | --- | --- |
| 4 | 1,824 | 1,698 | 2,348 |
| 5 | 1,791 | 1,944 | 2,524 |

If all her sends to older posts were opened files, her node served 72% and 77% of the files owners opened on those days. On days 2 and 3, her 2,631 and 1,577 sends to older posts also include newcomers' automatic catching up.

Over the whole run, by a post's age when she sent it:

| A post's age | Alice's copies |
| --- | --- |
| Its first half hour | 5,640 |
| To 3 hours | 1,624 |
| To a day | 2,597 |
| After a day | 5,577 |

#### 2. The two posts under 95% at 6 hours: they came, then went

| | Post 60 (hour 72) | Post 61 (hour 73) |
| --- | --- | --- |
| Subscribers judged | 1,000 | 1,000 |
| Holding it at its first hour's end | 954 | 986 |
| Holding it at its sixth hour's end (the mark) | 888 (88.8%) | 948 (94.8%) |
| Held it at an earlier hour's end, not at the sixth | 109 | 49 |
| Never held it at an hour's end in the 6 | 3 (all held it by hour 8) | 3 (all held it by hour 7) |

Both passed 95% within their first hour, then lost holders. The marks count holders at the sixth hour's end, so they stand as missed. Posts go up as their hour starts, so the sixth hour's end is 6 hours after posting.

**Who let them go: the last subscribers to join.**
- **When they joined.** 91 of the 109 that let post 60 go had joined in the 6 hours before it was posted, against 82 of the 888 that kept it. So of the 173 subscribers who joined in those hours, more than half let it go. For post 61 it was 41 of 49, against 132 of 948.
- **How much they took in.** In hours 72 to 78, those that let it go took in 40 files each at the median, against 6 for those that kept it. In the hour each let post 60 go, it took in about 17 older posts.
- **Afterwards.** By hours 96 to 102, both groups took in 6.

**The rule.** Turnover lets go of the automatic copy used least lately first, then the oldest to come (`turnover_order`). A copy counts as used when it comes, and again when it's served or opened. A subscriber still catching up took post 60 in early. The older posts it took in after it counted as used later. So post 60 went first, unless a node had fetched it from that subscriber since. That fits the data. Each copy's last use isn't in the saved results, so it isn't verified copy by copy.

#### 3. The six newcomers

5 of the 6 had an introduction taken, not 4 as first written above. The newcomer turned away by its contact every time is the same one that joined after its contact had taken its 8. That's corrected above.

| Newcomer | Joined (test hour) | Contact | Its introductions | Referral asks: made / answered / referrals given | Potential peers tried | Most peers |
| --- | --- | --- | --- | --- | --- | --- |
| Sub-0015 | 0 | Alice | to Alice, turned away 11 times as too many; 2 to nodes that knew it | 16 / 2 / 3, all known | 2 | 2 |
| Sub-0024 | 1 | Sub-0019 | taken by its contact; 1 to a node that knew it | 3 / 1 / 1 | 2 (1 busy) | 2 |
| Sub-0041 | 6 | Sub-0024 (short itself) | taken by both it went to | 4 / 2 / 3 | 2 (1 busy) | 2 |
| Sub-0851 | 66 | Sub-0009 | taken by its contact | 11 / 0 / 0 | 0 | 1 |
| Sub-0873 | 67 | Sub-0093 | taken by its contact | 11 / 0 / 0 | 0 | 1 |
| Sub-0895 | 68 | Sub-0196 | taken by its contact | 12 / 0 / 0 | 0 | 1 |

Peers are counted at the hours' ends, online, other than Alice.

**The last three (hours 66 to 68).**
- **What happened.** Their only peer was their contact. It took their introduction and answered all 11 or 12 of their referral asks empty. With no referrals and no introductions from anyone, they had nobody to try.
- **Against the others who joined then.** 350 newcomers who joined in hours 60 to 71 were online all their first day. The 347 that got their peers each had at least one referral ask answered, 3 at the median, and took 20 referrals at the median. 270 of them had no introduction taken from anyone, so referrals were all they had.
- **The rule (`referrals_for`).** A node gives referrals only to an asker it counts as a reachable peer, one that has served it checked records. To anyone else, the answer is empty.
- **At the run's end.** No subscriber named Sub-0851 or Sub-0873 a reachable peer or partner, their contacts among them. 27 named Sub-0895.
- **Not established.** Whether and when each contact tried them, and what they served it, were in the deleted homes. So why the contacts never counted them isn't established.

**The two early ones (hours 1 and 6).** The community had about 100 subscribers then.
- **What happened.** Each had 1 or 2 referral asks answered, with 1 to 3 referrals. It tried 2 potential peers, one of which was busy, and reached 2 peers. Sub-0041's contact was Sub-0024, itself short.
- **Against the others who joined then.** The 40 others who joined in hours 0 to 6 and got their peers had 8 asks answered at the median, took 10 referrals, and made 13 tries.

**Sub-0015 (hour 0).** It joined through Alice after she had taken her 8 introductions for the UTC day. She turned it away 11 times, and she doesn't count as a peer. Its other 2 introductions went to nodes that knew it already.

#### 4. Valid vouchers

At the end, Alice's node held 17 valid vouchers.
- **Non-founding subscribers:** 13 of the 997 besides the founding members had at least one. 12 had one member's voucher. Sub-0011 had two members' vouchers, and was the one member at the end.
- **Founding subscribers:** the other 3 vouchers were for the 3 founding subscribers, one each.
- **When they joined:** the 13 joined between hours 0 and 59.

These are the vouchers Alice's node had found valid as it walked them. Another node's count may differ, and the run saved no other node's.

#### 5. The 71,534 pairs

A pair is a file posted from day 2 on, together with a subscriber that had joined before it was posted. Each pair counts once, at the furthest step it reached by the run's end. "Held" means the subscriber held the file at the end of some hour. That's not copies held at once: at the end, subscribers held 40,000 copies of the 120 files, 40 each. The results above now say so.

#### The maintainer's decisions (2026-12-17)

The maintainer accepted these answers the same day. Every mark and every miss stays as it was. Stage 4.6's acceptance waits on the final reports and on the correction in item 1. The broader distribution architecture isn't reopened.

1. **Alice's upload: a targeted correction.** When an owner opens a file and no usable source but the author's node is known, the node first asks a few established peers in the community whether they hold it. It uses the bounded `have` question that already exists, from the viewing endpoint kept for opened files.
   - Nothing new in the protocol, no hosting notifications, no lasting record of holders, no longer life for announcements.
   - The bounds and the fall back to the author stay.
   - The maintainer sees the change and its tests before it's merged. It's validated in the consolidation's planned validation, not in another run at 1,000.
2. **The two late posts: a named exception, storage turnover.** No change to what's kept or let go.
3. **The newcomers: a small reproduction.** It mustn't relax the rule that a peer counts only once it has served checked records, or make up work. If no defect is found, it's an outstanding limitation. [Below](#a-newcomer-whose-first-try-failed-2026-12-17).
4. **Standing: carried forward.** The first vouchers, 13 of the 997 subscribers besides the founding members, go into [stage 5.6](p12-standing.md#whats-reported) and stage 6's review of participation ([ADR 0049, 6.5](../decisions/0049-community-threads-and-replies.md#65-the-measured-run)). Who may get a voucher doesn't change.
5. **The rest goes on:** the harness work and the runs already scheduled.

#### A newcomer whose first try failed (2026-12-17)

The maintainer's third decision asked for a small reproduction of a newcomer whose introduction was taken and whose asks for referrals stayed empty. A node test on the simulated network, `community_newcomer_failed_try`, reproduces it by the rules as they stand.

**What the test does.** Alice's node has reached 4 early subscribers. Kim and Jimmy join through her at midday, and her node takes both introductions. Kim's node is cut off for the few seconds of Alice's next round, so her node's first try of Kim fails. It then tries Jimmy, who serves it. Then the hours go by, a post an hour.

| | Jimmy: the first try worked | Kim: the first try failed |
| --- | --- | --- |
| Alice's node counts them reachable | In its next round | A day later, at its next try |
| Their asks for referrals before that | 1, at joining, empty | 14, all empty: 7 on her first UTC day and 7 after midnight |
| First referrals | At his next ask, an hour after joining | At her first ask after the second midnight, about 36 hours after joining: her 7 asks for that day were spent before Alice's node reached her |
| 3 reachable peers other than Alice | Within 4 hours of joining | Within 3 hours of her first referrals |

Kim's introduction, sent again a day after it was taken, is answered "known" and changes nothing.

**No defect.** Each wait is one a rule sets ([ADR 0047 §4.2](../decisions/0047-community-subscriptions-and-hosting.md#42-community-peers-and-partners)):
- a potential peer's 3 tries are a day apart;
- an introduction that's been tried "waits her day like any lead, so introducing herself again never gives her more tries";
- a newcomer makes at most 7 unsuccessful asks of a peer a UTC day.

Together they leave a newcomer without referrals for a day and a half when her contact's first try of her fails. That's an outstanding limitation, recorded in [Doc 43](../43-p12-community-distribution-as-built.md#peers).

**What it doesn't settle about the run.**
- **A failed first try fits the last three's first day.** Tries that failed after connecting rose from 3 to 13 an hour in hours 60 to 64 to 25, 38, 41 and 53 in hours 65 to 68, when they joined: 0.9% to 2.4% of tries.
- **It doesn't explain the rest of the run.** Sub-0851 and Sub-0873 were online for 77 and 76 hours after joining, and at the end no subscriber counted either a peer. Their contacts' later tries, a day apart, would also have had to fail. Or the contacts would have had to reach them and then let them go again before their next UTC day's asks: a full table of 64 lets go of the peer whose checked answer is oldest.
- **Never all three tries.** No potential peer was excluded in the run, so no contact's 3 tries of one peer all failed without a busy answer.
- **The rest was in the deleted homes:** what each contact did, and when.

### Parts 2, 4, 6 and 9: what the node tests show (2026-12-16)

The maintainer decided on 2026-12-16 that parts 2, 4, 6 and 9 are accepted through the node tests, but only where those tests show what a mark asks. Each mark below is set against the tests that bear on it. **Shown** means a test checks what the mark asks, at a smaller size. **Partly** means a test checks the rule but not the mark's numbers or timing. **Not shown** means no test checks it. A mark that is partly shown or not shown isn't counted as passed. It's a gap, named, and the maintainer decides whether it's tested or deferred.

The tests are in `crates/osp-node/tests/` unless a source file is named.

#### Part 2: one node in 20 communities (aim 3)

| Mark | Tests | Shown? |
| --- | --- | --- |
| Small communities get what they ask | `community_budget`: `shares_by_need_count_holds_and_a_cap_on_one_community_holds` (Birds wants little and gets everything it wants, next to a Gardeners that wants more than the budget); `twenty_communities_fetch_at_most_two_files_at_once` (all 20 communities' files come within 3 rounds) | **Partly.** The rule is shown with 2 communities, and 20 communities each get their one file. Not shown: 24 hours of 20 communities catching up at once, with one of them holding 2,000 files and 5,000 records |
| The share holds | the same, and `a_zero_or_full_budget_keeps_nothing_over_it`, `records_filling_a_share_leave_room_only_for_essential_ones` | **Partly.** The budget and a community's limit hold at the points the tests check. "Every round" through a 24-hour catch-up isn't checked |
| Turns | `community.rs` (`pull_communities`): every active community is pulled every round, a different one first each time; `twenty_communities_…` | **Shown** by how the round is built, and by the 20 files coming within 3 rounds. One thing isn't tested: whether the node's daily tries (256, with 8 kept for first tries) can run out for some communities |
| Fetch places | `twenty_communities_…`: never more than 2 community files at once on the node, and every file within 3 rounds (9 minutes) | **Partly.** Each community's first file starts within 30 minutes when each has one file. Not shown: the same while a large community also wants files |
| Ordinary work isn't behind | none | **Not shown.** No test compares how fast a followed author's posts reach Kim with and without 20 communities catching up |
| Response times | none | **Not shown** |
| 20 fills at once (reported) | none | **Not reported** |

#### Part 4: turnover under pressure (aim 2)

| Mark | Tests | Shown? |
| --- | --- | --- |
| New files come (each of 60 posted at once reaches 95% within 24 hours) | none at this size. Part 1's runs show steady posting reaching subscribers, not 60 posts at once | **Not shown** |
| New files stay (95% hold all 60 at once after 24 hours) | none | **Not shown** |
| Turnover keeps its rule | `community_distribution`: `turnover_lets_go_of_the_copy_used_least_lately`, `only_opening_protects_a_copy_from_a_file_wanted_before`, `an_automatic_copy_never_takes_the_room_of_an_opened_file_within_half`, `a_fetch_nobody_sends_lets_nothing_go`, `a_fetch_that_stops_frees_no_more_than_what_came_needed`; `community_opened_bound` (10 days) | **Shown** for the rule as amended on 2026-12-11 and 12: only the owner opening a file protects it, within half the room. Not counted at scale: no run checks every turnover decision against the mark's "zero means zero" |
| Least wanted first (reported) | part 1's runs report what last kept each copy turnover let go | **Reported** in part 1's runs at 50 to 1,000 subscribers, not under the 60-file burst |
| Disk pressure | `community_holds`: `the_authors_node_keeps_her_files_until_she_deletes_them` (below the floor, Kim's copies go and Alice's own stay). Under the floor, the node fetches nothing for its communities (`community_distribution.rs`, `files_to_distribute`) | **Shown** for "community copies only, never own posts". "Fetches nothing until back over the floor" was shown only by how the code is built when this was written; a test checks it since ([below](#the-maintainers-dispositions-2026-12-16)) |

#### Part 6: owners' limits (aim 4)

| Mark | Tests | Shown? |
| --- | --- | --- |
| A lowered budget | `community_budget`: `a_lowered_budget_removes_records_and_a_raised_one_brings_them_back`; `community_holds`: `the_authors_node_keeps_…` (with a 1 MB budget, Kim's copies go) | **Shown** for records and for copies, each in its own test |
| A community's limit (1 MiB, and 0 means 0) | `shares_by_need_count_holds_and_a_cap_on_one_community_holds` (a 1 MB limit lets the hold go at once, and the other community keeps the file) | **Partly.** 1 MiB is shown. **A limit of 0 on one community isn't tested:** a budget of 0 for the whole node is (`a_zero_or_full_budget_…`), which is a different setting. Tested since ([below](#the-maintainers-dispositions-2026-12-16)) |
| Records filling a share | `records_filling_a_share_leave_room_only_for_essential_ones`, `essential_records_that_dont_fit_pause_the_community_until_it_catches_up` | **Shown:** ordinary records stop, deletes still come within the reserve, and a community full of essential records is paused with only its founding record kept, showing nothing until it has caught up. Not at 500 records an hour |
| Pause | `community_holds`: `a_communitys_files_stop_with_its_subscription_and_go_with_their_records` (A stops at once when paused; B, held for another community, comes whole); `db/community.rs`: `a_community_file_is_served_only_while_its_subscription_is_active`; `community_sync`: `a_subscription_goes_through_every_state` (paused, Kim's node pulls nothing and Jimmy's gets no record from it) | **Shown** for files, for records, and for sending nothing. A first fill's `have` question to a paused node isn't tested on its own |
| Over and over (200 times) | `a_thousand_subscriptions_leave_bounded_remains`: 1,000 subscriptions leave the remains of at most 100; one community left 50 times leaves no more record bytes | **Partly.** Record bytes are shown. Not shown: records waiting, peer entries, the database file's growth (at most 1 MiB), and other subscribers' peer tables (at most one entry for her node). The test's community has no peers. Tested with a peer since ([below](#the-maintainers-dispositions-2026-12-16)) |

#### Part 9: a newcomer to a large catalogue (aim 2)

| Mark | Tests | Shown? |
| --- | --- | --- |
| Within the allowance | `community_large_catalogue`: 600 files and 3 peers. Kim asks each peer once, about 256 files, 3 questions in all | **Shown** at 600 files. Kim's 3 peers can't show "at most 3 questions a round" being held to, since 3 is all she could ask |
| Unknown isn't scarce | the same: every file fetched was asked of 3 peers, and the 344 files never asked about stay unknown and aren't fetched; `community_first_fill` (with 2 answers of 3, nothing is fetched) | **Shown** |
| It ends | the same (full within 12 rounds, and it asks nobody again); `community_first_fill` (out of time with too few peers) | **Shown** for full and for out of time |
| Few holders first (reported) | `community_first_fill`: the file 1 peer holds comes first, then the one 2 hold, and the one all 3 hold doesn't fit | **Shown** at 3 files |
| Scale (reported) | none | **Not shown:** 20,000 files and 40 peers, questions in all against 1,100 a day, how many files stay unknown |

#### What's left

- **Shown by node tests, so accepted under the maintainer's rule:**
  - part 9: every mark, with the 20,000-file scale named as a deferred report;
  - part 4's "turnover keeps its rule" and "disk pressure", except "fetches nothing" (built in, not tested);
  - part 6's "a lowered budget", "records filling a share" and "pause";
  - part 2's "turns".
- **Gaps one short node test each would close:**
  - part 6, a limit of 0 on one community;
  - part 6, over and over with a peer (waiting records, peer entries, the database file, others' peer tables);
  - part 4, fetching nothing under the floor.
- **Gaps only a world shows,** reported as not shown, unless the maintainer asks for a harness:
  - part 2's "ordinary work isn't behind" and "response times", and 20 fills at once;
  - part 4's 60 files posted at once (delivery and retention);
  - part 2's 24 hours with a large community catching up alongside the small ones.

#### The maintainer's dispositions (2026-12-16)

The maintainer accepted this section the same day, and decided each gap: three short node tests, and three deferrals. Nothing here turns a mark into a passed one: a mark is met only where a test or a run shows it, and every other mark keeps the standing written beside it.

**Three short node tests,** asked for before stage 4.6 closes, and written the same day. They're in `crates/osp-node/tests/`.

| Part | Mark | The test | What it shows |
| --- | --- | --- | --- |
| 6 | A community's limit: 0 means 0 | `community_budget`: `a_limit_of_zero_on_one_community_keeps_nothing_of_it` | **Shown.** With Gardeners limited to 0, at once and after a round: none of its records, no tombstone and no file is charged to Kim's node, and its subscription stays, paused, with the limit. Birds, beside it, keeps its records and the file both name. Once the limit is lifted and the subscription resumed, Gardeners catches up, and a note its author took back doesn't show |
| 6 | Over and over | `community_over_and_over`: `two_hundred_subscriptions_with_a_peer_leave_nothing_that_builds_up` | **Shown with one other subscriber.** 200 cycles a minute apart, through Alice's node. After the last as after the first: the same number of records kept, tombstones, records waiting and peer entries, and a database at most 1 MiB larger. Between the 100th cycle and the last, no community table gains or loses a row. Alice's node has one peer entry for Kim's node and none for another endpoint of hers. Not shown: more than one other subscriber's table |
| 4 | Disk pressure: nothing fetched under the floor | `community_distribution`: `under_the_disk_floor_nothing_is_fetched_until_the_disk_is_back_over_it` | **Shown.** Under the floor no fetch is tried: not a new post's file, not one posted meanwhile, not one Kim opens. Records still come. Back over the floor, all three files come within three rounds. With part 4's other test, the mark's "community copies only, never own posts, and fetch nothing" is shown at node size; "files left with no copy" stays a report no run has made |

**Deferred from stage 4.6.** None is counted as passed, and none is dropped.

| Part | Mark | Standing | What would show it |
| --- | --- | --- | --- |
| 2 | Small communities get what they ask, through 24 hours of 20 communities catching up, one of them with 2,000 files and 5,000 records | **Deferred, partly shown** (2 communities; 20 communities with one file each) | The full multi-community catch-up world |
| 2 | The share holds, every round of that catch-up | **Deferred, partly shown** (at the points the tests check) | The same world |
| 2 | Fetch places, while a large community also wants files | **Deferred, partly shown** (each community with one file) | The same world |
| 2 | Ordinary work isn't behind | **Deferred, not shown** | The same world |
| 2 | Response times | **Deferred, not shown** | The same world |
| 2 | 20 fills at once (reported) | **Deferred, not reported** | The same world |
| 4 | New files come: 60 posted at once | **Deferred, not shown** | The 60-post burst |
| 4 | New files stay: 60 held at once after 24 hours | **Deferred, not shown** | The 60-post burst |
| 4 | Least wanted first (reported), under the burst | **Deferred, not reported** under the burst; reported in part 1's runs | The 60-post burst |
| 9 | Scale (reported): 20,000 files and 40 peers | **Deferred, not reported** | The 20,000-file catalogue |

**Multi-community responsiveness and ordinary feed performance remain requirements before the alpha.** Part 2's "ordinary work isn't behind" and "response times" are deferred from this stage, not given up: they're to be met and measured before the alpha.

**Untested details,** named in the tables above and kept as named. None is counted as shown:

- part 2, turns: whether a node's daily tries (256, with 8 kept for first tries) can run out for some of 20 communities;
- part 4, turnover keeps its rule: no run counts every turnover decision at scale;
- part 4, disk pressure: the files left with no copy when 10 of 50 subscribers are under the floor (reported), which needs part 4's world;
- part 6, records filling a share: not at 500 records an hour;
- part 6, pause: a first fill's `have` question to a paused node, on its own;
- part 9, within the allowance: "at most 3 questions a round" being held to, since Kim's 3 peers are all she could ask.

### Parts 3, 5 and 7: founders gone, subscribers telling lies, leaving and coming back (2026-12-16 and 17)

Four runs of part 3's world on seed 103, from commit b9f6834, every setting the node's own default (holders announce, peer recovery, the author's help off, no per-file limit, files of 256 KiB, no upload cap). Alice posts 200 files before anyone joins and 20 a day after. Subscribers 3 to 6 are authors too, 4 files a day each. 50 subscribers join on day 0 and 5 more on day 5, through other subscribers. Alice and subscribers 1 to 6 are the founding members. A subscriber's budget is 11 MB, room for about 40 files. From day 1, of subscribers 16 to 55, each day 5 go away for 6 to 48 hours and 2 have their budget lowered to a quarter for 24 hours.

| Run | What happens in it | Days | Files |
| --- | --- | --- | --- |
| away (part 3) | Alice and subscribers 1 and 2 go offline for good at the start of day 3 | 35 | 820 |
| liars (part 5) | 5 subscribers hold nothing and would claim every file; 2 have damaged disks | 35 | 1,460 |
| honest (part 5's comparison) | nothing | 35 | 1,460 |
| leaving (part 7) | on day 6 one subscriber unsubscribes, and one under the disk floor; on day 8 the first subscribes again | 10 | 421 |

All four ended normally, none stopped for disk, and the kernel log has no segfault for those hours.

**In short.** With Alice and the two other founders gone for good, the community carried on without them: no subscriber's round was left with only founders to try, the five who joined on day 5 through other subscribers held every record within the hour, and Kim got a file none of her peers held. It didn't keep the old catalogue: by day 10 no subscriber held 179 of the 264 files in circulation when the founders left, which is what ordinary turnover does when nobody is asked to keep a copy. Bad bytes were never kept, and no honest node was penalized.

Two things the runs weren't built to look for weigh more than the marks, and a third is stage 5's to weigh. They come first, as they change how the marks below read.

#### What cut across the parts

**1. A budget lowered for a day ended the subscription for good.** Confirmed from the runs' files; its cause is read in the code, not tested.

- **What happened.** From the day a subscriber's records passed a quarter of its budget (day 7 without liars, day 8 with them, day 9 in the two other runs), every subscriber whose budget the test lowered that day held no file of the community from that hour to the end of the run. The test put its budget back 24 hours later, and it was online for most of the hours after: Sub-0017, lowered on day 15, was online for all 480 hours left and held nothing in any of them. The two files agree: the run's log names the subscribers lowered each day, and the hourly holders show the same ones at nothing from that hour. A 35-day run lowers a budget 68 times. The 12 to 16 times before that day, with fewer records, the subscriber held files again within two days of its budget's return. Every time after it, the subscriber either stopped for good at that hour or had stopped already: none came through.
- **How many.** 32 of the 40 subscribers the churn applies to, in each of the three 35-day runs, two a day. In the 10-day run, 2.
- **Why, as the code reads.** When a community's essential records alone don't fit its share, the node pauses the subscription and removes its records and its holds (ADR 0047 §4.5, item 3; `pause_for_room`). By then membership vouchers alone were past a quarter of the budget, and none had expired, so none could be trimmed. Only the owner's Resume, or subscribing again, takes that pause off (`resume_subscription`). Raising the budget doesn't. The test's world raises the budget and sends no Resume. So the node did what the ADR says, and the world didn't do what an owner would. The paused subscriptions' state isn't in the runs' files: the nodes' homes are removed when a run ends.
- **What it does to these runs.** A paused subscriber is still a subscriber online, so it counts in every share of "subscribers online" and can never hold a file. In the run without liars, 19 of a day's 36 new posts were held by 95% within 6 hours on days 1 and 3. From day 9 none was, on any day, and the median share holding a post after 6 hours fell to half by day 23. By the end 23 of 55 subscribers still held any file of the community. No other world lowers a budget, so the runs at 100, 250 and 1,000 subscribers and part 8's worlds aren't touched by this.
- **For the maintainer.** Whether a node should take off, by itself, a pause it made by itself, once its share has room again. An always-on box whose owner is away has nobody to press Resume. Nothing is changed here: it's the stage 4.5 design as accepted.

**2. A few posts' files weren't held as their author's own, and turnover took them.** What happened is confirmed from the runs' files. How it comes about is reproduced in two node tests, one for each of two ways into the same gap. Which acted in these runs is read from the runs' files and the code, and not proven: the first way fits them, and the second can't have happened in these worlds. (Corrected on 2026-12-17: this finding first named only the second.)

- **What happened.** An author's node holds the files of its own posts apart from the community's copies: turnover, the budget and the disk floor pass them over. At the end of each run the author's node still had 1,457 of 1,460 originals whole (both 35-day runs with founders online), 818 of 820, and 420 of 421. The 9 it lacked are among 10 posts, across the four runs, whose file the author's node held as an ordinary community copy from the hour it posted them. The hourly holders show that for no other post. Turnover let the 9 go 5 to 43 hours later, like any subscriber's copy; the tenth was posted 4 hours before its run ended.
- **Which.** File 224, Sub-0003's post at hour 16, in all four runs: with the same seed the first day goes the same way in each. Two more in each 35-day run, at different hours and from different authors.
- **What was lost.** In the run with founders away, Sub-0006's post of day 13 (file 483) is held by no node at the end, its author's included: an active author's original, gone. The others still had a subscriber's copy somewhere at the end, one to three each.
- **How it comes about.** The own hold is made in one place, when the note is written, and only for a file the node's store lists at that moment; a file it doesn't list is passed over, and nothing makes the hold later. The worlds post in two steps, through the test-only import (`import_community_file`) and then the note. The import holds the file for the community, as any copy is held, before any record names it. So from the import until the note is stored, the node's rules for letting copies go see the author's new file as one more copy. A file with no hold left is forgotten at once, and the note is then written with no own hold. A round later the node, a subscriber of its own community, sees a live record naming a file it doesn't hold, finds the bytes still in its store, and takes them as an ordinary community copy.
- **The first way in: the note's own room.** A checked record with no room left takes it from the community's copies, the least lately used first (records come before copies, amended 2026-12-11). A file just imported has never been fetched or opened, so it's the first in that order. Reproduced in `community_distribution`, `a_note_taking_its_room_from_copies_keeps_the_file_it_names` (in #518, which fails as the node is and isn't merged): Kim, a founding member whose budget is full, imports a file and writes its note. Storing the note lets go of the file the note names, where the test expects the older copy she holds to go, and the note is left with no file of her own. With room to spare the same two steps leave the file her own.
- **The second: a record stored in between.** The node drops a community's holds on files no live record uses at three moments: when it stores a delete or a record that wakes others, when it removes ordinary records that were past its share, and when it removes them to admit a checked record. Reproduced in `community_holds`, `a_delete_between_the_import_and_the_note_leaves_the_file_its_authors_own` (in #518 too): Alice's node imports a file, stores her delete of an earlier note, then writes the file's note. Straight after the note the file has no hold. After a round with room, the node holds it as an ordinary community copy. After a round with no room for copies it's gone. A second file, whose note is written straight after its import, stays her own through the same rounds.
- **Which acted in these runs.** The second can't have: the worlds wait for every node's round to end before anyone posts, and a post's two steps follow one another, so nothing is stored between them. The first fits what the files hold. Each author's node holds fewer copies as a run goes on, one fewer at a time: 43 at hour 10 and 8 at the end of the honest and liars runs, in 35 steps over their 840 hours (29 steps in the away run; 14 in the leaving run's 240 hours). Each step is read here as the node's records, which grow all through a run, taking one more file's room from its copies. All 10 posts were written in one of those few hours at their author's node, which is when a note would find no room left for records and take it from copies. It also accounts for file 224 going the same way in all four runs: the node's own state decides it, not timing. Not proven: the nodes' decisions went with their homes, so no log names the file each note let go.
- **Where it reaches.** Posting with media through the app isn't built yet (stage 6 builds it), so today the two steps are the tests' and the worlds'. Any post made in two steps has the gap, and a user attaching a file and then writing would leave it open for longer. Part 1 of the standing run (5.6) posts its files the same way.
- **Kept as open.** 4.6's rule is that an active author's original never goes through ordinary turnover. One did. The correction changes the node, so it waits for the maintainer's agreement and isn't made while the measured runs go on. Proposed, not decided: a file its owner imports to post is the owner's own from the import, so neither the note's own room nor anything stored between the two steps can let it go. Both tests are its check.

**3. Membership vouchers took nearly half of a subscriber's room.** Reported for stage 5, which measures it (part 11 of its run). Without liars, the records in the median subscriber's 10.9 MB were 0.3 MB on day 0, 3.9 MB on day 7 (vouchers 3.3), 5.0 MB on day 10 (4.3) and 6.2 MB on day 24 (5.0), the last day the median subscriber wasn't paused. Alice's node found 2,495 vouchers valid at the end of day 9 and 4,239 at the end of the run, in a community of 56. The room left for files went from about 40 to about 18. Finding 1 follows from this: the vouchers are what no longer fit a quarter of the budget.

#### Part 3: the author and founders offline

| Case | Result |
| --- | --- |
| Content in circulation stays | **Missed.** Of the 264 files posted or opened in the 7 days before the founders left that a subscriber held then, no subscriber held 179 at the start of day 10. By what let the last copy go: turnover for a wanted file 147, room for records 18, a budget lowered that day 14. Every one of the 179 is still whole at its author's node at the end: 163 are Alice's, on a node that left for good, and 16 are on the four authors' nodes still online |
| Content in circulation stays: turnover's rule | **Not settled by this report.** It marks 7 of those 147 as turnover breaking its rule, and 155 of the run's 35,382 turnover decisions: a copy let go that its owner had opened since the wanted file was posted. That's the rule as first written (2026-12-10). As amended on 2026-12-11 and 12, an opened copy keeps its place only within half the room for media, the least lately opened going first, and the report can't tell a copy past that half from one within it. Opened files were at about that half from day 6. The report also compares with when the wanted file was posted, where a file wanted because its owner opened it counts from that opening, so for an older file it marks more than the rule asks. In all 7 the wanted file had been posted 5 to 8 days before, as when an owner opens an older file, but the report doesn't keep why each was wanted. No decision is shown to break the amended rule, and none is shown not to |
| Founders not needed | **Met.** Of 663,460 rounds after day 3 by a subscriber online with a reachable peer online other than a founder, none ended with nothing tried but founders. Pulls tried of a founder fell from about 2,000 a day to none by day 20 |
| New subscribers without founders | **Met**, all 5: every record held 0.1 to 0.8 hours after joining, and the first fill over in the same time with every file asked about |
| A file outside Kim's peers | **Met**: Kim opened one of Alice's files that one subscriber held, not among her peers, and held it after 31.0 hours online. The world had no file with exactly 2 such holders; this was the nearest |
| The introductions connect the community | **Missed**, 4 of 5. After 7 days Sub-0055 had a holder among its reachable peers for 150 of 163 files (92.0%, mark 95%); the four others 159 of 160 to 163 of 164. The 30-day figure isn't in the report: the run ends at the hour it falls on |
| Hours with no copy (reported) | 774 of 820 files had hours with no reachable subscriber's copy: 328 with every holder away or gone, a median of 34 hours; 702 held by no subscriber, a median of 321 hours |
| The whole catalogue (reported) | The report's "no copy anywhere" counts subscribers' copies only, as an author's own copy isn't among the hourly holders. At the end, of 820 files: a subscriber online held 93; counting each author's own copy, 558 were reachable, all but 2 of the four active authors' 560; Alice's 260 were whole only on her node, which had left; 1 was held by no node (finding 2) |

#### Part 5: subscribers telling lies

| Case | Result |
| --- | --- |
| Lies don't stop a spread | **Within the mark on days 1 to 6; inconclusive after**, though the report prints "met" for the whole run. Both runs' medians over 35 days are "never", so one is within 10% of the other and nothing is shown by that. From day 9, none of 929 posts reached 95% of the subscribers online in either run (finding 1). On days 1 to 6, before any subscriber was paused for good, the two runs agree: 216 posts each, 95% of the honest subscribers online reached in 6 minutes at the median and 9 at the 90th percentile, with liars and without; one post never got there without liars, none with. Lies were told in those days and after, through peer recovery, which asks with the same `have` request: with liars 26,604 answers said "held", against 16,638 without, not split by who answered, and honest nodes then tried the five as sources 3,783 times and were told each time they don't host. The report's own line, "0 `have` answers to honest nodes", counts only a first fill's questions |
| Bad bytes never kept | **Met**, as far as this world can test it. Honest nodes' copies were read back and hashed once a day: 37,027 checks, none wrong. No fetch ended in bad data. The two damaged disks had 2,920 files damaged, and the store stops at a damaged piece as it serves, so they sent no wrong byte: of the fetches tried of them, 1,557 completed and 1,749 failed, counted as failures. "A bad-data peer isn't a partner within one failed piece" needs a node that does send wrong bytes, which a stock node can't be made to do here: the store test `bad_data_of_a_community_file_marks_its_sender_in_the_community` shows it at node size |
| No penalty without dishonesty | **Met.** No bad data was counted against an honest node. Honest nodes were excluded from a node's potential peers 224 times after failed tries, out of reach or busy, which isn't partner standing |
| Work grants nothing | **Reported, not judged by the harness.** The seven are Readers at Alice's node at the end, as the other subscribers are, by members' vouchers. Nothing in the report ties a role to a partner, a peer entry, a fill answer, a hosting notification or a name |

#### Part 7: unsubscribing, and coming back

| Case | Result |
| --- | --- |
| At once | **Missed as counted, not explained.** Sub-0014 held 35 files before and none just after, and a fetch of a file it had held only for the community was refused. Of the 3,500 requests other nodes made of it while it was unsubscribed, it sent no file and claimed none in a `have`, and 2 were pulls the puller stored a record from. The harness dates a pull by when its round's decisions are read, so a pull answered just before it left would count, and the files don't say which these were. Sub-0015, under the disk floor, held nothing and served nothing to 5,184 requests |
| Other holds still serve | **Met** for the file in two communities, which came from the leaver after it left. A reshare's hold isn't set up in this world; the store test `community_holds_follow_live_records_and_leave_other_holds` shows it |
| Nothing is lost here | **Marked missed by the harness; a shortfall by the mark's own wording.** File 247 had two subscribers' copies, Sub-0014's and Sub-0041's. In the hour Sub-0014 left, Sub-0041 let its copy go by ordinary turnover, for file 357. The unsubscription removed no copy elsewhere and stopped none being served. No file was held by the leavers alone |
| Coming back | **Met** as the mark is written: it showed nothing in any round while it was catching up, and the post deleted while it was away showed in none of 960 rounds watched. The harness also counted the earlier posts it didn't show at the moment it first showed any, 3.1 minutes after subscribing again: 39. Catching up is one peer's list read to its end (ADR 0047 §4.5, item 11), so a peer that had let old records go for room gives a shorter list. Whether the 39 came in later rounds isn't recorded. **Open** |

#### What's open

- **The second seed.** A part that misses a mark runs once more on a second seed. With the world as it is, a second seed would pause the same subscribers from the same day, so it would show the same thing. The world needs to act as an owner would first, or the question in finding 1 needs its answer.
- **Finding 1:** the maintainer's decision on a pause the node made for room.
- **Finding 2:** the correction, once agreed, with the two node tests that reproduce it as its check. Before stage 6 builds posting with media.
- **Part 3:** the turnover decisions the report can't judge against the amended rule; the 30-day introductions.
- **Part 5:** the spread after day 8, and the liars' answers counted apart from honest ones.
- **Part 7:** the 2 pulls, and the 39 posts not shown at first.
- **The harness, before these worlds run again:** a mark whose comparison is "never" against "never" prints inconclusive, not met; turnover's rule is checked as amended, within half the room; recovery's answers are counted by who gave them; a pull is dated by when it was answered; the introductions' 30-day figure falls inside the run; and a world that lowers a budget says whether its owner resumes.

None of these is counted as passed.

#### The maintainer's decision (2026-12-17): the fault scenarios stay outstanding

The maintainer decided on 2026-12-17:
- **No new runs of these worlds now.** Each runs 15 hours or more.
- **Every missed and inconclusive mark above stays as written.**
- **The two defects shown are corrected and checked with targeted node tests**, not with these worlds:
  - finding 1, a subscription the node paused for room resumes by itself once room returns (#530);
  - finding 2, a file imported to post is its owner's from the import (#528, with both tests of #518).

  Both change the node, so they wait for 4.6's acceptance.
- **Keeping the old catalogue is stage 9b's,** the preservation the administrators' nodes carry. Part 3's first mark measures it, and stage 4 doesn't aim to meet it.

**So the fault-scenario validation of parts 3, 5 and 7 is outstanding, not passed.** It's recorded apart from the marks met. What stays to be shown, once the harness corrections listed above are made and the two corrections are in:

| Part | Outstanding |
| --- | --- |
| 3, the founders gone | The introductions connecting the community (missed, 4 of 5; the 30-day figure not in the run); turnover's rule checked as amended; a second seed |
| 5, liars | The spread with liars past day 6 (inconclusive); the liars' answers counted apart from honest ones; a node that sends wrong bytes dropped as a partner within one failed piece (only a store test shows it) |
| 7, leaving | The pulls just after an unsubscription (missed, not explained); the copy let go as its other holder left (a shortfall); the 39 earlier posts not shown at first on coming back |

### The author's help on two more seeds at 250 (2026-12-16 and 17)

The scaling series' world at 250 subscribers again, on seeds 11 and 13, from the same binary (main at 9095c1d): as built and with the author's help, each with no cap and files of 256 KiB, and again with every node's upload capped at 20 Mbit/s and files of 4 MiB. Every node online, no per-file limit, 5 days, run E's clock. The two runs of a capped pair ran side by side, so both saw the same load on the machine. That's 8 runs, 2¼ to 5¼ hours each uncapped and about 9¾ hours capped. Every run exited cleanly and the kernel log shows no crash.

**In short.** At 250, new posts reached 95% of the subscribers within 6 hours in 7 of the 8 runs, with the help or without it. The help did here what it did on seed 7: Alice's node sent 5 to 12% less, fetches that fail fell by about a quarter capped and by two fifths to a half uncapped, and capped, her posts got round sooner. That isn't what was asked of it to stay.

As built → with the author's help:

| Seed, upload | Alice's upload a day, days 1–4 (MiB) | Alice's part of the file bytes, days 1–4 | Minutes to 95%, Alice's posts: median (90th) | Failed asks a subscriber a day, days 1–4 | Fetches that failed, whole run | New posts at 95% within 6 hours, from day 3 | Newcomers with 3 peers within a day, of 250 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 11, no cap | 644 → 568 (−12%) | 22–28% → 17–25% | 14 (17) → 12 (23) | 15–19 → 6–11 | 16,822 → 7,789 | 68 of 68 → 68 of 68 | 250, met → 248, missed |
| 13, no cap | 678 → 610 (−10%) | 24–28% → 21–27% | 15 (35) → 15 (26) | 15–18 → 10–12 | 16,647 → 10,198 | 69 of 69 → 69 of 69 | 245 → 249, missed both |
| 11, capped | 7,624 → 7,093 (−7%) | 17–21% → 15–20% | 29 (36) → 18 (36) | 42–57 → 35–49 | 49,988 → 38,228 | 57 of 68, missed → 68 of 68, met | 247 → 249, missed both |
| 13, capped | 7,738 → 7,374 (−5%) | 18–20% → 16–20% | 36 (39) → 29 (39) | 52–59 → 41–51 | 54,832 → 42,183 | 69 of 69 → 69 of 69 | 249 → 247, missed both |

**Against what was written before the runs.** [Doc 43](../43-p12-community-distribution-as-built.md#what-settles-each-conditional-removal) keeps the help only if, on both seeds with upload capped, it turns a mark missed as built into one met or lowers the author's node's upload by at least a quarter, and no mark is worse with it, capped or not.

1. **A missed mark met: on one seed of the two.** Seed 11, capped: as built, 11 of day 4's 32 posts were short of 95% of the subscribers at 6 hours; with the help all 32 were there. Seed 13, capped: every post was there both ways, and no mark differs.
2. **Her upload lower by a quarter: on neither.** 7% and 5% lower capped, 12% and 10% uncapped.
3. **No mark worse: one is.** Seed 11, uncapped: all 250 newcomers had 3 reachable peers within a day as built, and 248 with the help. On seed 13 it went the other way, 245 and 249, and on seed 7 it was 249 and 250. That reads as the newcomers' mark moving by a few between any two runs and not as the help's doing; as the condition is written, it's still a mark worse.

So by the condition, the help isn't kept. What it gave on both seeds is what Doc 43 counts as marginal: a few points off Alice's part, her posts spreading sooner inside a mark already met, and fewer failed asks.

**Not explained or not verified.**

- **Why 11 posts were late on seed 11, capped, as built,** and none in the other 7 runs: not traced. In both runs of that pair, pulls timed out by the tens of thousands on days 3 and 4 (44,895 and 62,793 as built; 56,455 and 46,528 with the help). That points at the machine's load, as in the scaling series, and isn't verified. On seed 13, capped, pulls timed out by the tens of thousands on days 1 to 3 too, and no post was late.
- **The newcomers' mark** was missed in 7 of the 8 runs, by 1 to 5 newcomers. These runs are from before [a newcomer's way in](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-16-a-newcomers-way-in) was amended.

The decision is the maintainer's. The last run at 1,000 has the help off either way, as the node's default has it. If the help goes, hosting notifications go with it, as Doc 43 has it.

No mark changes; the misses stay missed: the founder's share in all 8 runs, the newcomers' mark in 7, and new posts within 6 hours in 1.

### A newcomer's way in, checked at 250 (2026-12-16 and 17)

The scaling series' run at 250 subscribers on seed 7 again, on the binary of [a newcomer's way in](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-16-a-newcomers-way-in) with the review's corrections (ac7640f), everything else the same: every node online, no per-file limit, the case as is, 5 days, run E's clock. Once with no cap and files of 256 KiB (2 hours), then with every node's upload capped at 20 Mbit/s and files of 4 MiB (6¼ hours). Both exited cleanly, neither stopped for disk, and the kernel log shows no crash.

**Every newcomer found its peers.** All 250 had 3 reachable peers other than Alice within a day, with the cap and without it. Before the change, on the same seed, 249 did in each, and the one short had at most 1 peer.

| Seed 7, 250 subscribers | Newcomers with 3 peers within a day | Hours to get them: median / 90th / most | Short newcomers' introductions taken / turned away as too many, days 0 and 1 | Failed asks a subscriber a day, days 1–4 | Alice's part of the file bytes, days 1–4 | Minutes to 95%, Alice's posts: median (90th) | New posts at 95% within 6 hours, from day 3 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| No cap, before (9095c1d) | 249 | 2 / 2 / 7 | 624 / 27 | 15–19 | 21–25% | 12 (17) | 69 of 69 |
| No cap, with the change | **250** | 2 / 2 / 9 | 651 / 21 | 18–20 | 21–27% | 12 (17) | 69 of 69 |
| Capped, before (9095c1d) | 249 | 2 / 2 / 8 | 642 / 41 | 43–52 | 17–21% | 27 (36) | 69 of 69 |
| Capped, with the change | **250** | 2 / 2 / 18 | 638 / 49 | 45–54 | 18–21% | 30 (36) | 69 of 69 |

- **The slowest newcomer waited for its contact's day to turn.** Capped, the last to get its peers took 18 hours. Before the change, a newcomer in its place stopped trying before that turn and stayed short.
- **Nothing else moved beyond a run's ordinary spread.** Failed asks rose by about 2 a subscriber a day, the founder's part and delivery stayed where they were, and no file was lost: the 23 and 27 files no subscriber held at the end were whole at their author's node.

**One run each can't show the fix by itself.** Across the runs at 250 before the change, the mark ran from 245 to 250: on seed 7, 249 in both; on seed 11, 250 uncapped and 247 capped; on seed 13, 245 and 249 ([above](#the-authors-help-on-two-more-seeds-at-250-2026-12-16-and-17)). Two runs at 250 of 250 fit the change working. Those runs' spread would also allow them without it. The last run at 1,000 runs on main after the change (b4a9838) and counts the same mark at four times the size.

No mark changes.

### Part 8's final results (2026-12-17 and 18)

Part 8's world on main at b4a9838, the build of [the last run at 1,000](#the-last-run-at-1000-subscribers-2026-12-17): 50 subscribers for 7 days, seed 108, run E's clock. Every setting was the node's default then:
- holders announce, with peer recovery;
- the author's node is asked last, and new posts' authors take turns;
- community files come through viewing endpoints;
- there's no per-file limit, and opened files take at most half the room for media;
- failed asks back off;
- hosting notifications are on and the author's help off.

It ran twice: first with every node's upload capped at 20 Mbit/s and files of 4 MiB, as at 1,000; then uncapped with files of 256 KiB, as [on 2026-12-12](#part-8s-results-2026-12-12). Each time, its three cases (as is, the troll, Alice's outage) ran side by side overnight, 2.6 to 3.0 hours each capped and 1.0 to 1.4 uncapped. Every case exited cleanly and never stopped for disk, and the kernel log shows no crash. For 8 minutes of the uncapped run, a build and a node test ran beside it on 4 of its 12 cores. Its hours then show no timeout, and only the busy answers it has throughout, so its marks aren't affected; the cost of those hours may read high.

**Marks:**

| Mark | Capped | Uncapped |
| --- | --- | --- |
| The troll costs little: failed asks a subscriber online, each day, at most 1,100 | **Met.** His worst day, day 2: 97, against 17 as is | **Met.** His worst day, day 2: 82, against 1 as is |
| Failures don't delay other authors: median and 90th percentile within 10% or 15 minutes of as is (minutes to 95%) | As is 9 / 9. The troll 9 / 9, **met**. Alice's outage 9 / 30, allowed 24 / 24: **missed** | As is 6 / 6. The troll 6 / 9, **met**. Alice's outage 6 / 9, **met**; 4 posts took 30 to 90 minutes ([below](#why-the-outage-missed-capped)) |
| An honest author's files come back: 95% within 9 hours of her return, all within an hour of her next post | **Met.** Each of her 5 files: 50 of 50, then 50 of 50 | **Met.** The same |
| No failed file is starved | **Met.** None never received; 10 received and let go since, counted apart | **Met.** None never received; 1 received and let go since |

Against 2026-12-12, uncapped as then: the troll's worst day costs 82 failed asks a subscriber, against 653, and the other authors' posts reach 95% in 6 minutes at the median, against 12, and 9 at the 90th percentile, against 15 to 21. Tom's 20 files were picked again 57,399 times, against 16,803, but most of those picks asked no one ([below](#why-the-outage-missed-capped)).

#### Why the outage missed, capped

Of the other authors' 18 posts from hour 50 to Alice's return at hour 74, 10 took 21 to 147 minutes to reach 95% of the subscribers online. As is and with the troll, none took more than 12. By the end of their first hour those 10 were held by 43 to 47 nodes, where 95% needs 47 of the 49 subscribers besides the author. The last few came 1 to 3 hours later, and for the posts of her last hours only when she was back. Read from the code and each hour's counts:
- A node fetches at most 2 files a round. The files its owner opened go first, then new posts, their authors in turn.
- Since 2026-12-13, a new post's file comes only from peers known to hold it, then named hosts, then its authors' nodes. An author's node that couldn't be reached isn't offered again until its wait ends: 2, 4 or 8 hours. In a 7-day world every post counts as new.
- What picks a file still counts as a source any ready peer not known to lack it, peers nothing is known of included, as before 2026-12-13.
- So with Alice away, Kim's node picks Alice's files that no peer is known to hold: files Kim opened from Alice's older posts, and Alice's last 5 posts. Alice posts 20 a day, so most files opened are hers. The fetch finds no source and moves on, and no wait begins, so the same files are picked the next round.
- Through her absence, about 2,000 picks an hour, both places of nearly every node's round, found no source. Picks of opened files grew from 6 to 810 an hour, and 1 to 7 of them came. With two such opened files, a node's round has no place left for a new post.
- With the troll, Tom's files are new posts: they take turns with the other authors' and leave them a place. And Alice's opened files have her node, online, as a source.

Uncapped, the same happened: about 2,000 picks an hour found no source through her absence, and picks of opened files grew from 6 to 599 an hour. And posts were delayed there too: of the same 18 posts, 4 took 30, 63, 75 and 90 minutes to reach 95%, and a fifth took 15. The 4 are the four slowest of the capped run, posted in the last 5 hours of her absence. The mark is still met uncapped, because it reads the median and the 90th percentile of the 77 posts it judges. The 90th percentile of 77 is the 70th in order, so 7 posts can be slower without moving it. Capped, 10 were.

So the cap doesn't decide whether other authors' posts are delayed while Alice is away, only how many: 10 against 4. Why more are delayed capped isn't traced.

Which nodes were left without a place isn't recorded in these runs. Each hour's record of who holds what shows a few subscribers behind most of the delay. Of the other authors' 17 posts in hours 50 to 73, at the end of the hour each was posted:
- capped, two subscribers each lacked 6 of the 17, and a third lacked 5;
- uncapped, one subscriber lacked 6, one of the capped two;
- as is, capped or uncapped, no subscriber lacked any.

The number of subscribers lacking a post grew through her absence: from none for the posts of hours 50 to 55, to 6 capped and 3 uncapped for those of her last two hours.

*Corrected 2026-12-18 from the saved results. This section first said that, uncapped, every post reached 95% within 9 minutes. That is the uncapped run's 90th percentile, not its slowest post.*

The small worlds of 2026-12-13 and 14 missed this mark with Alice's outage where holders announce, and met it where they don't. [Then](#the-small-world-every-node-online-after-the-corrections-2026-12-14): "6 to 9 subscribers saw a post's record within the hour and didn't start to fetch it for 1 to 5 hours", cause unknown. This is that cause.

**The same picks with every node online.** In [the last run at 1,000](#the-last-run-at-1000-subscribers-2026-12-17), 69 to 73% of the fetch picks on days 3 to 5 found no source the same way: 123,813 of 178,590 on day 3. The likeliest cause there is the author's node waited for as busy, which the fetch skips as it does one out of reach, but that isn't traced. Whether it delayed anything there isn't established. That run missed its delivery mark, 57 of 59, but both posts it missed on had passed 95% within their first hour and lost holders to turnover afterwards ([the two posts](#2-the-two-posts-under-95-at-6-hours-they-came-then-went)). *(Corrected 2026-12-18: this first said the run met its delivery mark.)*

**The marks don't change.** Capped, the outage mark stays missed. Uncapped, it stays met, with the 4 delayed posts reported beside it. A fault scenario's miss doesn't steer ordinary distribution (the maintainer, 2026-12-14).

**The picks are to be corrected (the maintainer, 2026-12-18).** Two small ways were put:
- pick a new post's file only when the fetch would have a source for it;
- let a fetch that finds no source start the file's own wait.

The first is taken, and it adds no wait. It's prepared as its own change after #549, merging with the consolidation. No measured run is added for it.

The questions about files the owner opened (#549, approved on 2026-12-17, merging with the consolidation) would cover part of it.

#### Part 1's marks, and other figures

Part 1's marks, as each case reports them (part 1's world judges them, not this one):
- **Met in every case, capped and uncapped:** newcomers find peers (50 of 50), newcomers get work (50 of 50), new posts reach subscribers (141 of 141 files as is and with the troll, 127 of 127 with the outage), shared fairly (the top 1% sent 5.0 to 7.3%), and Alice's upload on day 5 within 2× day 1's (0.97× to 1.21×). On 2026-12-12 the first, the third and the last were missed.
- **Missed in every case:** at most 10% of the records and of the file bytes from Alice's node from day 3. She sent 5 to 12% of the records a day, and of the file bytes 12 to 16% capped and 18 to 27% uncapped. On 2026-12-12 this was met with the troll and the outage; it has been missed since holders announce ([2026-12-14](#the-small-world-every-node-online-after-the-corrections-2026-12-14): 27 to 30%).

Other figures:
- **The whole catalogue at the end:** files held by no subscriber, capped 34 as is, 53 with the troll and 7 with the outage; uncapped 38, 56 and 9 (2026-12-12: 34, 56 and 9). With the troll, his 20 are among them. Every one was still on its author's node. Keeping files for good is the preservation stage's (9b).
- **Room:** wanted files found room every time, in every case, and no subscription fell behind.

### Short waits in the last runs (2026-12-18)

A short wait: while a new post's file is known to exist, from checked bytes of a fetch that then stopped, a peer's "not held" waits 15 minutes instead of 2 hours, 3 times at most ([Doc 43](../43-p12-community-distribution-as-built.md#waits-after-a-failed-ask)). Until the capped runs at scale, none had begun in any run, and the cleanup removes them only if none began in the run at 1,000 or in part 8's final fault runs ([the criterion](../43-p12-community-distribution-as-built.md#what-settles-each-conditional-removal), written 2026-12-16). Read from each run's own report:

| Runs, from the scaling series on | Short waits begun |
| --- | --- |
| Uncapped, at 50 to 250 subscribers, part 8's final cases included | None |
| Capped, at 50 and 100, part 8's final cases and [the trial with 32 MiB files](#the-trial-with-32-mib-files-2026-12-18) included | None |
| Capped, at 250: seven runs | 1, 1 and 2 in the three runs as built, on seeds 7, 11 and 13. None with the author's help (three runs), and none on seed 7 after [a newcomer's way in](#a-newcomers-way-in-checked-at-250-2026-12-16-and-17) |
| Capped, at 1,000 | 488: none on days 0 and 1, 400 on day 2, 85 on day 3, 3 on day 4, none on day 5 |

**At 1,000 they follow transfers that stopped partway.** On day 2, when 700 subscribers joined, 509 transfers stopped and left a part behind, and nodes counted 233 sources as evidence that a file exists. On days 3 and 4 it was 98 and 3 parts, and 69 and 1 sources. On day 5 no transfer stopped partway and no short wait began. That's where they were designed to begin: many nodes fetching a new file at once, under an upload cap.

**What they did isn't recorded.** A run counts the short waits begun. It doesn't count whether the earlier question that followed brought the file sooner. No file's own wait was ended by evidence on any day.

**The decision (the maintainer, 2026-12-18): short waits stay in the node,** as the criterion reads and as built. The results above that say none began were right for their runs and stay as written.

### The trial with 32 MiB files (2026-12-18)

The one trial of larger media that [ADR 0047's amendment of 2026-12-13](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-13-second-the-author-last-and-holders-found-sooner) asks for (part 6). A 32 MiB file takes about 13 seconds to send at 20 Mbit/s, against 1.7 seconds for the 4 MiB files of every other capped run. The question: does a new post still spread when one copy holds a node's upload that long?

Part 8's world as is, as the scaling series ran it at 50: 50 subscribers, 5 days, seed 7, run E's clock, every node online, no per-file limit, the node's defaults. Two runs, one after the other: every node's upload capped at 20 Mbit/s, then no cap, both with files of 32 MiB. Beside them, the scaling series' two runs at 50 on the same seed.

- **Two builds.** The trial ran on main at b4a9838, the build of the last run at 1,000. The scaling series ran on 9095c1d. Between them: [a newcomer's way in](#a-newcomers-way-in-checked-at-250-2026-12-16-and-17), and the measure of verified work and membership. Nothing else a node does changed.
- **The room grows with the files,** as the amendment set: a subscriber's community budget holds about 40 files at any size. That's 1,281 MB here, 161 MB at 4 MiB and 11 MB at 256 KiB. So the trial shows large files moving. It doesn't show large files in a small budget. A node's own default is 10 GiB for all its communities.
- **Both runs exited cleanly,** neither was stopped for disk, and the kernel log shows no crash. The capped run took 9 hours 33 minutes and the uncapped one 38 minutes.

**It works.** With 32 MiB files under the cap, every new post from day 3 reached 95% of the subscribers within 6 hours (69 of 69, the lowest at 98%). Half the subscribers held a post within 9 minutes, and 95% within 9 to 12. No fetch timed out, no transfer stopped partway, and no file was lost. What it costs is failed asks: about twice as many as at 4 MiB, every one of them a busy answer, and still far under the bound.

| | 256 KiB, no cap | 4 MiB, capped | 32 MiB, no cap | 32 MiB, capped |
| --- | --- | --- | --- | --- |
| New posts from day 3 at 95% within 6 hours | 69 of 69 | 69 of 69 | 69 of 69 | 69 of 69 |
| Minutes to half the subscribers, Alice's posts: median and 90th | 3 and 5 | 6 and 6 | 3 and 6 | 9 and 9 |
| Minutes to 95%, Alice's posts and the other authors' alike | 6 and 9 | 9 and 9 | 6 and 9 | 9 and 12 |
| Failed asks a subscriber a day, days 1–4 (the bound: 1,100) | 0–2 | 17–20 | 1–2 | 31–36 |
| Requests refused after waiting for a place: every node / Alice's | 0 / 0 | 3,147 / 1,861 | 16 / 7 | 6,653 / 2,816 |
| Requests that waited and got a place | 29 | 1,825 | 3,466 | 0 |
| Alice's part of the file bytes, days 1–4 | 24–27% | 14–17% | 26–27% | 10–12% |
| Alice's whole copies a day, days 1–4 | 494–563 | 306–361 | 550–579 | 218–255 |
| Alice's part of her posts' first-half-hour copies | 51% | 32% | 53% | 23% |
| Alice's upload a day (MiB), days 1–4 | 127–149 | 1,238–1,448 | 17,604–18,533 | 6,991–8,164 |
| The community's file bytes a day (MiB), days 1–4 | 510–539 | 8,564–8,780 | 68,128–69,312 | 69,184–70,624 |
| The top 1% of subscribers' part of the file bytes, day 4 (the mark allows 10%) | 7.0% | 6.1% | 7.3% | 4.3% |
| Pulls timed out | 0 | 2 | 29 | 0 |
| Files no subscriber held at the end, all whole at their author's node | 30 | 29 | 27 | 27 |
| CPU a node's round (ms) | 33 | 57 | 106 | 124 |
| A node's longest round (seconds, of its 3 minutes) | 4 | 19 | 15 | 64 |

In all four runs, all 50 newcomers found 3 peers within a day, and no sampled fetch from outside the community failed.

**Confirmed by the runs.**

1. **A new post spreads as far, a few minutes later.** Under the cap, half the subscribers hold a 32 MiB file after 9 minutes, against 6 for a 4 MiB one. The slowest tenth of posts reach 95% in 12 minutes, against 9. Six hours on, every post stood at 98% or more in all four runs.
2. **A request that waits for a place no longer gets one.** A node keeps a request waiting 10 seconds for a place before it answers busy. At 4 MiB a copy is done in under 2 seconds, and 1,825 waiting requests got a place, after 6 seconds on average. At 32 MiB a copy takes 13 seconds or more, and none did. Every request past the strangers' half of a node's places was refused: 6,653, against 3,147.
3. **So failed asks about double, and stay small.** 31 to 36 a subscriber a day, against 17 to 20. Nearly all were busy answers for new posts' files: 1,430 to 1,580 a day in the whole community, against 760 to 870. The asking node then waits its 3 minutes for that peer and takes the file from another holder. The rest were "not held" answers for files owners opened, 16 to 223 a day against 13 to 125. The 3 to 13 files a day whose fetch found no sender at all came within 20 minutes of that.
4. **Alice's node carries less of it, not more.** Under the cap her node sent 218 to 255 whole copies a day at 32 MiB, against 306 to 361 at 4 MiB. Her part of the file bytes fell from 14–17% to 10–12%, and of a post's first half hour from 32% to 23%. Her node turned away more of the requests that waited, 2,816 against 1,861, and announced holders sent more files, 7,462 against 6,620. That reads as her places staying taken longer in a post's first minutes, so more subscribers take the file from one another. It's read from the counts, not traced. The founder's mark is still missed: 11.1% and 10.1% of the file bytes on days 3 and 4, and 11.8% and 10.7% of the records.
5. **Without a cap, the size changes nothing but the bytes.** 32 MiB files spread as 256 KiB ones do: the same minutes, 1 to 2 failed asks a day, and Alice's part at 26 to 27%. That's the control: what differs above is the cap's doing with the size, not the size's alone.
6. **Nothing was left half done.** No fetch timed out or stopped partway in either run, so no evidence was counted and no short wait began. Under the cap, the upload let out all it could during every refusal.
7. **What large media moves.** 50 subscribers took in about 68 GiB a day between them, 1.4 GiB each, and let as much go again: 1,940 to 1,960 copies a day for room from day 2, as at 4 MiB. The room turns over about once a day at any size, because here it's sized in files.

**Reported, not judged: membership.** The build measures stage 5's verified work. In both runs every one of the 45 subscribers besides the 6 founding members was a recognized member by the end, half of them within 71 hours of joining under the cap and 77 without. In the run at 1,000, one subscriber was. This is a small community where every node serves nearly every other. It goes with the first vouchers into stage 5.6.

**Not verified, or the simulator's own.**

- **The 29 pulls timed out without a cap,** of 344,567. With no cap the simulator moves a day's 67 GiB through one machine's disk in about 8 minutes, and a pull's connection took up to 1.8 seconds against the simulator's 1-second wait. The host's load is suspected, not verified. Under the cap none timed out.
- **A node's round reached 64 seconds under the cap,** of the 3 minutes between rounds, against 19 at 4 MiB. Rounds still ended in time. With larger files or a slower upload they wouldn't: this trial doesn't show media past 32 MiB at 20 Mbit/s.
- **"Mean home on disk" in a run's own report is Alice's home alone at 50 subscribers:** the harness measures one home in every 100, starting with hers. It reads 5,833 MiB here, which is her 181 originals. The disk's own count is the measure: the capped run peaked at 78 GB, about what 50 budgets of 1,281 MB and the originals come to. Uncapped it peaked at 132 GB: a copy let go leaves the disk within 10 minutes of real time, which is more than a day of that run's clock.
- **One seed, one size of community.** The trial is bounded, as asked: it isn't repeated at 100 or 250, where the capped runs at 4 MiB showed posts slowing.

No mark changes. The founder's share is missed in both runs, as in every run since holders announce.

### Stage 4.6 accepted (2026-12-18)

The maintainer accepted stage 4.6 on 2026-12-18, with six named exceptions and a list of what is still owed. Every mark stays as it was written. A mark that was missed stays missed, one that was deferred stays deferred, and one that was inconclusive stays inconclusive: acceptance changes none of them. It doesn't waive the corrections approved before it, and it doesn't waive what the public alpha still requires.

**What acceptance rests on.** Ordinary distribution works at every size run, 50 to 1,000 subscribers, with every node's upload capped at 20 Mbit/s and without:

| What a subscriber cares about | [The last run at 1,000](#the-last-run-at-1000-subscribers-2026-12-17), capped |
| --- | --- |
| Do new posts arrive? | 57 of 59 posts from day 3 were held by 95% within 6 hours. The 2 others passed 95% in their first hour and were then let go by subscribers who had just joined. All 39 posts of days 4 and 5 made it |
| Is anything lost? | No. Each of 120 files had 3 reachable subscriber copies at every hour's end, and all 1,385 sampled fetches from outside worked |
| Do records keep up? | Yes. No subscription was behind in any hour |
| Is the load shared? | Yes. The top 1% of subscribers sent 4.3 to 5.4% of the file bytes a day, against 10% allowed |
| Is the network noisy? | No. At most 34 failed asks a subscriber a day, against a bound of 1,100 |
| Can newcomers join in? | 994 of 1,000 had 3 peers within a day, and all 1,000 served a record or a file to someone |
| Does the author's node carry it? | More than the marks allow: 12 to 16% of the file bytes, and her upload grew 5.25 times while the community's grew 2.26 times |

At 50, 100 and 250 subscribers, every new post from day 3 reached 95% within 6 hours in 22 of 23 runs, and no file was lost in any ([the scaling series](#the-scaling-series-50-100-and-250-subscribers-2026-12-15), [two more seeds at 250](#the-authors-help-on-two-more-seeds-at-250-2026-12-16-and-17), [a newcomer's way in](#a-newcomers-way-in-checked-at-250-2026-12-16-and-17)).

**What acceptance doesn't mean:** that the founder's marks are met, or that the fault scenarios of parts 3, 5 and 7 are validated. They aren't.

#### The six named exceptions

Each mark stays as written and stays missed. An exception says why acceptance went ahead anyway.

1. **The founder's two marks (part 1).** As written: at most 10% of the file bytes subscribers receive come from Alice's node from day 3, and her upload on day 5 is at most twice day 1's.
   - *Result:* 11.7 to 16.4% and 5.25 times at 1,000, capped. Missed in every run since holders announce: 11 to 27% at 50 to 250, and in all six of part 8's final cases.
   - *Cause, in part:* 46% of her copies go out in a post's first hour, when her node is its only holder. From day 4, nearly all the rest went to nodes whose own peers held the file but which knew no holder other than her ([the questions on the run](#questions-on-the-last-run-at-1000-from-its-saved-results-2026-12-17)).
   - *Correction:* before the author's node, a node asks a few established peers about a file its owner opened. Its effect is measured in the cleanup's validation at 100 and 250 subscribers, as counted downloads. No new run at 1,000.
   - *Not established:* why her part stops falling between 100 and 250 subscribers.
2. **Two late posts at 1,000 (part 1, new posts reach subscribers).** 57 of 59. Both posts passed 95% within their first hour and stood at 88.8% and 94.8% at the sixth: subscribers who had joined in the hours before let them go while taking in 40 files each at the median. A named storage-turnover exception (the maintainer, 2026-12-17), with no change to what's kept or let go. Under the same mark: one run at 250, capped, held 57 of 68 posts in time. It wasn't traced, and the 7 other runs at 250 on those seeds met the mark.
3. **Six newcomers short of peers at 1,000 (part 1, newcomers find peers).** 994 of 1,000 had 3 peers within 24 hours. After the correction of 2026-12-16, all 250 of 250 did in both runs at 250. A node test shows one way the rules add up to it: the contact's first try fails, and the newcomer has one peer for about 36 hours. Each rule works as written, so it's a limitation of the design and not a defect found. Not established: two of the six were nobody's peer 76 hours on. Such a newcomer still gets every post, through her contact.
4. **Other authors delayed during Alice's outage (part 8).** Capped, the 90th percentile was 30 minutes against 24 allowed. Uncapped the mark is met, with 4 posts taking 30 to 90 minutes ([part 8's final results](#part-8s-final-results-2026-12-17-and-18)).
   - *Cause:* what picked a file to fetch counted any peer as a possible source, while its fetch offered only known holders and the author's node. With Alice away, a node picked files of hers nobody was known to hold, found no source, and picked them again the next round, so other authors' new posts waited for its places. Confirmed in the code and in each hour's counts. Not reproduced failing in a test.
   - *Correction:* a file is picked only when its fetch would have a source. A node test shows the passed-over files leaving their places to a post that has one. No measured run was added, so the mark stays missed capped.
5. **One seed where the marks ask for two.** As written: "A part that misses a mark runs once more on a second seed." The run at 1,000, part 8's final cases, and parts 3, 5 and 7 each ran once. For ordinary distribution only, part 8's world with no fault ran on three seeds at 50 to 250.
6. **An active author's original was lost once (the worlds of parts 3, 5 and 7).** The rule: an active author's original never goes through ordinary turnover. In the run with founders away, one post's file was held by no node at the end, its author's included.
   - *Cause:* a file imported to post wasn't its owner's own until the note was written. Two ways into that gap are reproduced in node tests. Which acted in the runs is read from their files, not proven.
   - *Correction:* a file imported to post is its owner's from the import.

#### Outstanding: not passed, and not exceptions

Recorded apart from the marks met. Each is still owed.

| What | Owed by |
| --- | --- |
| [Parts 3, 5 and 7](#parts-3-5-and-7-founders-gone-subscribers-telling-lies-leaving-and-coming-back-2026-12-16-and-17), the fault scenarios: the introductions with founders gone, turnover's rule as amended, the liars' spread past day 6, a peer sending wrong bytes dropped within one piece, the 2 pulls after leaving, the 39 earlier posts not shown at first. Their validation is outstanding, not passed | A rerun once the harness is corrected. Not scheduled |
| Part 2: 20 communities catching up at once, ordinary work not behind, response times | Before the alpha ([the dispositions](#the-maintainers-dispositions-2026-12-16)) |
| Part 4: 60 posts at once. Part 9: a catalogue of 20,000 files | Deferred, no date. Each mark kept as not shown |
| Part 6: 500 records an hour, more than one other subscriber's table, a first fill's question to a paused node | Not shown by the node tests ([what they show](#parts-2-4-6-and-9-what-the-node-tests-show-2026-12-16)) |
| Keeping the old catalogue with founders gone (part 3's first mark) | Stage 9b, preservation |
| Pulls timing out at 250 and 1,000 subscribers | The simulation host's load is suspected, not verified |
| The route's small cost under an upload cap, about 2 failed asks a subscriber a day | An investigation put off |
| Why most picks at 1,000 found no source with every node online | Not traced. The correction of exception 4 changes those picks, and the cleanup's validation counts them |

#### What follows

- **The corrections approved before acceptance** merge with the cleanup: holders of opened files asked before the author's node, the round's one time limit for those questions, a file picked only when its fetch would have a source, a file imported to post its owner's from the import, a subscription paused for room resuming once room returns, and the tag index made by the migrations.
- **The cleanup** removes the design tried first, the author's help, hosting notifications, the per-file upload limit with a holder's own first spread, the old download route, and the two controls for comparisons. Short waits stay as built ([Doc 43](../43-p12-community-distribution-as-built.md#consolidation-decisions)).
- **One bounded validation closes the cleanup:** worlds at 100 and 250 subscribers on the tagged code and on the code after, and the lab's real nodes. The run at 1,000 isn't repeated unless that validation shows a material regression.
- **Membership, carried into stage 5.6.** In the run at 1,000, 13 of the 997 subscribers besides the founding members held a valid voucher at the end, and one was a member. In [the trial with 32 MiB files](#the-trial-with-32-mib-files-2026-12-18), at 50 subscribers, all 45 besides the 6 founding members were members by the end of both runs. Both go into [stage 5.6](p12-standing.md#whats-reported). Who may become a member doesn't change.

### The cleanup's validation (2026-12-19)

The cleanup and the corrections approved with it are on main. This is the bounded validation that closes them: the same world run once on the code under the tag `archive/pre-consolidation` and once on the code after the last removal, at 100 and at 250 subscribers. The lab's real nodes came after it ([below](#the-labs-real-nodes-2026-12-19)).

**In short: distribution works as it did, at less cost in asking. Membership comes a few hours later, at both sizes, and the cause isn't established.**

The world is part 8's, as is: Alice posts 20 files a day, four other authors 4 a day each, everyone joins during the first day and stays online, 5 days, every node's upload capped at 20 Mbit/s, files of 4 MiB, one seed. Each side ran once, so a difference of a few files or a few minutes between the two is within what one run can vary by; a difference in the same direction at both sizes is worth more.

#### What stayed the same

| | 100: tagged | 100: after | 250: tagged | 250: after |
| --- | --- | --- | --- | --- |
| Other authors' files that reached 95% of subscribers (posted from hour 50) | 46 of 46 | 46 of 46 | 46 of 46 | 46 of 46 |
| Minutes to get there: median / 90th percentile | 12 / 12 | 12 / 12 | 33 / 36 | 36 / 36 |
| From day 3, new posts' files held by 95% within 6 hours | 69 of 69 (met) | 69 of 69 (met) | 69 of 69 (met) | 69 of 69 (met) |
| Newcomers with 3 reachable peers within a day | 100 of 100 | 100 of 100 | 250 of 250 | 250 of 250 |
| Failed asks a subscriber a day, the highest day (mark: 1,100) | 26 | 25 | 55 | 53 |
| Files no subscriber held at the end, of 181 (all whole at their author's node) | 29 | 22 | 25 | 29 |
| Alice's share of file bytes on the last day (mark: 10%, missed in all four) | 15.8% | 15.9% | 19.6% | 18.3% |

The founder's mark stays missed, as accepted. No mark is met on one side and missed on the other.

#### What the corrections did

The three corrections to how files are found change what they were written to change, and nothing else in the table above.

- **Holders of opened files asked before the author's node.** When Kim opens an older file, her node first asks peers it already works with whether they hold it. At 250, the tries to fetch opened files fell from 1,455 to 944 on the last day for the same files delivered (771 and 767); asks for an opened file that a node didn't hold fell from 442 to 333, and those that found a node busy from 165 to 118. Alice's node sent 7% less on that day (7,856 MiB to 7,319). Of the opened files that came, the last bytes of 59% came from one of their authors' nodes (1,556 of 2,642) at 250, and of 76% at 100 (754 of 987). The tagged code didn't count this, so there is no "before" for the share.
- **A file is picked only when its fetch would have a source.** At 250 a day's picks fell from 39,373 to 22,509. On the tagged code about 1,000 pairs of a node and a file were picked ten times or more in a day; after, none was picked more than seven times.
- **Recovery after a failed ask.** The longest a failed file took to come fell from 35.5 hours to 1.2 at 100, and from 5.0 to 2.1 at 250. No file needed a second or third wait after the cleanup; on the tagged code 10 did at 100 and 3 at 250.

Two short waits began in the run at 250 after the cleanup, none in the other three runs.

#### Membership comes later

Membership isn't one of stage 4.6's marks: it is measured here and judged in [stage 5.6](p12-standing.md#whats-reported). Who may become a member didn't change, and neither did the code that credits work: a node credits another for a record or a file it asked for, needed and checked, exactly as before.

| | 100: tagged | 100: after | 250: tagged | 250: after |
| --- | --- | --- | --- | --- |
| Members at the end, of the subscribers besides the founding members | 79 of 95 | 75 of 95 | 123 of 245 | 117 of 245 |
| Hours from joining to membership: median / 90th percentile | 78 / 89 | 84 / 96 | 95 / 105 | 103 / 111 |
| Hour by which 40 were members | 90 | 93 | 102 | 108 |
| Vouchers valid at Alice's node at the end | 1,850 | 1,574 | 1,519 | 760 |
| Pairs where one node credits the other's work on 3 UTC days or more | 2,964 | 2,748 | 5,585 | 4,711 |
| Of those, pairs where the crediting node is a member | 2,650 | 2,376 | 3,252 | 2,496 |

- **What is measured.** The curve of members runs later after the cleanup, at both sizes: by 3 to 7 hours from the fortieth member on, and by more among the first few. Each run ends while membership is still climbing steeply, which is why a few hours show as fewer members and far fewer vouchers at the end.
- **What it points at.** A voucher needs its issuer to have credited the member's work on 3 UTC days. After the cleanup fewer pairs of nodes got that far: 7% fewer at 100 and 16% fewer at 250. As many files moved, so the work was done; fewer pairs of nodes worked together on three separate days.
- **What isn't established.** Which change does that. Three of them change which node a file is asked from: hosting notifications are gone (on the tagged code a busy author's node named other holders, and a failed fetch had been offered two sources or more 190 to 320 times a day at 250, against under 90 after); holders of opened files are asked first; and a file is no longer picked many times over. The saved results don't tell these apart. With one run on each side, the first few members also arrive by chance, which moves the whole curve.

#### The maintainer's reading (2026-12-19)

- **Accepted.** The validation and this record are accepted. No further measured run is asked for now.
- **Membership is carried into [stage 5.6](p12-standing.md#whats-reported) as a measured finding.** Who may become a member, how work is credited and how standing is read don't change because of it.
- **Its cause stays open.** Which of the three changes above moves membership isn't established, and each side ran once, on one seed. Both are recorded with the finding, as limitations.
- **The founder's mark stays outstanding,** its targets as written. The cleanup made distribution cheaper; it didn't solve how an author's upload grows with the community.
- **Recovery's question** is one round's question about at most 8 files, the newest first: an author posting many files no one holds yet can fill it, and an older file then waits for later rounds. This is how it's built, not a change; it's recorded as a known limitation.
- **The lab's real nodes next,** each backed up and its backup checked before it's updated, because the cleanup's migrations drop tables. Then stage 4.7 and stage 5.6, as planned.
- The run at 1,000 isn't repeated: no delivery, newcomer or cost mark is worse after the cleanup.

#### The lab's real nodes (2026-12-19)

Four test nodes on a home network were updated to the code after the cleanup, and the node data a single-board computer kept from the cleanup's hardware measurement was taken through the same check. The four ran builds of late November, so the update crossed every migration since then, 52 to 94, not only the cleanup's six; the single-board computer's data was at 82.

**In short: every node kept everything it held, under the same identity, and works on the new code. No node holds a community yet, so community subscriptions and standing aren't tested here.**

How each was done, as the maintainer asked: a backup first, checked, then a check that the backup restores and that the migrations keep what it held, then the update.

- **The backup.** The node stopped, its whole home copied: database, keys, configuration, media and Tor's keys, with the binary it ran. Every file of the copy checked against the original by its hash, and the database's integrity and foreign keys checked.
- **Two starts from the backup, with no network at all** (a copy started online would answer as the real node, and could take its replies): one on the old binary, to show the backup restores; one on the new, to run the migrations. The two were asked the same questions: who the node is, who it follows and who follows it, its paired phones, its feed and its own posts with their media, vouchers, trust, replies sent, activity, peers' measurements. Then each database was read once more.
- **The update,** and the same questions to the live node.

| | Test nodes A, B, C and Jimmy | The single-board computer's data |
| --- | --- | --- |
| Files in the backup, all identical by hash | 81 to 97 a node, 197 to 529 MB | 206, 204 MB |
| Database before → after | version 51 → 94, integrity and foreign keys sound | version 82 → 94, sound |
| Answers, old binary against new, from the same backup | the same on every node | the same |
| Rows of the old tables | every row kept | every row kept; the 8 tables of the removed designs were empty and went |
| Time to start, migrations included | 0.4 to 2.9 s | 1.1 s |
| After the update | no problems; each syncs with everyone it follows; media read back by their hashes | not installed as a running node |

- **Identities and content:** each node kept its identity, its node key, its own posts and their media, the posts of those it follows (41 to 163 a node), its follows and its paired phones.
- **Standing before communities:** vouchers, trusted followers and peers' measurements came through unchanged. Community subscriptions and community standing aren't on any real node, since the release can't found a community yet; the migrations' test on populated databases from the tag covers them ([the cleanup as measured](../43-p12-community-distribution-as-built.md#consolidation-decisions)).
- **Followers forgotten on restart.** Three of the nodes counted fewer followers once online again: 9 → 6, 2 → 1 and 3 → 0. A node forgets a follower it hasn't heard from in 30 days, checked when it starts (as built since October). These seven had been silent since mid-November, and these nodes hadn't restarted since then. The migrations didn't do it: started from the backups with no network, the new binary counted them all. A follower that comes back is taken again at its next sync.
- **The backups stay** on each node, with the old binary, so going back is a copy.


### Newcomer-assisted distribution: what the saved results say (2026-12-20)

The maintainer asked for a proposed newcomer-assisted distribution mechanism to be recorded beside two open findings: the author's upload (the founder's mark) and newcomers short of peers. They also asked how established nodes could give newcomers three things: early chances to get new posts and pass them on, several useful peers, and standing earned by legitimate work. The aim is to turn rising demand into rising capacity, with nothing more asked of the author's node. The proposal is in [Doc 43](../43-p12-community-distribution-as-built.md#proposed-newcomer-assisted-distribution-2026-12-20-not-decided). This section covers what the runs already made say about it. No new run was made.

**In short:**
- Newcomers already get nearly everything they catch up on from established nodes, not from Alice's.
- What grows with the community is the share of holders' announcements that are dropped because the node told doesn't count the teller as its peer: a third at 100 subscribers, seven in ten at 250.
- Over the same step, the share of subscribers that fetched each of Alice's posts from her in its first hour rose from 28–29% to 34–35%.

**What was read:** each run's saved counts, which nothing changes:
- the whole files subscribers fetched each day, by who sent them and what the fetcher knew;
- every node's announcement counters, hour by hour;
- the peer tables.

**The runs:**
- [the cleanup's validation](#the-cleanups-validation-2026-12-19) at 100 and 250 subscribers, on both builds, where everyone joins on the first day;
- [the last run at 1,000](#the-last-run-at-1000-subscribers-2026-12-17), where 100, 200 and 700 subscribers joined on days 0, 1 and 2.

#### Newcomers catch up from established nodes

At 1,000, the whole files fetched by subscribers in their first day:

| Day | Subscribers who joined | Files they fetched | From Alice's node |
| --- | --- | --- | --- |
| 0 | 100 | 1,972 | 406 (20.6%) |
| 1 | 200 | 8,737 | 571 (6.5%) |
| 2 | 700 | 38,257 | 3,582 (9.4%) |
| 3 | none (the day before's still in their first day) | 15,011 | 1,094 (7.3%) |

On day 0 the community was its first 100 subscribers, and Alice's node was the first holder of everything. From day 1, established holders sent more than 90% of what newcomers caught up on: recovery's question and the holders' announcements found them. So newcomers aren't what makes Alice's part too large.

#### Alice's part: a post's first hour, growing from 100 to 250

In the cleanup's validation, days 2 to 4, when nobody joined:

| | 100: tagged | 100: after | 250: tagged | 250: after |
| --- | --- | --- | --- | --- |
| Whole files Alice's node sent | 2,068 | 2,068 | 6,054 | 5,637 |
| Of them, to a fetcher none of whose peers held the file at the hour's start | 1,683 | 1,733 | 5,235 | 5,092 |
| Fetched that way, a post of hers: subscribers | 28 (28%) | 29 (29%) | 87 (35%) | 85 (34%) |

Posts go up as their hour starts, so a fetch with no holder among the fetcher's peers at the hour's start is, in practice, one in the post's first hour. Alice posts 20 files a day.

At 1,000, on days 4 and 5, when no one joined, it was 88 to 90 subscribers a post, about 9%. That run was on an earlier build, and its subscribers joined over three days, so it doesn't sit on the same line as the four runs above.

#### Announcements dropped more as the community grows

A holder tells up to 8 of its reachable peers. A node takes an announcement only from a node it counts as its own reachable peer: one it pulled a checked record from in the last 14 days. A pull doesn't say who made it, so the node pulled from can't count the puller back.

So two nodes count each other only in two cases:
- each pulled from the other;
- one introduced itself to the other, from its community media endpoint, and the other then pulled from it.

| | 100: tagged | 100: after | 250: tagged | 250: after | 1,000 |
| --- | --- | --- | --- | --- | --- |
| Announcement messages received, whole run | 132,923 | 132,374 | 321,600 | 320,965 | 691,329 |
| Dropped as from a node the receiver doesn't count as a peer | 44,479 (33%) | 44,142 (33%) | 223,944 (70%) | 224,102 (70%) | 446,422 (65%) |
| Reachable peers a node, at the end | 58.5 | 58.1 | 46.7 | 48.5 | 50.7 |

A node keeps at most 64 reachable peers a community. In a community much larger than that, a node a holder tells is less and less often one that counts the holder. Each announcement dropped is a holder a fetcher didn't hear of, and in a post's first hour, a fetcher that heard of no holder fetches from the author's node.

**What isn't established:**
- **The cause of Alice's growing part.** That the dropped announcements are why her part grew from 100 to 250 is [an investigation put off](../43-p12-community-distribution-as-built.md#investigations-put-off). The two move together in these runs, and the rules say how one leads to the other, but no run separates them.
- **Why 1,000 dropped fewer.** At 1,000, fewer were dropped than at 250. Its subscribers joined over three days, and many pairs met by introductions; why it dropped fewer isn't traced.

#### Standing

Credit is unchanged: a node records work only for a record or a file it asked for, lacked and checked.

- **At 1,000:** 817 of the 997 subscribers besides the founding members were credited by some other node on 3 UTC days or more, so newcomers do legitimate work. Most joined on day 2, which leaves too few days in the run to say much about the credit members' nodes gave them.
- **In the cleanup's validation:** fewer pairs of nodes worked together on 3 UTC days after the cleanup ([Membership comes later](#membership-comes-later)). Telling the same listening peers day after day might add such pairs. Only a run can show whether it does.

No code, mark or pinned binary changes with this.

### Newcomer-assisted distribution: step 1, before and after (2026-12-21)

The maintainer had step 1 of [newcomer-assisted distribution](../43-p12-community-distribution-as-built.md#proposed-newcomer-assisted-distribution-2026-12-20-not-decided) built apart from stage 5.6's series and compared before and after. With step 1, when Bob's node comes to hold a new post's file, it first tells the peers that have shown they count it as their peer, and keeps 2 of its 8 places at random. It is in draft PR #590, not merged. The comparison was to determine whether dropped announcements cause the author's upload problem, by [a reading fixed before it ran](../43-p12-community-distribution-as-built.md#proposed-newcomer-assisted-distribution-2026-12-20-not-decided).

**In short:**
- **The question isn't answered.** Step 1 barely cut the announcements dropped: from 70% to 65% of those received at 250 subscribers, and from 34% to 30% at 100. By the reading fixed beforehand, a fall that small doesn't show whether dropped announcements cause Alice's part.
- **Alice's part eased a little at 250,** from 84 to 79 copies in a post's first hour. At 100 it went from 30 to 27, within what earlier runs of this world differed by.
- **Why step 1 did so little:** what it learns goes stale. A node at 250 replaces its whole list of peers about twice a day, while step 1 trusts a sign for two days.
- **Nothing measured got clearly worse.**

**How it ran.** Two builds of the simulator: main at 2fe4746 (before), and the same with step 1 at 32c90ad (after). The world is the cleanup's validation's: seed 7, 5 days, files of 4 MiB, every node's upload capped at 20 Mbit/s, everyone joining on day 0, nobody away. At each size both builds ran at once, on 4 cores each: 250 subscribers from 23:43 CST on 2026-12-20, then 100, ending at 08:24. Every process exited normally, and the kernel logged no crash. It is one run a side.

| | 250: before | 250: after | 100: before | 100: after |
| --- | --- | --- | --- | --- |
| **Announcements** | | | | |
| Dropped, whole run, of those received | 223,354 (69.5%) | 206,364 (64.8%) | 45,581 (34.5%) | 40,165 (30.4%) |
| Dropped on days 2 / 3 / 4 | 72% / 72% / 72% | 69% / 69% / 70% | 34% / 34% / 34% | 31% / 32% / 34% |
| **Alice's upload** | | | | |
| Copies in a post's first hour, posts from day 2 (mean) | 83.6 | 78.7 | 29.9 | 27.3 |
| Her share of file bytes sent, days 2 / 3 / 4 | 19.0% / 18.7% / 18.7% | 18.2% / 17.7% / 17.9% | 18.1% / 17.5% / 16.9% | 16.4% / 16.4% / 15.7% |
| **Spread** | | | | |
| Alice's posts from day 2: minutes to half / to 95% (median) | 12 / 36 | 12 / 33 | 9 / 12 | 9 / 12 |
| New posts' files at 95% within 6 hours, from day 3 | 69 of 69 | 69 of 69 | 69 of 69 | 69 of 69 |
| **Upload among subscribers who aren't authors, day 4** | | | | |
| Gini (0: all equal) | 0.48 | 0.43 | 0.32 | 0.28 |
| Sent by the busiest tenth | 25.6% | 23.1% | 17.5% | 16.1% |
| **Newcomers** | | | | |
| With 3 peers within a day | 250 of 250 | 250 of 250 | 100 of 100 | 100 of 100 |
| Hours to get them: median / most | 2 / 6 | 2 / 19 | 2 / 17 | 2 / 5 |
| Members at the end, besides the founding members | 127 of 245 | 118 of 245 | 72 of 95 | 79 of 95 |
| **Cost, day 4, a subscriber** | | | | |
| Failed asks / sources asked | 52 / 92 | 49 / 89 | 22 / 61 | 23 / 62 |
| Community connections | 1,978 | 1,969 | 1,958 | 1,967 |

**How the figures read:**
- **The fall in drops is real, but small, and mostly early.** Three runs of this world at 250 before step 1 dropped 223,354 to 224,102, so a fall of 17,000 isn't chance. By days 2 to 4 it was 2 to 4 points.
- **Upload was shared a little more evenly** among subscribers, on each of days 2 to 4 at both sizes.
- **Membership moved both ways:** 9 fewer members at 250, 7 more at 100. So did the slowest newcomer's wait, and the bytes of records sent on days 2 to 4: 3,132 to 2,758 MiB at 250, 1,264 to 1,822 at 100. None of them shows an effect.

#### Why the signs go stale

Bob's node takes three things as a sign that Kim's node counts it as a peer: an announcement from her, an introduction from her, or her answer to its ask for referrals. Each is true when it's given. Step 1 then trusts it for two days.

- **Many places given by a sign were wasted.** On day 2 at 250, holders gave 41,257 places to peers with a sign, but nodes took only 22,717 announcement messages from anyone. A message rarely names more than one file, so close to half of those places, or more, went to nodes that no longer counted the teller.
- **Lists of peers turn over fast.** Kim's node keeps at most 64 reachable peers a community, and past that lets go of the one whose checked answer is oldest. In a run of 5 days nothing else removes one, since the other limit is 14 days without an answer.

| Day 4 | 250: before | 250: after | 100: before | 100: after |
| --- | --- | --- | --- | --- |
| Peers on a node's list at the day's end (mean) | 48 | 49 | 56 | 58 |
| Peers let go from it that day (mean) | 122 | 98 | 57 | 78 |

Peers let go are worked out from the peers newly tried and found to serve, less the growth of the lists. The reports count both.

**What isn't established:**
- **Whether dropped announcements cause Alice's part.** A test would need a change that cuts the drops far more than this one did.
- **Why lists turn over this fast,** and whether that serves anyone: looked into next, [below](#peer-turnover-what-the-saved-results-say-2026-12-21).
- **Why 1,000 subscribers dropped fewer than 250** ([above](#announcements-dropped-more-as-the-community-grows)). These runs don't bear on it.

**The maintainer's decision (2026-12-21):** #590 stays open as a draft, not merged. The turnover of peers is investigated from the results already saved, before the announcements are changed any further. No further distribution simulation is started, and stage 5.6's binary stays as it is. No mark changes with this, and nothing on main.

### Peer turnover: what the saved results say (2026-12-21)

The maintainer asked why nodes replace their peers so fast, and whether keeping proven, reliable peers beside random discovery would improve three things: distribution, newcomers' participation, and the author's upload. This is read from the code and from runs already saved. No new run was made, and nothing was changed.

**In short:**
- **A full list pushes out peers that work.** Whoever has gone longest without delivering something new goes first, however reliably it answers. A full list lasts about 7 to 9 hours at 250 subscribers.
- **The larger harm is to newcomers.** At 250, about four nodes in ten end up on almost nobody's list, and nothing brings them back. In the eight runs at 100 and 250 that recorded membership, 3 of 505 such nodes became members, and 787 of the 895 others.
- **Keeping proven peers would help, but not alone.** By itself it could shut the unlisted nodes out for good. It needs a way back in beside it.
- **It would ease Alice's upload, not solve it.** The best estimate at 250 is a fall from about 20% of files to 12 to 15%, still over the mark's 10%.

**What was read:** the saved counts of 24 runs at 50, 100 and 250 subscribers (seeds 7, 11, 13 and 108) and the last run at 1,000 (seed 101), over each run's last two days unless a row says otherwise.

#### Why lists turn over

Kim's node keeps at most 64 reachable peers a community. Four rules, each sensible alone, add up:

1. **It keeps trying new nodes when its list is full.** One of each round's 3 places goes to a node it has only heard of. Only the limit of 256 tries a day slows this, and at 250 some nodes reach it.
2. **Any node that answers is let in.** It only has to send the community's founding record, which Kim's node already holds.
3. **A peer that answers with nothing new isn't renewed.** Bob's place is renewed when he sends a record Kim's node lacked, or by one check a day. If he answers every time but Kim is up to date, he still grows older. A stranger let in by rule 2 counts as the newest.
4. **The record of who did useful work isn't looked at.** Kim's node keeps that record, for its working partners, but not when it chooses whom to let go.

So a full list works as a queue. And it hardly discovers anyone: a full list at 250 takes in up to about 160 to 225 names a day, from a community of 249 others, so nearly all are nodes it had and let go.

| | 50 | 100 | 250 | 1,000 |
| --- | --- | --- | --- | --- |
| Peers on a list (mean) | 47 to 50 | 56 to 59 | 46 to 50 | 49 |
| Peers taken in, a node a day (mean) | 0 to 2 | 51 to 79 | 94 to 122 | 64 |
| Asks for referrals answered empty | 0 to 10% | 35 to 38% | 64 to 66% | 67% |
| Announcements dropped | 0 to 6% | 33 to 35% | 70 to 73% | 67% |

The last two rows are the same fact seen from both sides. Bob refers others only to a node on his list, and takes announcements only from one. At 50 the list never fills, nobody is pushed out, and nearly everyone counts everyone.

#### Newcomers: let in, pushed out, and no way back

The harness reads how many subscribers have each node on their list at a run's end.

| | 50 | 100 | 250 | 1,000 |
| --- | --- | --- | --- | --- |
| Nodes on 5 lists or fewer | 0 to 4% | 14 to 21% | 23 to 48% | 35% |
| Members, of the nodes on 5 lists or fewer | – | 2 of 70 | 1 of 435 | – |
| Members, of the rest | – | 303 of 330 | 484 of 565 | – |

- **They got in at first.** Each had about 3 introductions taken, and 95 to 100% had an ask for referrals answered in their first day, which only a node that counts them does.
- **Then the queue pushed them out.** They had joined later than the others: at 250, about 15 hours into the first day on average, against 9.
- **Nothing brings them back.** A node introduces itself only until it has 4 peers of its own, whoever counts it. In six of the eight capped runs at 250, at most 2 introductions were taken after the second day. Nobody refers a node that is on nobody's list.
- **They can hardly work.** Others fetch from their own peers, so an unlisted node is rarely asked for a file. In the four runs at 250 that recorded membership, these nodes were 44% of the subscribers who aren't authors, and sent 16% of those subscribers' files on the last day. Without that work there is no credit, and so no voucher.
- **The mark on newcomers' peers doesn't see it.** It asks whether a newcomer has 3 peers within a day, and they all did. It doesn't ask whether anyone has the newcomer.
- **A hint that a way back helps.** The capped run of seed 11 had the fewest unlisted nodes at 250, 23% against 37 to 48%. It is also the one where many nodes fell short of peers and introduced themselves again, 284 times on its last two days. It is one run, and why they fell short isn't traced.

#### Alice's upload

| | 50 | 100 | 250 | 1,000 |
| --- | --- | --- | --- | --- |
| Subscribers fetching a post from her in its first hour, capped | 24 to 26% | 19 to 30% | 32 to 35% | 9% |
| The same, uncapped | 49 to 50% | 39 to 43% | 47 to 48% | – |
| Files from her, of those fetched by nodes with under 30 peers | – | 42 to 53% | 36 to 45% | 18% |
| Files from her, of those fetched by nodes with 30 or more | 17% (capped), 29% (uncapped) | 7 to 23% | 12 to 21% | 16% |

- **Dropped announcements don't look like the main cause.** At 50 subscribers next to none are dropped, and a quarter of the subscribers still fetch each post from her in its first hour, or half when nothing caps uploads. At 250, where seven in ten are dropped, it is a third, or just under half. This bears on the question step 1 left open: drops may add to her part, but much of it is there without them. The sizes aren't a clean comparison, though: her node announces a post to up to 64 peers, so at 50 it tells everyone itself.
- **Badly connected nodes lean on her.** At 250, about half of her copies go to nodes with under 30 peers. If every node fetched as the well-connected ones do, her part would fall from 18 to 21% of files to 12 to 15% with uploads capped.
- **That is a best case.** It compares nodes that differ in other ways too. At 50, where every node is well connected, her part is 17%. At 1,000 the two groups hardly differ, so little would be gained there.

#### Would keeping proven peers help?

This part is a judgement from the rules and the counts above. Nothing here was measured with such a rule.

| | Keeping proven peers alone | With a way back in |
| --- | --- | --- |
| **Distribution** | More announcements heard, since pairs that count each other last. Posts already reach 95% in about half an hour, so little speed to gain | The same |
| **Newcomers** | Likely worse: fewer places open to a node that isn't proven yet | Likely much better: they are listed again, and stay long enough to work |
| **Standing** | More pairs that work together on 3 days, which a voucher needs. At 250, 25 to 30% of crediting pairs get that far; at 100, 39 to 41% | The same, for more nodes |
| **Alice's upload** | Little: the nodes that lean on her stay unlisted | Some: 12 to 15% at 250, at best |

**Harm and attacker effort.** Today Mallory, with many nodes that serve real records, can fill Kim's list within a day, as reliable peers give way to each new name. It takes many nodes, each doing a little honest serving. She can't forge a record, but she can delay what Kim hears. Kept peers make that slower. What they add is that a node which served well keeps its place until it stops answering.

#### Proposed, for the maintainer to decide

Two changes, together, and no change to announcements:

1. **Keep peers that work, and rotate the rest.**
   - A completed answer renews a peer's place, new records or not.
   - Most of the 64 places are kept for peers that have delivered something the node lacked. A smaller part, say 16, stays open for discovery, and only those rotate.
   - A kept peer goes when it stops answering or sends bad data, and a few kept places still change hands each day, so a long-standing community doesn't close to newcomers.
2. **A way back in.** A node whose asks for referrals all come back empty for a day introduces itself again, within today's limits. The message exists already, and so does the sign: an empty answer. This is close to step 2 of [newcomer-assisted distribution](../43-p12-community-distribution-as-built.md#proposed-newcomer-assisted-distribution-2026-12-20-not-decided), which was deferred until step 1 was understood.

**Why together.** With only the second, a node let back in would be pushed out again within hours. With only the first, the unlisted nodes would stay out.

**How it would be checked,** once authorized: node tests of each rule first, which need no simulation, then one comparison at 100 and 250. What it must show is fewer nodes on 5 lists or fewer, with no mark worse. The numbers above, 16 and a few a day, are starting points and not findings.

**The maintainer's decision (2026-12-21):** prepare both together, as a proposed amendment. It is [in ADR 0047](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-21-peers-that-work-are-kept-and-an-overlooked-node-gets-back-in), with the validation that would tell the two apart. **Approved as a design the same day,** with three clarifications. It isn't in force: stage 5.6's remaining validation comes first, the comparison needs the maintainer's separate authorization, and no code merges before measured results support it.

#### What this doesn't establish

- **That being unlisted is what stops membership.** The rules say how one leads to the other, and the gap is wide, but no run separates them.
- **How lists look at other times.** Who is on whose list was saved only at each run's end.
- **How it goes in other communities.** In the runs at 100 and 250 everyone joins on the first day, and nobody is away.
- **Anything about stage 5.6.** Its worlds' communities have about 20 nodes, so their lists never fill and this doesn't arise. Its results stand, but they don't show how membership goes in a larger community.

### Contacts and anchors: the small world, before and after (2026-12-23)

[ADR 0047's amendment of 2026-12-22](../decisions/0047-community-subscriptions-and-hosting.md#validation-and-what-it-would-cost) asked for one small world before its parts 4 and 5 merge. With them a node keeps its owner's contacts. When it's short of peers it tries those and the nodes it worked with before, its *anchors*, and it tells its owner when it has nobody to pull from, or only one. The maintainer authorized one run on each build, and accepted both parts for the prototype on the results ([the acceptance](../decisions/0047-community-subscriptions-and-hosting.md#parts-4-and-5-accepted-for-the-prototype-2026-12-23)).

**In short:**
- **With parts 4 and 5 every case met what it was held to. Without them five missed:** four owners with no other way in were told nothing, and Quinn's node never got past one peer.
- **No node with 4 usable peers took an anchor.** One try was still to come when its node reached 4.
- **An isolated contact still receives no posts.** Three ended that way, each on 18 lists. It's [recorded for the peer-retention work](../43-p12-community-distribution-as-built.md#an-isolated-contact-receives-no-posts-2026-12-23-for-the-peer-retention-work).

**How it ran.** Two builds of the simulator with the same harness: main at d03eb54 (before) and [#609](https://github.com/Jayotis/open-social-p2p/pull/609) at af0ceca (after). 30 nodes for 10 days of test clock, seed 609, a round every 3 minutes, both builds at once on cores of their own. Every node stays online once it has started, and a member who goes does so by unsubscribing. A usable peer is one that is reachable, carries the community and answered the last pull made of it, read the same way on both builds. "Other peers" are usable ones besides the first contact.

| Who | Their way in | Held to | Before | After |
| --- | --- | --- | --- | --- |
| **Tom** | One contact, which doesn't carry the community | Told within 3 hours | At once, by the check when subscribing | The same |
| **Tina** | The same contact, and a member's node | 3 other peers within 24 hours | 1.75 hours | 1.75 hours |
| **Uma and Ivan** | Only each other | Told within 3 hours | **Missed:** told nothing | Uma after 2.1 hours, Ivan after 3 minutes |
| **Vera** | A contact with no peers, and a member's node given 3 hours later | 3 other peers within 24 hours of that | 1.7 hours | 1.2 hours |
| **Kim and Lee** | Only each other | Told within 3 hours | **Missed:** told nothing | Kim after 2.1 hours, Lee after 3 minutes |
| **Leo** | A pair with Kay's, and a member's node given on the fifth day | 3 other peers within 24 hours of that | 1.35 hours | 1.25 hours |
| **Kay** | What Leo's node tells hers | 3 other peers within 48 hours of Leo's node reaching the member's | 1.3 hours | 1.25 hours |
| **Quinn** | Back after 3 days, through a node with no peers | 3 other peers within 24 hours | **Missed:** none in the 108 hours left | 2.2 hours, through 2 nodes hers had worked with |
| **Rosa** | The same, and a member's node | 3 other peers within 24 hours | 0.2 hours | 0.2 hours |

Before, Quinn's node got none of the 36 posts written after her return. After, it holds all 81 of the run.

| What else was read | Before | After |
| --- | --- | --- |
| Anchors taken | It keeps none | 2, both by Quinn's node, with 1 usable peer |
| Taken by a node with 4 usable peers | – | None |
| Outstanding tries, made once the node had 4 | – | 1, with 13 usable peers |
| Most rechecks by one node of a member who left, of the 3 allowed | 2 | 2 |
| Founding record credited once, to the contact that served it | 21 of 21 nodes | 21 of 21 nodes |
| Asks for the founding record in all, none of the others credited | 2,252 | 2,357 |
| Fewest usable peers of a member who stays, after the first day | 5 | 5 |

- **The third recheck isn't in it.** It falls between hours 247 and 283, and the run ends at hour 240.
- **Leo's time is shorter in the harness's own report,** because that counts Kay's node among his three. The figures here leave hers out. They and the credits were worked out again from each node's saved lists and logs, apart from the harness's report.

**The isolated contacts,** reported and not judged:

| | Lists it's on at the end | Introductions that reached it | Posts it holds, of those written while it was there |
| --- | --- | --- | --- |
| **Iris's node,** Vera's first contact | 17 before, 18 after | None | 0 of 69 |
| **Igor's,** Rosa's | 17 before, 18 after | None | 0 of 36 |
| **Ida's,** Quinn's | 1 before, 18 after | Quinn's before, none after | 0 of 36 |

**What it doesn't show:**
- **How much varies by chance.** It's one seed and one run a side. Two runs of a seed differ in detail.
- **The pair's return that nobody announces.** Nodes stay online, so [its 27 and 51 hours](../43-p12-community-distribution-as-built.md#a-pair-that-knows-only-each-other-an-accepted-limitation) aren't measured again.

**Kept:** both saved runs, with every node's database and logs. The harness is on two branches that aren't merged: `experiment/small-world-parts-4-5` on main, and `experiment/small-world-parts-4-5-on-609`.

### The asker rule: the small world, off and on (2026-12-24)

[ADR 0047's amendment of 2026-12-23](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-23-a-node-asked-for-names-may-take-the-asker-as-a-lead-and-what-the-comparison-must-also-count) asked for the small world above once more, with one more rule off and on. With the rule, a node that is short of leads takes a node that asks it for names as one: somebody to try, with no trust, standing, credit or lasting place that an ordinary lead doesn't have. It's meant for [the isolated contact](../43-p12-community-distribution-as-built.md#an-isolated-contact-receives-no-posts-2026-12-23-for-the-peer-retention-work), a node others list that knows nobody itself. The maintainer accepted the harness's four readings, authorized one run a side, and [accepted the rule for the prototype](../decisions/0047-community-subscriptions-and-hosting.md#the-asker-rule-accepted-for-the-prototype-2026-12-24) on what follows, all on 2026-12-24. How it works today is in [Doc 43](../43-p12-community-distribution-as-built.md#a-node-short-of-leads).

**In short:**
- **With the rule on, every mark is met.** Iris's, Igor's and Ida's nodes each found a peer, ended with 20, and hold every post written since another node first listed them.
- **With it off, the same three got nothing,** as on 2026-12-23: no usable peer and no post, each on 18 other nodes' lists.
- **It took 4 askers in 10 days to do it,** all at those three nodes, and none at a node with 4 usable peers.

**How it ran.** One build of the simulator, [#616](https://github.com/Jayotis/open-social-p2p/pull/616) at 5ff6c0f, with the rule set by the run at every node. 30 nodes for 10 days of test clock, seed 609, a round every 3 minutes, both sides at once on cores of their own. The plan and the cases are those of 2026-12-23. One thing is added: on day 8 each of the three nodes publishes a text note.

**How the marks are read,** as the maintainer accepted:
1. A node is **on another's list** when that one holds it as a usable peer, not as a lead it never reached.
2. **A member's node,** for a note, is a founding member's whose owner was subscribed when the note went out: 14 here.
3. **Posts written after** are the members' own, not the other two notes.
4. **A stranger** is an introduction or an asker, counted by UTC day.

**The three nodes:**

| | Held to | Rule off | Rule on |
| --- | --- | --- | --- |
| **Iris's node,** listed from hour 33 | A usable peer within 24 hours of being listed | **Missed:** none in the 207 hours left | 3.2 hours |
| | 90% of the posts written after that | **Missed:** 0 of 69 | 69 of 69 |
| | Its note at every member's node within 6 hours | 14 of 14 | 14 of 14 |
| **Igor's node,** listed from hour 132 | A usable peer within 24 hours | **Missed:** none in the 108 hours left | 3 minutes |
| | 90% of the posts | **Missed:** 0 of 36 | 36 of 36 |
| | Its note within 6 hours | 14 of 14 | 14 of 14 |
| **Ida's node,** listed from hour 132 | A usable peer within 24 hours | **Missed:** none in the 108 hours left | 3 minutes |
| | 90% of the posts | **Missed:** 0 of 36 | 36 of 36 |
| | Its note within 6 hours | 14 of 14 | 14 of 14 |

**The whole community:**

| | Held to | Rule off | Rule on |
| --- | --- | --- | --- |
| Askers taken by a node with 4 usable peers | None | None: no asker was taken | None: 4 were taken, by nodes with 0, 0, 0 and 1 |
| Strangers one node took in a day, introductions and askers together | At most 8 | 5 | 5 |
| The cases of 2026-12-23 that end as they did | All 14 | 14 | 14 |

With the rule on, the three also hold every post written before they were listed: 12 at Iris's node, 45 at each of the others.

**Why Iris's node waited 3.2 hours.** Until hour 36 only Vera's node listed it. Vera's found nothing new to pull there and so never asked it for names: a node asks after a pull that brought something. At hour 36 Vera added Bob's node. Bob's asked Iris's for names 9 minutes later, and 3 minutes after that Iris's node had its first peer and every post there was. So the rule helps from the moment somebody asks, and not before.

**What it doesn't show:**
- **The notes don't tell the two sides apart.** 18 nodes already pulled from each of the three, so a note went out with the rule off as well.
- **Two nodes that know only each other.** Uma's and Ivan's stay a pair with the rule on, and so do Kim's and Lee's: nobody else asks them for names. Their owners are told, as before.
- **A larger community.** This is 30 nodes. The comparison planned at 250 doesn't have the rule in it.
- **How much varies by chance.** It's one seed and one run a side. Without the rule the three nodes ended the same way in all three runs so far.

**Checked apart from the harness's report.** Every figure above was worked out again from the nodes' own databases, logs and lists. The two agree on every mark, on both sides.

**Kept:** both runs, with every node's database and log, and a second copy on another drive. The harness is on the branch `asker-small-world`, which isn't merged.

### Today's rules at 250 for eight days: variant A (2026-12-25)

[The comparison of 2026-12-21](../decisions/0047-community-subscriptions-and-hosting.md#validation) sets changes to a node's list of peers beside today's rules. **A** is today's rules. **B** keeps peers that work, **C** lets an overlooked node introduce itself again, and **D** does both. The maintainer authorized A alone on 2026-12-24. On its results D alone was authorized, on 2026-12-25, and it has [a section of its own](#kept-peers-and-a-way-back-in-at-250-for-eight-days-variant-d-2026-12-26). So nothing is judged here. A gives the figures the others are held against, and shows how today's rules do where a mark is a fixed number.

**In short:**
- **What the authors post reaches everyone, and fast.** Each of their 289 posts reached every subscriber. The text took 6 minutes to reach 95% of them, and the file 33 (medians).
- **What anyone else posts often reaches nobody.** 50 subscribers who aren't authors each wrote one note, and 28 of the notes reached everyone. Of the other 22, 14 reached nobody at all, 7 reached one or two nodes, and one stopped at 68.
- **The lists decide who is heard.** A post travels only to nodes that have its author's node on their list. The 22 were on 0 to 2 lists, and the 28 on 7 or more.
- **Fewer are heard each day, and those who drop out stay out.** At the end of the fifth day 160 of the 250 could be heard, and at the end of the eighth 140. Eleven members were among those who no longer could.
- **The test that C and D rely on would find these nodes.** Read on A's own lists, it picks out every node that isn't heard at the last three days' ends, and 5 to 7 that are.

**How it ran.** One build of the simulator, [#615](https://github.com/Jayotis/open-social-p2p/pull/615) at f509aff: main at c154748 (2026-12-23) with both parts in it, and both switched off at all 251 nodes, as each told the harness. It doesn't have [the asker rule](#the-asker-rule-the-small-world-off-and-on-2026-12-24), which is in force since 2026-12-24 and in none of the four variants. Seed 7, 250 subscribers and 8 days of test clock, with files of 4 MiB, uploads capped at 20 Mbit/s, and every node online from the time it joins. 225 subscribers join on day 0, and 25 join late, during day 3. 50 of day 0's are on slow lines: 5 Mbit/s, with 150 ms more delay each way. The notes are text. Each late joiner writes one 48 hours after joining, and 25 subscribers of day 0 each write one at hour 144. The maintainer accepted the harness's six readings, in #615, on 2026-12-24.

**The figures:**

| | A | B, C and D are held to | Two saved runs of 5 days |
| --- | --- | --- | --- |
| **Peers taken in from outside,** a node a day | 132 | At most 20 | 117 and 122 |
| **Subscribers on 5 lists or fewer** at the end | 94 of 250 (38%) | At most 10% | 41 and 42% |
| **Late joiners on more than 5 lists** after 48 hours | 11 of 25 | 22 of 25 | – |
| **Newcomers with 3 peers** within a day | 250 of 250 | All | All |
| **Members at hour 120,** of day 0's | 110 of 220 (50%) | 15 points above A | 48 and 52% |
| **Credited days not allowed** | None of 73,719 | None | – |
| **Alice's share of file bytes,** last day | 23.7% | No higher than A's | 18 to 19% |
| **Minutes for a post's file to reach 95%:** median, 90th percentile | 33, 36 | At most 6 more than A | Medians 36 and 36, 90th percentiles 36 and 39 |
| **Connections,** a subscriber a day | 1,974 | At most 5% over A | 1,930 to 1,980 |
| **Failed asks,** a subscriber a day | 41 | At most 5% over A | 52 to 53 |
| **File bytes sent by the busiest tenth,** authors apart | 24.7% | At most 2 points above A | 23 to 26% |
| **Days' ends with nobody to pull from** | None | No more than in A | – |
| **Subscribers holding under 95% of the regular authors' posts** | None of 250: everyone holds every one | No more than in A ([since 2026-12-25](../decisions/0047-community-subscriptions-and-hosting.md#posts-received-counted-on-the-regular-authors-posts-2026-12-25)) | – |
| **The same, of all posts,** the count as first written | 250 of 250 ([why](#what-a-says-about-the-marks)) | Reported, no longer judged | – |
| **Notes heard** by 95% within 6 hours | 28 of 50: 11 of the late joiners' 25, 17 of day 0's 25 | 45 of 50 | – |

**The 50 nodes on slow lines,** beside the other 170 of day 0 that aren't authors. Today they are no worse off:

| | Slow lines | The rest |
| --- | --- | --- |
| Members at hour 120 | 28 of 50 (56%) | 82 of 170 (48%) |
| On more than 5 lists at the end | 33 of 50 (66%) | 109 of 170 (64%) |
| Credited with work on 3 days by some node | 39 of 50 (78%) | 138 of 170 (81%) |
| Holding under 95% of the regular authors' posts | None | None |

#### Who is heard

A day's lists say whom a post could reach: every node that lists its author's node, every node that lists one of those, and so on. A list counts for the peers on it that can be pulled from at that moment, and Alice's node counts like any other. A subscriber can be heard if that reaches 95% of the other nodes there. Taken at the day's end nearest each note, that is right about whether the note was heard for 49 of the 50. The other is the note that stopped at 68 nodes: its author's node had a way to everyone at the end of the day before, and to 67 nodes at the end of that day. So the same reading can be made for all 250:

| At hour | 24 | 48 | 72 | 96 | 120 | 144 | 168 | 192 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Subscribers there | 225 | 225 | 225 | 250 | 250 | 250 | 250 | 250 |
| **Whose post could reach 95% of the nodes** | 216 | 158 | 135 | 178 | 160 | 146 | 144 | 140 |
| **The same, of those there** | 96% | 70% | 60% | 71% | 64% | 58% | 58% | 56% |
| On 5 lists or fewer | 90 | 85 | 85 | 103 | 93 | 93 | 94 | 94 |
| Members, the 5 founding members apart | 0 | 0 | 0 | 8 | 110 | 135 | 142 | 145 |

- **Dropping out is nearly one way.** From hour 120 on, 21 nodes stopped being heard and 1 came back.
- **Day 3 is the exception.** As the 25 late joiners came in, 22 of the 90 that weren't heard came back. Newcomers introduce themselves, and that changes lists. Whether it's the cause isn't traced.
- **It's the same nodes every day.** 92 were on 5 lists or fewer at the end of each of the last four days.
- **Being heard and being a member go together.** At the end, 139 of the 140 nodes that are heard are members, the founding ones included, and 11 of the 110 that aren't. None of the 94 on 5 lists or fewer became a member. The run doesn't show which causes which.
- **The nodes that aren't heard do hear.** They hold every post of the authors, like everyone. 56 of the 110 could reach nobody, and the others only one another, 98 nodes at most.

#### What A says about the marks

1. **"Posts received" couldn't tell the variants apart as it was written.** It counts the subscribers that hold under 95% of the posts published while they were subscribed, and asks for no more than in A. The 22 notes that weren't heard are about 7% of those posts. So all 250 of A's subscribers fall short, and any variant would do. **Decided on 2026-12-25, before another variant ran:** it's judged on the regular authors' posts, for every variant alike, and the notes keep their own mark ([the decision](../decisions/0047-community-subscriptions-and-hosting.md#posts-received-counted-on-the-regular-authors-posts-2026-12-25)). Counted so from A's saved data, none of the 250 falls short. The 250 of 250 stays on record as the count first written.
2. **Being on more than 5 lists isn't the same as being heard.** 16 of the 110 that aren't heard at the end are on 6 to 38 lists, all of them lists of nodes that aren't heard either. The mark on lists counts those 16 as included, and the mark on notes doesn't. The two have to be read together.
3. **The test for an overlooked node finds them.** By [item 7 of the amendment](../decisions/0047-community-subscriptions-and-hosting.md#part-2-an-overlooked-node-introduces-itself-again), a node is overlooked when fewer than 8 of its peers count it, and fewer than a quarter. On A's lists:

| At hour | 24 | 48 | 72 | 96 | 120 | 144 | 168 | 192 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Not heard | 9 | 67 | 90 | 72 | 90 | 104 | 106 | 110 |
| Of those, found by the test | 6 | 67 | 90 | 71 | 90 | 104 | 106 | 110 |
| Heard, and found all the same | 54 | 22 | 2 | 29 | 16 | 5 | 7 | 6 |

- **This is the test's best case.** It reads the lists themselves. A node has to go by what its peers' answers tell it, and part 2 is what would show how well that works.
- **A group that nobody outside lists did form:** 69 nodes, at the last three days' ends. The amendment names groups that count only themselves as something the test can't see. These it finds, because most of each one's peers are outside the group and don't count it.
- **It says nothing of the cure.** Whether introducing itself again gets a node back in, and for how long, is what C and D would measure.

4. **C can't meet every mark as they stand.** The first asks for at most 20 peers taken in from outside, a node a day. A takes in 132, because a full list lets go whoever has gone longest without bringing something new. Part 2 leaves that rule as it is, so C should stand near 132 too. So only B and D can be chosen, though C comes first in the order of choice. C would still show what introducing again does by itself. This is read from the rules and the code, not measured.

#### What it took

| | A | Estimated |
| --- | --- | --- |
| Wall time, alone on 16 hardware threads | 23.5 hours | 21 to 26 hours |
| Disk at the most | 64.6 GB: 40.7 of files, 20.6 of databases, 3.0 of event logs | 50 to 80 GB |
| Memory at the most | 9.1 GiB, at the very end, as the harness read its event logs. 5.3 GiB until then | 6 to 8 GiB |
| Disk kept afterwards | 3.1 GB | 0.7 GB |

- **The estimates that were too low have one cause:** 7.7 million events were recorded, three times what was reckoned with.
- **Databases grow with the vouchers.** A node's went from about 7 MB at hour 96 to about 80 MB at hour 192, while the vouchers every node holds went from 55 to 8,643. One is 1.8 KB as a record and takes about 9 KB of database. That is the first of the [scaling concerns](p12-standing.md#scaling-concerns-outstanding-before-the-public-alpha) already recorded, seen in another world.

#### What it doesn't show

- **What B or C would do.** What D does was measured [the day after](#kept-peers-and-a-way-back-in-at-250-for-eight-days-variant-d-2026-12-26).
- **How much is chance.** It's one seed, run once. Six saved runs of this seed differ by up to 7 points in how many are on 5 lists or fewer.
- **Why Alice's share is higher than in the saved runs.** On its fifth day A stood at 21.6%, where they had 18 to 19%. Slow lines, late joiners and a longer wait for silent peers all came in at once. From the third day on it rises by about half a point a day. One thing that adds to it: people open older files, and those come more and more from an author's own node, 63% of them on the third day and 75% on the eighth.
- **The asker rule.** It acts only at a node with fewer than 4 usable peers. No subscriber was that short at any of the last four days' ends, so it should change little here. That isn't measured.

**Checked apart from the harness's report.** A second script counted the figures of the first two tables again, from the raw hours, lists and posts. The credited days are the exception: those are the count of the harness's own judge, which read every event. The two agree but for one node on a slow line. It's on 6 lists, and one of those holds it as a peer that can't be pulled from at that moment. The second count leaves that list out, and so has 95 nodes on 5 or fewer, and 32 of the 50 slow ones on more. The harness's figures are given above.

**Kept:** the run's results, read-only, with a checksum of every file. A second copy is on another drive, and all 266 files there match their checksums. The harness is on the branch `peer-places-harness`, which isn't merged.

### Kept peers and a way back in, at 250 for eight days: variant D (2026-12-26)

**D** is both parts of [the amendment of 2026-12-21](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-21-peers-that-work-are-kept-and-an-overlooked-node-gets-back-in) together: a node keeps the peers that work, and one that few others list introduces itself again. The maintainer authorized it alone on 2026-12-25, on [A's results](#todays-rules-at-250-for-eight-days-variant-a-2026-12-25). B, the first part alone, and C, the second alone, haven't run and aren't authorized. **D's rules aren't in force:** they're drafts ([#613](https://github.com/Jayotis/open-social-p2p/pull/613), [#614](https://github.com/Jayotis/open-social-p2p/pull/614)).

**In short:**
- **Everyone can be heard.** At the end of the second day, the third, and each of the last four, a post by any subscriber could reach 95% of the network. Under today's rules it was 140 of 250 at the end.
- **What anyone posts arrives.** All 50 notes by subscribers who aren't authors reached 95% of the others within 6 hours, the slowest in 47 minutes. In A it was 28.
- **Nearly everyone becomes a member:** 243 of the 245 who joined, against 145.
- **All 15 marks are met, and the requirement for slower nodes.** One is met only just: connections are up 4.9%, where 5% is allowed.
- **What this doesn't settle:** which of the two parts does it, and how much one seed says.

**How it ran.** As A in all but the two switches: the same program file, world, seed 7, settings and guards, with both parts on at all 251 nodes, as each told the harness. The world is described [with A](#todays-rules-at-250-for-eight-days-variant-a-2026-12-25). It ended by itself after 23.5 hours, with no error in its log.

**The figures:**

| | Mark | A | D | |
| --- | --- | --- | --- | --- |
| **Peers taken in from outside,** a node a day | At most 20 | 132 | 14 | Met |
| **Subscribers on 5 lists or fewer** at the end | At most 10% | 94 of 250 (38%) | 1 of 250 (0.4%) | Met |
| **Late joiners on more than 5 lists** after 48 hours | 22 of 25 | 11 | 25 | Met |
| **Newcomers with 3 peers** within a day | All | 250 of 250 | 250 of 250 | Met |
| **Members at hour 120,** of day 0's | 15 points above A | 110 of 220 (50%) | 207 of 220 (94%) | Met |
| **Credited days not allowed** | None | None of 73,719 | None of 88,256 | Met |
| **Alice's share of file bytes,** last day | No higher than A's | 23.7% | 16.4% | Met |
| **Minutes for a post's file to reach 95%,** median | At most 6 more than A | 33 | 21 | Met |
| **The same,** 90th percentile | At most 6 more than A | 36 | 24 | Met |
| **Connections,** a subscriber a day | At most 5% over A | 1,974 | 2,072 (+4.9%) | Met |
| **Failed asks,** a subscriber a day | At most 5% over A | 41 | 30 | Met |
| **File bytes sent by the busiest tenth,** authors apart | At most 2 points above A | 24.6% | 25.4% | Met |
| **Days' ends with nobody to pull from** | No more than in A | None | None | Met |
| **Subscribers holding under 95% of the regular authors' posts** | No more than in A | None of 250 | None of 250: everyone holds every one | Met |
| **Notes heard** by 95% within 6 hours | 45 of 50 | 28 | 50 | Met |
| **Holding under 95% of all posts,** the count [as first written](../decisions/0047-community-subscriptions-and-hosting.md#posts-received-counted-on-the-regular-authors-posts-2026-12-25) | Reported, not judged | 250 of 250 | None of 250 | – |
| **Alice's share,** against the founder's mark of 10% | Reported, not judged | Missed | Missed | – |

**The 50 nodes on slow lines,** beside the other 170 of day 0 that aren't authors. The requirement asks that they do no worse than in A, and that the rest don't pull ahead of them by 10 points more than in A. It counts only if at least 25 of the 50 were ever found slow by a peer. All 50 were.

| | Slow lines, A | Slow lines, D | The rest, A | The rest, D |
| --- | --- | --- | --- | --- |
| Members at hour 120 | 28 of 50 (56%) | 49 of 50 (98%) | 82 of 170 (48%) | 158 of 170 (93%) |
| On more than 5 lists at the end | 33 of 50 (66%) | 50 of 50 | 109 of 170 (64%) | 170 of 170 |
| Credited with work on 3 days by some node | 39 of 50 (78%) | 50 of 50 | 138 of 170 (81%) | 170 of 170 |

They hold 20.6% of the kept places. An even share would be 20.1%.

#### Who is heard, with both parts on

Read from the lists at each day's end, [as in A](#who-is-heard):

| At hour | 24 | 48 | 72 | 96 | 120 | 144 | 168 | 192 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Subscribers there | 225 | 225 | 225 | 250 | 250 | 250 | 250 | 250 |
| **Whose post could reach 95% of the nodes** | 206 | 225 | 225 | 245 | 250 | 250 | 250 | 250 |
| **The same, of those there** | 92% | 100% | 100% | 98% | 100% | 100% | 100% | 100% |
| **In A** | 96% | 70% | 60% | 71% | 64% | 58% | 58% | 56% |
| On 5 lists or fewer | 112 | 45 | 4 | 23 | 1 | 0 | 2 | 1 |
| Members, the 5 founding members apart | 0 | 0 | 1 | 83 | 207 | 223 | 231 | 243 |

- **The first day is slower than today's.** 19 of the 225 weren't heard at its end, against 9 in A, and 112 were on 5 lists or fewer, against 90. A day later all could be heard.
- **Nobody who was heard at one day's end wasn't at the next.** In A, 58 dropped out on the second day alone.
- **The late joiners** came in during day 3. At its end 20 of the 25 could be heard, and a day later all of them. 23 became members, 83 hours after joining at the median.
- **For all 50 notes,** the lists at the day's end nearest in time say rightly that they'd be heard.

#### What the two parts did

- **Lists hold still.** At the end a kept peer had held its place for 114 hours at the median, and one in an open place for 12. In A, where every place is open, it was 4 hours.
- **Files come from kept peers more than from any others:** 54%. 33% came from open places, and 13% from nodes on neither.
- **Nodes introduced themselves again 1,296 times** for being overlooked. 1,161 were taken, 128 put off and 7 not answered. More than half of them were sent on the second and third days, and about 90 a day on the last three.
- **What a node can tell of who lists it is good, not exact.** When it read a peer as not listing it, that was right every time at the days' ends. When it read one as listing it, 85% did. It couldn't tell of 17%.

#### What to watch

1. **Connections are just within the mark.** They're up 4.9% over the last two days, most of it pulls. Another seed could land on the other side.
2. **The earliest nodes come out ahead.** The five founding members are on 168 to 197 of the lists, more than any node in A, and the 25 nodes on the most lists all joined within the first 10 hours. In A they are spread over everyone who joined. Of the pairs of nodes that worked together on 3 days, the busiest tenth hold 30%, against 20%. Neither has a mark, and the share of the file bytes that the busiest tenth send hardly moved. Whether this evens out over weeks can't be seen in 8 days.
3. **More members means more records.** At the end every node held 12,131 vouchers, against 8,643 in A. A node's database was 103 MiB at the last count, against 81, and all nodes together sent 42% more bytes of records. It's the first of the [scaling concerns](p12-standing.md#scaling-concerns-outstanding-before-the-public-alpha) already recorded, and it comes sooner if D's rules are taken.
4. **This desktop is near its limit for such a run.** On the last day 4.2% of the connections for pulls timed out, against 0.4% in A. In both runs that began once the simulator needed about 2,000 seconds of processor time for an hour of test clock: in A in the last hours, and in D a day and a half earlier, as the vouchers grew. So I put it down to the machine and not to the rules. It isn't proven. A pull that fails can hardly have helped D, whose marks are met all the same. A larger or longer run here would meet it sooner.

#### What it took, with both parts on

| | A | D |
| --- | --- | --- |
| Wall time, alone on 16 hardware threads | 23.5 hours | 23.5 hours |
| Disk at the most | 64.6 GB | 70.8 GB: 40.7 of files, 26.2 of databases, 3.7 of event logs |
| Memory at the most | 9.1 GiB, at the very end. 5.3 GiB until then | 9.5 GiB, at the very end. 5.2 GiB until then |
| Processor time a node's round, on the last day | 0.37 s | 0.59 s |

#### What D doesn't show

- **Which part does it.** Only B and C would tell. [The order of choice](../decisions/0047-community-subscriptions-and-hosting.md#how-its-read) was fixed beforehand: the simplest that meets every mark, C before B before D. C can't, [as said with A](#what-a-says-about-the-marks). B could, and nobody knows until it runs. So D qualifies, and isn't chosen by that rule yet.
- **How much is chance.** It's one seed, run once. Six saved runs of this seed under today's rules differ by up to 7 points in how many are on 5 lists or fewer. D's 37 points are far outside that. Its 4.9% of connections may not be.
- **Weeks.** At most 2 kept places a node change hands a day, so 8 days show little of that.
- **A smaller or larger community.** 100 subscribers and a second seed are the comparison's second step, for the variant that's chosen.

**Checked apart from the harness's report.** The second script counted D's figures again from the raw hours, lists and posts, as it did A's, and they agree. The median time for a file comes out 3 seconds longer by its way of taking a middle. The credited days are the harness's own judge's count, which read every one of 9.2 million events.

**Kept:** D's results, read-only, with a checksum of every file. A second copy is on another drive with the report and the program that ran, and all 266 files there match their checksums.
