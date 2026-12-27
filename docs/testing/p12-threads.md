# P12 stage 6.5: validating community threads and replies

**Status:** a plan, proposed for the maintainer's review on 2026-12-27. Nothing here has run. No harness is built, no mark is in force, and every number called provisional is a proposal. The spec is [ADR 0049](../decisions/0049-community-threads-and-replies.md#65-the-measured-run); the scenarios are [Doc 25 G](../25-p12-5-thread-admission-and-nested-replies.md#p125g--simulation-and-validation)'s; the stage is [Doc 42](../42-p12-build-plan.md#stage-6--threads-and-nested-replies-docs-25-36-adr-0049)'s 6.5. Stages 6.1 to 6.4 are built, reviewed and merged (main at fc7cc56).

When the plan is approved this file becomes the run's report, as `p12-standing.md` did: the marks are written into it after the exploratory worlds and before the formal runs, and the results follow.

## In short

**What is already shown.** Each rule of stage 6 has a test: 73 in the protocol crate and the store, and 29 with real nodes on the simulated network, in 17 files. They show that the rules give the right answer on two to six nodes, in the orders of arrival each test sets up.

**What isn't.** Nothing has yet run stage 6 as a community: dozens of nodes pulling from peers they choose themselves, for weeks, with people posting, answering, deleting and reading at once. So nothing is measured: how long a reply takes to get round, how long a delete takes, what a day of talk costs a node, whether files still arrive as they did, how long a newcomer waits for words.

**The campaign I recommend** is five new tests in CI, two of them on generated histories, and four worlds:

| | World | Size | What it's for |
| --- | --- | --- | --- |
| A | **Ordinary talk,** a quiet community and a busy one | 50 nodes, 45 test days | Aims 1, 2, 3, 5, 6 and 8, and what talk costs. The main world |
| A′ | **Three short copies of A:** the author's and every founder's node off; a fifth of the nodes gone for good; little room | 50 nodes, 2 to 5 days each | Talk without its author, what's still available after a loss, the horizon under pressure |
| C | **Hostile talk,** with its control | 21 nodes, 8 days, twice | Aim 4: floods, a thousand free identities, deep and wide trees |
| D | **At size:** stage 4.6's world with talk, at 100 beside a control without talk, and at 250 | 100 and 250 nodes, 5 days | Aim 7, and whether a node's cost grows with the community |

- **Every node stays online from the time it joins,** in every world. Two of A's short copies are otherwise and say so: one is the interruption aim 1 itself names, the other a fault scenario.
- **Rules are shown below the worlds.** That every node derives the same thread in any order of arrival, that nothing deleted is shown again, and that a flood stays inside its bounds are claims about any node. Tests that build thousands of cases carry those marks, as [the tiers adopted on 2026-12-19](README.md#which-tier-carries-a-mark) say, and the worlds confirm them in ordinary traffic. The worlds carry what only a community shows: how long things take, what's available, what it costs.
- **Twice over, once each.** A, A′ and C run once as exploratory worlds to size the provisional numbers. The marks are then written. A, A′, C and D then run once each as the formal runs, on a new seed.
- **About 16 to 30 hours of the desktop in all,** one world at a time, within 10 GiB of memory. The world at 250 is the heavy one: 6 to 12 hours and about 50 GB of disk while it runs. Everything else stays under 20 GB. These are estimates from stages 4.6 and 5.6 ([below](#what-it-takes)); a two-day trial of world A replaces them before anything long runs.
- **The formal run is at 250 subscribers, not 1,000,** and its control without talk runs at 100, not at 250. [Why](#why-250-and-not-1000).
- **Not in it:** a second and third seed for every world, a world for dishonest placements, two closures made against each other, and anything stages 7, 10 and 12 own ([below](#not-in-this-campaign)).

Six decisions are asked of the maintainer, [at the end](#decisions-asked).

## Words used here

- **Aim:** one of the eight things ADR 0049 says [stage 6 must establish](../decisions/0049-community-threads-and-replies.md#what-stage-6-must-establish). They are the eight validation objectives.
- **Node test:** a test with one to a few real nodes on the simulated network, run in CI, minutes at most ([tier 2](README.md#the-four-tiers)). A **generated** one is fed records made and signed by the test, thousands in seconds, through the path a peer's records take.
- **World:** a simulated community of real nodes run for days of test clock by a harness in `osp-sim`, outside CI, from one named commit (tier 4). **Exploratory** worlds size numbers and are labeled so; **formal** runs are judged by marks written beforehand.
- **Copy of a world:** the world's nodes stopped at the start of a day, their homes copied, and the copy run on with something changed. Stage 5.6's harness does this for its part 5.
- **Mark:** a result fixed before a run, which the run meets or misses. **Reported** means measured and written down, with no mark.
- **Placement:** an author's signed record that puts her post in a community, which starts the thread. **Receipt:** a member's node's signed record that it saw the placement in time. Two make it **confirmed**.
- **Newcomer:** a subscriber no member's node has vouched for. Emoji only. **Voucher:** a member's node's signed statement that another node served it what it needed on three days in thirty.
- **Horizon:** the date a node keeps replies since, 30 days back to begin with. **Tip:** a reply with nothing under it, the first to go when room is wanted. **Tombstone:** what a node keeps of a delete so the deleted text isn't taken back.
- **Mallory** is hostile. **Alice** writes posts and is a founder. **Kim, Jo, Jimmy, Bob** subscribe. **Lee** visits without subscribing.

## What the sources ask

ADR 0049 gives the eight aims and one part of the run for each. Doc 42 names the run: "thousands of replies, deep and wide hostile trees, the author and all moderators offline, deletes that arrive late". Doc 25 G lists fifteen scenarios and what to measure. Each scenario, the aim it belongs to, and where this plan shows it:

| Doc 25 G's scenario | Aim | Shown today by | This plan adds |
| --- | --- | --- | --- |
| A Writer or a sponsored subscriber publishes; it spreads with no approval | 6 | Store and node tests of 6.1 | World A: every post is one |
| A sponsorship used again or backdated; a placement without authority | 6 | Store tests of 5 and 6.1 | Nothing: no world ([why](#aim-6-a-placement-legitimately-made-stands)) |
| The author or sponsor later loses standing; the thread stays | 6 | Store tests of 6.1 | World A: a Writer resigns on day 25 |
| A subscriber replies, without sponsorship, within the limits | 1, 4 | Store and node tests of 6.2 | Worlds A and C |
| The author offline, all moderators offline; talk goes on | 1 | Nothing with replies | A node test; a copy of A |
| One post in two communities: two threads, apart | 6 | **I found no test of it** | A node test |
| Replies out of order, twice, across restarts | 2 | Store tests; restarts only for removals | A generated node test; world A restarts two nodes a day |
| A parent reply deleted; what's under it stays, nothing comes back | 3 | Node tests of 6.2 | The generated node test; world A |
| The root deleted; the discussion stays | 3 | Node tests of 6.3 | World A; a copy with the author off |
| A closure keeps history and stops replies; removal is the community's alone | 2, 3 | Node test of 6.3. A moderator's removal is stage 10's | World A: closures and reopenings |
| Joining an established community: recent talk first | 5 | Node tests of 6.0f and 6.4 | World A: Ken joins on day 35 |
| Older talk asked for: fetched, or said to be incomplete | 5 | Node test of 6.4 | World A and its copies |
| Thousands of replies at once, deep and wide trees, missing parents | 4 | Node tests at 90, 120 and 250 replies | A generated node test at full size; world C |
| Forged records, late deletes, actions that conflict | 2, 3, 6 | Store and node tests. Two closures against each other are deferred | Nothing new |
| A visitor reads; ordinary posts and replies behave as before | 7, 8 | Node tests; the whole suite in CI | Worlds A and D |

Doc 25 G also asks for quiet communities and lost replicas as well as high activity, and that partial histories be reported and not passed off as complete. World A has a quiet community; a copy of it loses a fifth of its nodes; and every mark on availability below is written of what online nodes hold, with what isn't held counted and named.

## The eight objectives

Each has the same five parts: what's established, what isn't, which tier it needs, the workload with its measurements and proposed marks, and where its cost is counted. Thresholds in *italics* are provisional: the exploratory worlds size them, and the marks are fixed in a PR before any formal run. Three rules from earlier stages apply to every mark and aren't repeated: deadlines count a node's time online; a miss is kept as written and explained from the recorded events; and where a precondition didn't come about, the mark reads inconclusive, never met.

### Aim 1: Kim takes part at once, and in words once her node has worked

**Established.**
- A newcomer's emoji reply is taken by every node and her text is refused; a text reply with one valid voucher is taken, one without waits or is refused; a reply signed while its voucher held is taken after the voucher expired (store tests, with vouchers the test writes).
- On four real nodes a member's words and a newcomer's emoji read the same everywhere, and the newcomer's node tells her when words open (`community_replies.rs`).
- A node earns a voucher by real work, with nothing written from outside (`community_work.rs`, stage 5).
- How long standing takes, from stage 5.6: in two communities of 14 to 20 nodes, a newcomer became a member (two vouchers) in 3.4 to 4.8 days at the median and 7.6 at the most. At 100 and 250 subscribers, 84 and 103 hours at the median. At 1,000 over 6 days, 13 of 997 subscribers held any voucher at the end.

**Unproven.**
- That replies get round while Alice's node and every founder's node are off. No test with replies has them off.
- The whole path in one piece: a newcomer's node works, a member's node vouches, and her next text reply is taken everywhere, and none before that day.
- How long a newcomer waits for her first voucher, in a quiet community above all. The maintainer asked for it to be measured. The figures above are for two vouchers, or for a world without talk. Members' replies are work for whoever carries them, so talk itself may shorten the wait, and nothing has measured that.

**Needs.** One node test (the whole path, with the author's and founders' nodes off). World A for the times. A copy of A for two days without the author and the founders.

**Workload, measurements, marks.**
- World A: newcomers join both communities over the first 30 days and react from their first hour. In the copy, Alice's node and every founder's node go off for 48 hours on day 20.
- Marked: every emoji reply signed within the day's limit is held by *95% of the subscribers online within 1 hour*, with the founders' nodes on and off. No node holds a text reply whose author had no valid voucher at its signed date: zero. No record that approves anything is made: zero.
- Marked: from the hour her first voucher reaches her node, a newcomer's text replies are held by *95% within 1 hour*.
- Reported, not marked: days from subscribing to the first voucher, median, 90th percentile and most, in each community, with how many never got one; the same from stage 5.6's saved runs, which have no talk, set beside it.

**Cost.** In world A and its copy.

### Aim 2: every node shows the same conversation from the same records

**Established.**
- A chain of placements, withdrawals and returns, and a chain of closures and reopenings, read the same in every order of arrival (protocol tests, every order of three and four links).
- A reply isn't held without its parent; one across threads or dated before its parent is refused (store tests).
- On four nodes a thread reads the same after a withdrawal, a return, a closure and a reopening (`community_post_withdrawn.rs`). A path of 250 replies comes in three pages, each stored with its parent there (`community_discussion_sync.rs`).

**Unproven.**
- The same in a community: dozens of authors at once, pulls in whatever order the nodes choose, the day's limits reached, nodes restarting mid-thread.
- Replies delivered twice and across a restart. The restart tests that exist are of removals, not of replies waiting for a parent.
- **Known and not tested:** two closures made against each other can leave nodes holding different replies until something makes them list again. Deferred to governance and moderation by the maintainer on 2026-12-27. It stays out of the marks and is named in the report.

**Needs.** One generated node test, which carries this aim's rule: random threads of replies, reactions, deletes, closures, reopenings and withdrawals, fed to two nodes in different orders, some records twice, with a restart in the middle. Both nodes must show the same thread. The same kind of test found two defects in voucher intake on the day it was written. World A confirms it, with the harness comparing every pair of nodes.

**Workload, measurements, marks.**
- World A restarts two nodes a day, as stage 5.6's part 9 does, closes a thread a week and reopens one.
- Marked: at each day's end, for every reply two nodes both hold, they agree on what it's under, its thread, whether its text is there, and whether the thread is closed: zero disagreements.
- Marked: nodes that had room for everything hold the same replies of honest authors, *3 hours old or more*: zero differences. A node that let replies go for room is compared on what it holds, and what it lacks is counted under aim 5.
- Marked: a reply dated after a closure is held by no node *an hour* after the closure reached that node.
- Reported: the pending table's size at each hour, and replies that waited out their 20 minutes.

**Cost.** In world A.

### Aim 3: what an author deletes is gone, and what answered it stays

**Established.**
- A reply taken back loses its text on every node that hears and keeps its place (`community_replies.rs`). A delete that comes before its record, from a peer's list alone, on the same page as a newer reply: the text never shows (`community_reply_tombstones.rs`, `community_reply_tombstone_under.rs`).
- Alice's deleted post, her node off, the delete carried in by a newcomer's node, a late joiner offered the post by a node that hasn't heard: it never comes back (`community_post_deleted.rs`).
- A deleted, a withdrawn and a returned root keep their replies (`community_post_withdrawn.rs`, store tests).

**Unproven.**
- How long a delete takes to reach the nodes that hold what it deletes, in a community.
- That nothing comes back anywhere over weeks, with tombstones under real pressure.
- How often the stated limit bites: a node that let a tombstone go for room can take the text back from a peer that's out of date. It's accepted for development and assigned to stage 12.2. It has never been counted.

**Needs.** The generated test of aim 2 carries this aim's rule too: in none of its orders is a deleted text shown once its delete is stored. World A for the times and the counts; the little-room copy for tombstones under pressure.

**Workload, measurements, marks.**
- World A: *3% of replies are taken back within a day*; a post is deleted each week, and one withdrawn and put back. In the copy with Alice's node off, a newcomer's node carries her delete.
- Marked: no node shows a text or a post after it stored the delete, while it keeps the delete or its tombstone: zero.
- Marked: a delete reaches *95% of the online nodes that hold its record within 1 hour, and all of them within 24 hours*. Nodes it never reached are listed, as a miss of delivery and not of integrity.
- Marked: no reply is lost because the reply or post above it was deleted, withdrawn or put back: zero.
- Reported: tombstones let go for room, and texts that came back after one was. That is the stated limit, counted for stage 12.2.

**Cost.** In world A and two of its copies.

### Aim 4: talk can't take a community away, or earn standing

**Established.**
- Nothing stage 6 adds is essential; a community full of replies isn't paused; essential bytes are the same with and without a placement and its receipts (store tests).
- Newcomers keep to a tenth of discussion's half, the one who floods loses her own replies first, a member's reply never gives way to a newcomer's, discussion never takes an opened file's place (store tests).
- On a node with room for a third of 90 long replies, the newest stay, the community isn't paused or out of date, and records keep their room (`community_reply_room.rs`).
- A flood in a peer's list is passed by without one request for a record (`community_discussion_sync.rs`). Carrying a newcomer's reply, its delete, a declaration or a carried delete credits nobody (store and node tests).

**Unproven.**
- Anything at the size the aim names. The largest test has 250 replies. A thousand identities, and trees thousands deep and wide, have never been offered to a node.
- What a flood costs the honest nodes that pass it by: time in a round, bytes of lists, the pending table.
- That honest members lose nothing in a community under attack, files included.
- **A file that wants discussion's room is tested in the store only.** The ADR says so itself.

**Needs.**
- One node test: a wanted file takes discussion's room down to half on a real node, and no further.
- One generated node test at the aim's full size, which carries the bounds: the flood, the thousand identities, the deep chain and the wide tree below, fed to one node beside members' replies. With it a scale test in the way of [ADR 0052](../decisions/0052-rounds-dont-read-history.md): a round's database work, counted in steps, is the same with a little discussion held and with all of that.
- World C and its control, for what only a community shows: that honest members' talk and files get round as before while it happens. The trees are records the harness signs with keys of its own and Mallory's nodes serve, as stage 5.6 generated a membership history: a thousand identities don't need a thousand nodes.

**Workload, measurements, marks.**
- World C: one busy community of 20 honest nodes, and Mallory's three nodes. Two calm days; then a day each of one identity signing *1,000 replies*, *1,000 free identities signing 10 emoji replies each*, a chain *2,000 deep*, and *5,000 replies under one reply*; then two days after. The control is the same seed without Mallory.
- Marked: no honest node lets a member's reply, a file or a copy go to make room for a newcomer's reply: zero, from the event each removal logs.
- Marked: every member's reply reaches *95% within 1 hour*, as under aim 1, on the hostile days too. Every new post's file reaches 95% of the subscribers within 6 hours, stage 4.6's mark, as in the control.
- Marked: no community is paused. Essential bytes at each day's end are the control's, to the byte, on nodes that hold the same essential records.
- Marked: no day's work is credited for carrying a record no member stands behind: zero, judged by stage 5.6's judge. Mallory's three nodes serving each other's identities earn no voucher.
- Marked: no honest node's round runs past its 3 minutes, no pull reads more than 10 pages of a list or of a path, and the pending table stays within 200 a community and 1,000 a node.
- Marked: what Mallory's identities hold on an honest node is within a tenth of discussion's half once anything else wants the room.
- Reported: an honest node's processor time a round and bytes received, hostile days against calm and against the control.

**Cost.** World C, twice.

### Aim 5: a node that keeps part of a discussion says so

**Established.**
- Jo is told since when his node keeps replies and that a thread's earlier replies aren't kept, never "behind"; he opens a thread of 120 older replies in two pages (`community_thread_opened.rs`).
- A list asked with a horizon names nothing older; the horizon moves forward under pressure and back when room is given (`community_discussion_sync.rs`, `community_reply_room.rs`, store tests).
- Opened replies keep to their half; a founder's node that no longer fits says so (store tests).

**Unproven.**
- **Availability, which no test measures:** of the last 30 days' replies, how many are held by at least one online node, and by three. Of older threads, how many can be fetched whole when opened, and from whom.
- What a newcomer's node pays to read itself in, and that the cost follows the last 30 days and not the community's whole history.
- A community where most nodes are short of room: that the horizon moves, nothing is called behind, and the newest talk still gets round.
- What's left after nodes are lost for good.

**Needs.** No new node test. World A, and two copies: little room, and a fifth of the nodes gone.

**Workload, measurements, marks.**
- World A runs 45 days, so the horizon is real from day 30. Ken subscribes to each community on day 35. Each owner opens one older thread a week.
- Little-room copy (from day 30, 5 days): every subscriber's budget is set so the last 30 days of talk is about *three times* discussion's half. One post's file is then wanted by every node.
- Lost-nodes copy (from day 30, 3 days): a fifth of the nodes, chosen by the seed, unsubscribe at once and don't return.
- Marked: no node marks a community out of date or behind for replies it let go or never fetched: zero.
- Marked: Ken's node asks for no reply dated before its horizon, but as the context of a newer one or in a thread he opened: zero. It holds the last 30 days that fit its room within *24 hours*.
- Marked: a page of an opened thread is at most 100 records and one request at most 60 seconds. Where some online node holds the older part, opening brings it; where none does, the node goes on saying that earlier replies aren't kept. No node says nothing after letting a reply of that thread go: zero.
- Reported: the two availabilities above, each day, in world A and in both copies; Ken's bytes and time to read in, at day 35; the horizon's date on each node in the little-room copy; replies no online node holds, counted and never called lost while their author's node has them.

**Cost.** In world A and two of its copies.

### Aim 6: a placement legitimately made stands

**Established.** This aim is the best covered: thirteen store tests and a node test.
- Two members' receipts confirm a placement, and nothing else does. The race with a withdrawal ends the same on every node. A backdated sponsorship gets no receipt from a node that holds the resignation. A receipt a week late counts. Unconfirmed after 72 hours, a placement stops being shown.
- A node signs nothing while it's catching up, and signs a placement only after another node has read its list (`community_placements.rs`).

**Unproven.**
- How long a placement takes to be confirmed in a community, quiet and busy, and how many aren't within 72 hours.
- How long an owner waits between asking and her node signing, in a quiet community.
- One post in two communities. I found no test of it.

**Needs.** One node test (Alice's post placed in Gardeners and in Walkers: two threads, each with its own replies, receipts and withdrawal; her delete of the post takes it from both). World A for the times.

**No world for dishonest placements.** Backdating, colluding witnesses, stale authority and too few witnesses each turn on which records one node holds when it signs. A test that sets that up exactly shows more than a world where it comes about by chance. Two colluding witnesses are a stated limit and stay one.

**Workload, measurements, marks.**
- World A: every post is placed by a Writer or a sponsored author. On day 25 a Writer resigns after placing.
- Marked: every placement by an author with authority at its date is confirmed on *95% of the online nodes within 24 hours* where three or more members' nodes are online, and none stops being shown. Every node gives the same answer for every placement at each day's end: zero disagreements.
- Marked: the resigned Writer's earlier threads stay on every node, and nothing she places after is confirmed anywhere: zero.
- Reported: hours from the owner's request to her node's signature, and from signature to confirmation, in each community.

**Cost.** In world A.

### Aim 7: nothing else changes

**Established.**
- The whole suite passes on main with stage 6 merged: ordinary replies (ADR 0028), follower sync, and every node test of stages 4 and 5.
- Stage 6 changed none of the code that finds, fetches, announces and lets go of files, as the ADR lists.

**Unproven.**
- File distribution with talk beside it. Discussion may take up to half the room files had, and adds records to every pull.
- Standing with talk beside it. Carrying a member's reply is work now, by design, so who earns what will change. What must not change is that no day is credited wrongly.

**Needs.** World D. No node test.

**Workload, measurements, marks.**
- World D is stage 4.6's world as its validation at 100 and 250 ran it: 5 days, every node's upload capped at 20 Mbit/s, files of 4 MiB, every node online. With talk: per 100 subscribers a day *300 replies*, by the same mix as world A's busy community.
- It runs three times: at 100 with talk, at 100 without (the control: the same build and seed, no replies, reactions or reading), and at 250 with talk.
- Marked, at 100 and at 250: from day 3, every new post's file is held within 6 hours by 95% of the subscribers online for them. No file is lost. Failed asks average at most 1,100 a subscriber a day. These are stage 4.6's marks as written.
- Marked, at 100: the median and 90th percentile of the time a new post takes to reach 95% are *within 10% or 15 minutes of the control's, whichever is larger*, the measure stage 4.6 used for its own comparisons.
- Marked: no day's work wrongly credited: zero.
- Reported: hours to membership and to the first voucher against the control; what a node holds of files and of talk at the end; at 250, the same figures beside the saved run of today's distribution rules at 250 (variant D, 2026-12-25), which is a reference and not a control: it's another build and 8 days.
- **A control at 250 is not in the campaign.** It would double the heaviest run. It runs only if the world at 250 misses a mark the pair at 100 met, since then size is the question and only a control at that size answers it.

**Cost.** World D, three runs: two at 100 and one at 250.

### Aim 8: reading is private

**Established.** After aim 6, the best covered.
- Lee's node asks only for the founding record, the list of posts and a thread, from endpoints that aren't its own; the node he reads from keeps nothing of him; his node keeps nothing in a community's store and serves none of it on (`community_visitor.rs`).
- One node's view, the cache's 32 MiB and its day (`community_visitor_source.rs`, `community_visitor_room.rs`).
- A hundred requests from an endpoint a node never saw leave nothing about the asker (`community_asker_endpoints.rs`). An opened thread is asked for from an endpoint that is neither the node's own nor the one its pulls use (`community_thread_opened.rs`).

**Unproven.**
- The same across a community and over weeks, on every node and not only the one a test watches.

**Not tested, and said so:** a viewing endpoint isn't anonymity. The relay sees a node's address, and a peer Jo's node also pulls from could link the two endpoints by when they ask. Both are stated limits.

**Needs.** No new node test. Four visitors in world A.

**Workload, measurements, marks.**
- World A: four visitors, subscribed to nothing, read each community every day, from a node the seed picks. Every owner opens an older thread a week.
- Marked: at the end, no node's database and no node's log holds a visitor's identity or any of its node's own endpoints: zero. The harness knows them all and searches every home.
- Marked: every request a node served for an opened thread came from an endpoint that isn't the asking node's own and isn't the one it pulls from that node with: zero others.
- Marked: no visitor's node holds a row in a community table, a subscription, or more than 32 MiB of visits.

**Cost.** In world A. The search of the homes is minutes.

## Measured in every world

Doc 25 G's list, and ADR 0049's "measured alongside". Reported for each world, by day:

- **A reply's cost:** bytes a node receives and stores for a new text reply and for a reaction, lists included.
- **Getting round:** minutes for a reply to reach half and 95% of the subscribers online.
- **A node's work:** processor time and wall time a round; rounds cut short; pulls that timed out.
- **A node's store:** bytes of records, discussion, tombstones and files against its budget; the database's size against the signed size of what it holds, which is the first of the [scaling concerns](p12-standing.md#scaling-concerns-outstanding-before-the-public-alpha) already recorded.
- **The run itself:** wall time, processor time, the process's most memory, disk at the most.

**The check that the machine kept up.** Variant D's eight days at 250 found pulls timing out once the simulator needed about 2,000 seconds of processor time for an hour of test clock. A day on which more than *2%* of pulls time out has its time marks read as inconclusive, and the report says so.

**Every mark is explained from recorded events.** A node logs, for each reply, placement, receipt, delete and tombstone, what became of it and why, as stage 5.6's event log does for work. Counters, not debug text.

## What it takes

**Measured before, on the desktop these runs would use** (31 GB of memory; a run is pinned to 16 hardware threads).

| Run | Nodes, test days | Wall time | Processor time | Most memory | Disk at the most |
| --- | --- | --- | --- | --- | --- |
| Stage 5.6, part 1 | 28 to 40, 120 | 1.4 h | 11.8 h | 6.7 GiB | 11 GB of homes, 1.2 GB of logs (its first run) |
| Stage 5.6, the other worlds | 20 to 40, 120 | 0.7 to 2.1 h | 4 to 13.5 h | 3.5 to 9.5 GiB | |
| Stage 4.6's small worlds | 20 to 100, 5 | 21 minutes at 50, uncapped | 22 to 43 ms a node's round | 0.4 to 2.0 GiB | |
| Stage 4.6 at 250, capped, 4 MiB files | 250, 5 | 6¼ h alone, 9¾ h two side by side | | | about 170 MB a node's home: 43 GB |
| Stage 4.6 at 250, no cap, 256 KiB files | 250, 5 | 2 to 5¼ h | | | |
| Variants A and D, capped, 4 MiB files | 250, 8 | 23.5 h | 0.37 and 0.59 s a node's round on the last day | 9.1 and 9.5 GiB (5.3 until the report was read) | 65 and 71 GB: 41 of files, 21 to 26 of databases, 3 to 4 of event logs |
| Stage 4.6's last run, capped, 4 MiB files | 1,001, 6 | 12.0 h | 85 ms a node's round | 11.3 GiB | 161 GB |

Two things in it matter for what follows. A subscriber's room in these worlds holds about 40 files, so with 4 MiB files each node's home fills to about 160 MB whatever else happens, and disk follows the number of nodes. And the eight-day worlds at 250 ended near what this desktop can simulate in step with its clock.

**Estimated for this campaign.** No world of talk has run, so each figure is the nearest measured run scaled by nodes and days, with an allowance for talk. I'd trust them to within a factor of two.

| World | Nodes, test days | Wall time | Processor time | Most memory | Disk at the most |
| --- | --- | --- | --- | --- | --- |
| A, ordinary talk | 50, 45 | 1 to 2 h | 8 to 15 h | 3 to 5 GiB | 5 to 10 GB |
| A′, three copies | 50, 2 to 5 each | 0.5 h together | 3 h | as A | 3 GB each, one at a time |
| C, hostile, with its control | 21 to 23, 8, twice | 1 to 2 h together | 5 to 15 h | 2 to 4 GiB | 2 GB each |
| D at 100, with talk and without | 100, 5, twice | 1.5 to 3 h each | 5 to 15 h each | 2 to 4 GiB | 17 to 20 GB each |
| D at 250, with talk | 250, 5 | 6 to 12 h | 50 to 120 h | 6 to 10 GiB | 45 to 55 GB |

- **Exploratory round** (A, A′, C): 3 to 5 hours.
- **Formal round** (A, A′, C, D at 100 twice, D at 250): 13 to 25 hours.
- **The whole campaign: about 16 to 30 hours of the desktop,** one world at a time, and some 100 to 220 hours of processor time. Memory stays within 10 GiB of 31.
- **Disk.** The partition the runs use has 98 GB free today. The world at 250 needs about 50 GB while it runs, and nothing else may be building or running beside it. Each world's homes are removed once its report is made and its logs are kept, as before; the guard that stops a run at 6 GB free stays as it is.
- **A size trial first:** world A for two test days, a few minutes, which gives a node's cost a day with talk and replaces these estimates. If the formal round would pass 36 hours, the maintainer chooses fewer days or fewer worlds, never a changed mark.
- **Before any of it, the harness.** A command in `osp-sim` beside `osp-standing`, reusing its event log, its judge of credited work, its copies of a world and its report table. New in it: owners who place, reply, react, delete and read; the comparison of every pair of nodes; and Mallory's generated records. New in the node, for the simulator only: the events above. It is most of the work of 6.5, and none of it is started.

## Why 250 and not 1,000

ADR 0049 asks for "one formal run" and doesn't give its size. I recommend 250.

- **What stage 6 adds to a node is bounded by the node's own limits and room,** not by how many subscribe: a hundred replies a member a day, a tenth for newcomers, half the room for talk. The question a larger run answers is whether a node's cost grows with the community. D at 100 and at 250 answers that first, in about half the time and a third of the disk.
- **File distribution at 1,000 was measured in stage 4.6** and its code isn't changed. The maintainer's rule from that acceptance: no run at 1,000 again without a material regression.
- **A run at 1,000 doesn't fit as things are.** Stage 4.6's took 12 hours and 161 GB without talk. The partition has 98 GB free.
- **What would change my mind:** a node's processor time a round, or its bytes a day, growing from 100 to 250 by more than the subscribers do. Then cost depends on size, 250 doesn't bound it, and I'd bring a run at 1,000 to the maintainer with what it needs.

## Not in this campaign

- **Three seeds a world.** One seed each. A mark that lands within a tenth of its line is run once more on a second seed before it's read. Stage 5.6 planned 66 runs and its findings came from the first of each.
- **A world for dishonest placements** ([aim 6](#aim-6-a-placement-legitimately-made-stands)).
- **Two closures made against each other.** Deferred by the maintainer; named in the report.
- **A moderator's removal, restrictions, appeals:** stage 10. **Roster anchors and old voucher chains:** stage 7.3. **Deleted text coming back after a tombstone is let go:** counted here, closed in stage 12.2.
- **A voucher past its 60 days.** Covered by store tests; a world would need more than 60 days for one case.
- **Routine outages and prolonged time offline.** Nodes stay online once joined ([the permanent assumption](README.md#nodes-stay-online)). The copy with Alice's and the founders' nodes off for 48 hours is an ordinary interruption and the one aim 1 names, so it carries aim 1's marks. The copy that loses a fifth of its nodes for good is the fault each stage must test: its integrity marks are judged, and what stays available is reported and gates nothing. No node is away for weeks in any world.
- **Processor time as a mark.** Reported, not judged, as the maintainer decided for stage 5.6. Only the bound on a round is a mark.

## Order of work, once approved

1. The five tests, each its own small PR, in CI.
2. The harness and the node's events for it, with one small world in CI (a few nodes, two test days) that checks the harness counts what it says it counts.
3. The size trial, then the exploratory round: A, its copies, C.
4. A PR that fixes the marks' numbers from what those showed, for the maintainer's review.
5. The formal round, one world at a time, each started when ready.
6. The report here, with every miss explained; then stage 6's end-of-stage review.

Then 6.6, and after it the [consolidation round](../42-p12-build-plan.md#consolidation-after-stage-6-decided-2026-12-27) before stage 7.

**The five tests:**

| # | Test | Carries |
| --- | --- | --- |
| 1 | With Alice's node and every founder's node off, a newcomer's emoji gets round. Her node then earns a voucher by real work, and her next text reply is taken on every node, and none dated before the voucher | Aim 1's path, in one piece |
| 2 | **Generated.** Random threads fed to two nodes in different orders, some records twice, with a restart: the same thread on both, and no deleted text shown once its delete is stored | The rules of aims 2 and 3 |
| 3 | A file every node wants takes discussion's room down to half on a real node, and no further | Aim 4: files against talk |
| 4 | **Generated, with a scale test.** One identity's 1,000 replies, 1,000 identities' reactions, a chain 2,000 deep and 5,000 replies under one, fed to one node beside members' replies: at most 10 pages a pull, the pending table within its bound, newcomers within their tenth, no member's reply displaced, and a round's database steps unchanged | The bounds of aim 4 |
| 5 | One post placed in two communities: two threads with their own replies, receipts and withdrawal; the post's delete takes it from both | Aim 6: Doc 25 G's sixth scenario |

**What they add to CI.** A few minutes of the Rust tests' parts between them, and the small world a few more on the runners the standing worlds use. That is against the direction of [the consolidation round](../42-p12-build-plan.md#consolidation-after-stage-6-decided-2026-12-27), which will have to carry them: they are new behaviour covered, and the round's target is met by how tests are built and grouped, not by leaving these out.

## Decisions asked

1. **The formal run at 250, with no run at 1,000** unless cost is found to grow with size. Recommended.
2. **The control without talk at 100 only,** and one at 250 only if the world at 250 misses a mark the pair at 100 met. Recommended: it saves 6 to 12 hours and keeps the comparison on one build and seed. The cost is that a difference which shows only at 250 is seen against stage 4.6's marks and a saved run, not against a control.
3. **One seed a world,** a second only for a mark within a tenth of its line. Recommended.
4. **How the two copies with nodes away are read.** The 48 hours without the author's and the founders' nodes carry aim 1's marks, since that is what the aim asks. The fifth of the nodes gone for good is a fault scenario: integrity judged, availability reported, nothing gated. Recommended; it is how fault scenarios have been read since 2026-12-14.
5. **Simulator-only settings in the node** for this harness, as stage 5.6 had: the event log's new events, and nodes of Mallory's that serve records the harness signed. Recommended. Nothing a built node does changes.
6. **One node's cost on the usual hardware.** Not in the campaign above. A generated month of a busy community's talk, taken in by one node on the single-board computer stage 5.6's part 11 used: minutes to run, and it says what talk costs the node most owners will have, in time, database size and writes. I'd add it, after the device check has ended and that machine is free. It needs the generator world C already needs.
