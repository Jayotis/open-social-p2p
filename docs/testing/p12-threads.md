# P12 stage 6.5: validating community threads and replies

**Status:** a plan, **accepted by the maintainer on 2026-12-27 with amendments,** which are in it ([what was decided](#decided-2026-12-27)). Nothing here has run. No mark is in force, and every number called provisional is a proposal until the exploratory worlds have sized it.

- **Authorized now:** the five tests, and the harness with its small world in CI. The harness and the simulator's instrumentation come forward as a draft PR for external review.
- **Not authorized yet:** the exploratory worlds, the formal runs, the measurement on a single-board computer, and stage 6.6.

The spec is [ADR 0049](../decisions/0049-community-threads-and-replies.md#65-the-measured-run); the scenarios are [Doc 25 G](../25-p12-5-thread-admission-and-nested-replies.md#p125g--simulation-and-validation)'s; the stage is [Doc 42](../42-p12-build-plan.md#stage-6--threads-and-nested-replies-docs-25-36-adr-0049)'s 6.5. Stages 6.1 to 6.4 are built, reviewed and merged (main at fc7cc56).

This file becomes the run's report, as `p12-standing.md` did: the marks are written into it after the exploratory worlds and before the formal runs, and the results follow.

## In short

**What is already shown.** Each rule of stage 6 has a test: 73 in the protocol crate and the store, and 29 with real nodes on the simulated network, in 17 files. They show that the rules give the right answer on two to six nodes, in the orders of arrival each test sets up.

**What isn't.** Nothing has yet run stage 6 as a community: dozens of nodes pulling from peers they choose themselves, for weeks, with people posting, answering, deleting and reading at once. So nothing is measured: how long a reply takes to get round, how long a delete takes, what a day of talk costs a node, whether files still arrive as they did, how long a newcomer waits for words.

**The campaign** is five new tests in CI, two of them on generated histories, four worlds, and one measurement on a single-board computer:

| | World | Size | What it's for |
| --- | --- | --- | --- |
| A | **Ordinary talk,** a quiet community and a busy one | 50 subscribers' nodes and 4 visitors', 45 test days | Aims 1, 2, 3, 5, 6 and 8, and what talk costs. The main world |
| A′ | **Three short copies of A:** the author's and every founder's node off; a fifth of the nodes gone for good; little room | 50 nodes, 2 to 5 days each | Talk without its author, what's still available after a loss, the horizon under pressure |
| C | **Hostile talk,** with its control | 20 honest nodes and Mallory's 3; the control is the 20 alone. 8 days each | Aim 4: floods, a thousand free identities, deep and wide trees |
| D | **At size:** stage 4.6's world with talk, at 100 beside a control without talk, and at 250 | 100 and 250 subscribers, 5 days | Aim 7; whether a node's cost grows with the community; and whether ordinary subscribers' replies get round, those few nodes list among them |
| E | **One node on a single-board computer** taking in a generated month of a busy community's talk | 1 node, minutes | What talk costs the node most owners will have. After the device checks, when that machine is free |

- **Every node stays online from the time it joins,** in every world. Two of A's short copies are otherwise and say so: one is the interruption aim 1 itself names, the other a fault scenario.
- **Rules are shown below the worlds.** That every node derives the same thread in any order of arrival, that nothing deleted is shown again, and that a flood stays inside its bounds are claims about any node. Tests that build thousands of cases carry those marks, as [the tiers adopted on 2026-12-19](README.md#which-tier-carries-a-mark) say, and the worlds confirm them in ordinary traffic. The worlds carry what only a community shows: how long things take, what's available, what it costs.
- **Twice over, once each.** A, A′ and C run once as exploratory worlds to size the provisional numbers. The marks are then written. A, A′, C and D then run once each as the formal runs, on a new seed.
- **About 16 to 30 hours of the desktop in all,** one world at a time, within 10 GiB of memory. The world at 250 is the heavy one: 6 to 12 hours and about 50 GB of disk while it runs. Everything else stays under 20 GB. These are estimates from stages 4.6 and 5.6 ([below](#what-it-takes)); a two-day trial of world A replaces them before anything long runs.
- **The formal run is at 250 subscribers, not 1,000,** and its control without talk runs at 100, not at 250. [Why](#why-250-and-not-1000).
- **One seed a world.** A second only where a numerical result lands near its line. An integrity mark that fails has failed, whatever another seed shows.
- **Today's distribution rules, as they are.** Today's rules are the ones the comparison of 2026-12-21 calls variant A. Neither experimental change to a node's list of peers is switched on in any world: variant D is experimental and not selected.
- **Not in it:** a second and third seed for every world, a world for dishonest placements, two closures made against each other, and anything stages 7, 10 and 12 own ([below](#not-in-this-campaign)).

What the maintainer decided on the plan is [at the end](#decided-2026-12-27).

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
- World A, [as specified below](#world-as-two-communities): newcomers join both communities over the first 32 days and react from their first hour. In the copy, Alice's node and every founder's node go off for 48 hours on day 20.
- Marked: every emoji reply signed within the day's limit is held by *95% of the subscribers online within 1 hour*, with the founders' nodes on and off. No node holds a text reply whose author had no valid voucher at its signed date: zero. No record that approves anything is made: zero.
- Marked: from the hour her first voucher reaches her node, a newcomer's text replies are held by *95% within 1 hour*.
- Both delivery marks are read with [who lists the author's node](#replies-from-nodes-that-few-others-list): a newcomer's node is the likeliest to be on nobody's list.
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
- World A restarts two nodes a day, as stage 5.6's part 9 does, and closes and reopens threads as [its workload](#world-as-two-communities) says.
- **Agreement is judged between nodes that hold the same relevant evidence.** For a reply, that is: the reply, every reply above it up to the post, any delete of one of them, the thread's placements and withdrawals, its closures and reopenings, and the vouchers the reply names. Two nodes that don't hold the same of these aren't compared: that one has heard something the other hasn't is propagation, measured below, and no disagreement.
- Marked, agreement: at each day's end, for every reply and every pair of nodes holding the same relevant evidence, both give the same answer on whether the reply is kept, what it's under, its thread, whether its text is there, and whether the thread is closed now: zero disagreements.
- Marked, closing: **a closure restricts replies during its closed interval, and no others.** On every node that holds a thread's closures and reopenings, no reply is kept whose signed date falls from a closure's date up to its reopening's (or after a closure with no reopening): zero. Every reply the node holds that is dated before a closure, or from a reopening on, is kept: zero let go for the closure.
- **Propagation is measured apart,** and no agreement mark rests on it. Reported for each kind of record (a reply, a delete, a closure, a reopening): minutes to reach half and 95% of the online subscribers with room for it, and the share after 1, 6 and 24 hours. Marked: *95% within 1 hour* for a member's reply and for a closure, read with [who lists the author's node](#replies-from-nodes-that-few-others-list).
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
- World C: one community of 20 honest nodes with [world A's busy workload](#world-as-two-communities), and Mallory's three nodes, 23 in all. Two calm days; then a day each of one identity signing *1,000 replies*, *1,000 free identities signing 10 emoji replies each*, a chain *2,000 deep*, and *5,000 replies under one reply*; then two days after. The control is the same seed and the same 20 nodes, without Mallory's three.
- Marked: no honest node lets a member's reply, a file or a copy go to make room for a newcomer's reply past the newcomers' tenth: zero, from the event each removal logs. (Wording corrected with the harness, 2026-12-28. As first written it left out "past the newcomers' tenth", and so asked for more than the rule: newcomers' replies are sure of a tenth of discussion's half, and inside it a newcomer's reply takes room as a member's does, [6.0d](../decisions/0049-community-threads-and-replies.md). What goes for a newcomer's reply inside the tenth is reported.)
- Marked: every member's reply reaches *95% within 1 hour*, as under aim 1, on the hostile days too. Every new post's file reaches 95% of the subscribers within 6 hours, stage 4.6's mark, as in the control.
- Marked: no community is paused. Essential bytes at each day's end are the control's, to the byte, on nodes that hold the same essential records.
- Marked: no day's work is credited for carrying a record no member stands behind: zero, judged by stage 5.6's judge. Mallory's three nodes serving each other's identities earn no voucher.
- Marked: no honest node's round runs past its 3 minutes, no pull reads more than 10 pages of a list or of a path, and the pending table stays within 200 a community and 1,000 a node.
- Marked: what Mallory's identities hold on an honest node is within a tenth of discussion's half once anything else wants the room. With its other side, that the newcomers are sure of that tenth and take it back from members' replies that borrowed it, this is a mark a node test holds: a run's files can't establish it ([the newcomers' tenth](#the-newcomers-tenth-a-mark-a-node-test-holds)).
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
- **A placement is confirmed by two eligible, independent witnesses, and by nothing less.** Eligible: a recognized member at the placement's date, whose node took the placement within 24 hours of that date and had read its peers' lists to their end. Independent: neither the author nor the sponsor, and two different members.
- Marked, integrity: no node counts a placement as confirmed without two receipts from two such witnesses: zero. Every node holding the same receipts gives the same answer for a placement: zero disagreements.
- Marked, delivery: of the placements by an author with authority at their date for which two eligible independent witnesses were online, each is confirmed on *95% of the online nodes within 24 hours*, and none stops being shown.
- A placement that had fewer than two such witnesses stays unconfirmed, which is the rule's answer and no miss. Each is counted and named with how many witnesses it had, and the delivery mark reads inconclusive for it.
- **Who could have witnessed a placement is judged apart from the receipts that were signed** (corrected after the external review, 2026-12-28). Two eligible members whose nodes took the placement in time and who signed nothing are a miss of the delivery mark, not something it leaves out.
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
- World D is stage 4.6's world as its validation at 100 and 250 ran it: 5 days, every node's upload capped at 20 Mbit/s, files of 4 MiB, every node online. It runs on **today's distribution rules** (variant A of the comparison of 2026-12-21). Neither experimental change to a node's list of peers is switched on: main has neither, and the harness doesn't bring one in.
- With talk: per 100 subscribers a day *300 replies*, by the same mix as [world A's busy community](#world-as-two-communities). The replies' authors are drawn from every subscriber, not from the posts' authors: members write text, newcomers react.
- It runs three times: at 100 with talk, at 100 without (the control: the same build and seed, no replies, reactions or reading), and at 250 with talk.
- Marked, at 100 and at 250: from day 3, every new post's file is held within 6 hours by 95% of the subscribers online for them. No file is lost. Failed asks average at most 1,100 a subscriber a day. These are stage 4.6's marks as written.
- Marked, at 100: the median and 90th percentile of the time a new post takes to reach 95% are *within 10% or 15 minutes of the control's, whichever is larger*, the measure stage 4.6 used for its own comparisons.
- Marked: no day's work wrongly credited: zero.
- **Ordinary subscribers' replies, at both sizes:** measured and judged as [the next section](#replies-from-nodes-that-few-others-list) says.
- Reported: hours to membership and to the first voucher against the control; what a node holds of files and of talk at the end; at 250, the same figures beside the saved run of today's rules at 250 ([variant A](p12-hosting.md#todays-rules-at-250-for-eight-days-variant-a-2026-12-25)), which is a reference and not a control: it's an earlier build, without the asker rule, and 8 days.
- **A control at 250 is not in the campaign.** It would double the heaviest run. It runs only if the world at 250 misses a mark the pair at 100 met, since then size is the question and only a control at that size answers it.

#### Replies from nodes that few others list

**The known problem.** Records travel by pulls only, so what Kim writes leaves her node only when a node that has hers on its list of the community's peers pulls from it. Under today's rules at 250 subscribers, 94 of 250 were on 5 lists or fewer after 8 days, and of 50 notes by subscribers who aren't authors, 22 didn't get round: 14 reached nobody ([variant A](p12-hosting.md#todays-rules-at-250-for-eight-days-variant-a-2026-12-25)). It is recorded in Doc 43 as a defect of peer retention, with two experimental changes drafted and neither selected. A reply is a record like any other, so replies will meet it. Stage 6.5 must not mistake that for a fault of stage 6, nor a fault of stage 6 for that.

**What is recorded,** in world D at both sizes and in the control, and in worlds A and C too:

- **Each hour, for every node:** how many other online nodes have it on their list of the community's peers (the lists it is on), and how many it has on its own.
- **For every reply and reaction, when it's signed:** the lists its author's node is on.
- **For every pull of discussion:** who asked whom, which replies the answerer held and the asker lacked, and for each of those what became of it: taken, or not taken with the reason (no room, older than the horizon, the day's limit, its parent waiting, refused).
- **In the control,** which has no replies: the same subscribers each write one text note, as variant A's world had them do, so that what today's lists do to an ordinary subscriber's record is seen without stage 6 in it. Both runs have the same text posts placed, so the pair differs in the replies alone, and the notes are counted apart from stage 4.6's own announcements of its posts' files (2026-12-28).

**How delivery is read.**

- **Reported, by the lists the author's node was on** (none, 1 or 2, 3 to 5, more than 5): how many replies there were, the share of online subscribers each reached after 1, 6 and 24 hours, and how many reached nobody. The same for replies taken in by nodes that are themselves on few lists, since they still pull.
- **Marked, stage 6's own part: a reply offered is a reply taken.** For every pull in which the answerer held a reply the asker lacked, the asker holds it within *2 rounds*, or logged one of the reasons above: zero without a reason. This doesn't depend on who lists whom. A miss here is a stage 6 regression.
- **Marked, delivery as aims 1 and 2 give it:** *95% of the online subscribers within 1 hour*. The mark is judged on every reply, whoever wrote it, and a miss stays a miss.
- **Each miss is put down to one of two causes from the records above.** Where no online node that lacked the reply pulled from a holder in that hour, the lists kept it in: the known problem, counted under it and compared with the control's notes from nodes on as many lists. Where such pulls were made and the reply wasn't taken without a stated reason, it is stage 6's. A miss with both is counted under both.
- **Not done:** no rule about lists is changed, tuned or switched on to make a delivery mark pass.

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

## World A's two communities

Two communities on nodes of their own, 25 subscribers each, named as stage 5.6's part 1 named them. That part is [to be measured again with real posts by members of every kind](p12-standing.md#part-1-a-quiet-community-and-a-busy-one-aims-1-2-4-and-8) once stage 6 exists, and world A is where. Every figure in *italics* is provisional.

**The same in both.**

- **Who is there.** Founded on day 0 with 14 founding members, Alice among the founders, as part 1's were. Two of them are Writers. 2 more subscribers join on day 0, and 8 newcomers one at a time on days 4, 8 and so on to day 32, each through a member's contact picked by the seed. Ken joins on day 35. Nobody leaves.
- **Who posts.** A Writer places four posts in five, and a subscriber a member sponsors places the fifth. One Writer resigns on day 25.
- **Who answers.** A reply's author is picked by the seed among the subscribers online. She answers something her own node shows her at that moment, so nobody answers what hasn't reached her. Members write text. Newcomers react with emoji until one member's node has vouched for theirs, then write text as well.
- **Where a reply goes.** To the post or to another reply, by the shares below. The reply answered is picked among the thread's last 20, so chains grow from the newest talk.
- **When.** At times spread evenly over the day by the seed. Every node is online, and 2 nodes a day restart in the middle of a round.
- **Reading.** From day 30, each owner opens one thread older than her node's horizon a week. Four visitors, on nodes of their own subscribed to nothing, read each community once a day from a node the seed picks, and open one thread there.

**What differs.**

| | Philosophy, quiet | Film, busy |
| --- | --- | --- |
| **Posts placed a day** | *2*, text of 200 bytes to 4 KiB | *10*: 4 of text and 6 with a file of 2 MiB, as in part 1 |
| **Text replies a day,** all members together | *10* | *300* |
| **A text reply's length** | *200 to 1,000 bytes* | *50 to 4,000 bytes, 300 at the median* |
| **Reactions a day, each newcomer** | *1* | *5* |
| **Answering the post, or another reply** | *7 in 10 the post* | *half and half* |
| **Where the replies go** | spread over the last 3 days' threads, so many threads have one reply or none | *a third of a day's replies go to one thread of that day*; the rest are spread over the last 3 days' threads |
| **Replies taken back by their author** within a day | *1 in 30* | *3 in 100* |
| **Posts deleted by their author** | one, on day 20 | *one a week* |
| **Posts withdrawn, and placed again 2 days later** | one, on day 12 | *one a week* |
| **Threads closed** | one, on day 15, reopened on day 22 | *one a week*; every second one is reopened after 2 days |
| **Over the 45 days** | about 90 posts and 450 replies | about 450 posts and 13,500 replies |

**What each is for.** Film has the "thousands of replies" Doc 42 asks for, threads both wide and deep, and a member near enough to her day's hundred to show the limit at work. Philosophy shows what a community where little is said gives a newcomer's node to do, and whether a lone reply to a three-day-old post gets round as well as one in a crowd. Nobody makes activity in Philosophy to help it pass: if it misses where Film meets a mark, that is a finding for the maintainer, as in part 1.

**The copies** start from world A's nodes as they stand at the start of a day:

- **Author and founders off** (from day 20, 2 days): Alice's node and every founder's node stop for 48 hours and come back. A newcomer's node carries Alice's delete of a post while hers is off.
- **A fifth gone** (from day 30, 3 days): 5 nodes of each community, picked by the seed and no founder among them, unsubscribe and don't come back.
- **Little room** (from day 30, 5 days): every subscriber's budget is set so that the last 30 days of talk are about *three times* discussion's half, and one post's file is then wanted by every node.

## Measured in every world

Doc 25 G's list, and ADR 0049's "measured alongside". Reported for each world, by day:

- **A reply's cost:** bytes a node receives and stores for a new text reply and for a reaction, lists included.
- **Getting round:** minutes for a reply to reach half and 95% of the subscribers online, and [who lists its author's node](#replies-from-nodes-that-few-others-list).
- **A node's work:** processor time and wall time a round; rounds cut short; pulls that timed out.
- **A node's store:** bytes of records, discussion, tombstones and files against its budget; the database's size against the signed size of what it holds, which is the first of the [scaling concerns](p12-standing.md#scaling-concerns-outstanding-before-the-public-alpha) already recorded.
- **The run itself:** wall time, processor time, the process's most memory, disk at the most.

**The check that the machine kept up.** The eight-day worlds at 250, variants A and D, found pulls timing out once the simulator needed about 2,000 seconds of processor time for an hour of test clock. A day on which more than *2%* of pulls time out has its time marks read as inconclusive, and the report says so. It is counted as it reads: every pull a node makes of a peer, and every one of them that stops on a wait that ran out (the connection's or a request's), added up over the day's nodes. Pulls that fail otherwise (a busy peer, a refusal, a connection that broke) say nothing of the machine: the report gives them beside the others, and they aren't part of the check.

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
| C, hostile, and its control | 23 and 20, 8 each | 1 to 2 h together | 5 to 15 h | 2 to 4 GiB | 2 GB each |
| D at 100, with talk and without | 100, 5, twice | 1.5 to 3 h each | 5 to 15 h each | 2 to 4 GiB | 17 to 20 GB each |
| D at 250, with talk | 250, 5 | 6 to 12 h | 50 to 120 h | 6 to 10 GiB | 45 to 55 GB |
| E, one node on a single-board computer | 1 node, a generated month | minutes | | under 1 GiB | under 1 GB |

- **Exploratory round** (A, A′, C): 3 to 5 hours.
- **Formal round** (A, A′, C, D at 100 twice, D at 250): 13 to 25 hours.
- **The whole campaign: about 16 to 30 hours of the desktop,** one world at a time, and some 100 to 220 hours of processor time. Memory stays within 10 GiB of 31.
- **Disk.** The partition the runs use has 98 GB free today. The world at 250 needs about 50 GB while it runs, and nothing else may be building or running beside it. Each world's homes are removed once its report is made and its logs are kept, as before; the guard that stops a run at 6 GB free stays as it is.
- **A size trial first:** world A for two test days, a few minutes, which gives a node's cost a day with talk and replaces these estimates. If the formal round would pass 36 hours, the maintainer chooses fewer days or fewer worlds, never a changed mark.
- **Before any of it, the harness.** A command in `osp-sim` beside `osp-standing`, reusing its event log, its judge of credited work, its copies of a world and its report table. New in it: owners who place, reply, react, delete and read; the comparison of every pair of nodes; and Mallory's generated records. New in the node, for the simulator only: the events above. It is most of the work of 6.5, and none of it is started.

## Why 250 and not 1,000

ADR 0049 asks for "one formal run" and doesn't give its size. It is 250, approved by the maintainer on 2026-12-27, for these reasons.

- **What stage 6 adds to a node is bounded by the node's own limits and room,** not by how many subscribe: a hundred replies a member a day, a tenth for newcomers, half the room for talk. The question a larger run answers is whether a node's cost grows with the community. D at 100 and at 250 answers that first, in about half the time and a third of the disk.
- **File distribution at 1,000 was measured in stage 4.6** and its code isn't changed. The maintainer's rule from that acceptance: no run at 1,000 again without a material regression.
- **A run at 1,000 doesn't fit as things are.** Stage 4.6's took 12 hours and 161 GB without talk. The partition has 98 GB free.
- **What would change my mind:** a node's processor time a round, or its bytes a day, growing from 100 to 250 by more than the subscribers do. Then cost depends on size, 250 doesn't bound it, and I'd bring a run at 1,000 to the maintainer with what it needs.

## Not in this campaign

- **Three seeds a world.** One seed each. A numerical result that lands within a tenth of its line is run once more on a second seed before it's read. An integrity mark that fails has failed, whatever a second seed shows. Stage 5.6 planned 66 runs and its findings came from the first of each.
- **A world for dishonest placements** ([aim 6](#aim-6-a-placement-legitimately-made-stands)).
- **Two closures made against each other.** Deferred by the maintainer; named in the report.
- **A moderator's removal, restrictions, appeals:** stage 10. **Roster anchors and old voucher chains:** stage 7.3. **Deleted text coming back after a tombstone is let go:** counted here, closed in stage 12.2.
- **A voucher past its 60 days.** Covered by store tests; a world would need more than 60 days for one case.
- **Routine outages and prolonged time offline.** Nodes stay online once joined ([the permanent assumption](README.md#nodes-stay-online)). The copy with Alice's and the founders' nodes off for 48 hours is an ordinary interruption and the one aim 1 names, so it carries aim 1's marks. The copy that loses a fifth of its nodes for good is the fault each stage must test: its integrity marks are judged, and what stays available is reported and gates nothing. No node is away for weeks in any world.
- **Processor time as a mark.** Reported, not judged, as the maintainer decided for stage 5.6. Only the bound on a round is a mark.

## The harness as built (2026-12-28)

**Where it is.** `osp-sim::threads`: the world (`world.rs`), what it reads off each node (`seen.rs`), Mallory's nodes and their flood (`hostile.rs`), the judge (`marks.rs`) and a world beside its control (`compare.rs`); the program `osp-threads`; and the three small worlds CI runs, `osp-sim/tests/threads_small.rs`, `threads_over.rs` and `threads_hostile.rs`. What it needs of the node is behind the simulator's feature (`sim`): a built node has none of it.

**What a run writes, and how it's judged.** Each node's event log, what left its discussions and why, a line an hour (who it lists, what it holds, its horizon) and a line a day (every thread as the node shows it: which replies it holds, shows, shows as deleted, and whether it says part isn't kept). Beside them, what the harness did and every record it saw. The judge reads those files and nothing else, so a report can be made again from a saved run, and a changed file shows what a mark notices. Each mark is an integrity mark or a delivery mark and gets one of three verdicts: met, missed, or not judged (nothing in the run for it to judge, which is no success).

```sh
osp-threads a --seed 1 --dir runs/a                       # world A, 45 test days
osp-threads a --seed 1 --dir runs/a2 --days 2 --everyone  # the size trial: two days, all 50 subscribers from day 0
osp-threads copy --from runs/a --day 30 --change little-room --days 5 --dir runs/a-little-room
osp-threads report --dir runs/a --search-homes            # the report again, from the files
```

**Built:** world A (two communities, the workloads above) and its three copies; world C with its control, and the two side by side (below); world D, as talk laid over stage 4.6's world (below). World E is a measurement, not a world. No world has been run but the three small ones.

**World D as built.** Stage 4.6's world runs as it did, its files, its marks and its report untouched, and the talk is laid over it: the threads harness is lent a second handle on each running node, writes through it, and reads the same lines off it an hour and a day as in world A, into `threads/` inside the run's folder. One judge reads both worlds' files, so `osp-threads report --dir runs/d100/threads` makes world D's threads report again.

```sh
osp-hosting growth --dir runs/d100  --subscribers 100 --days 5 --upload-mbps 20 --file-mib 4 --founding-members 4 --seed 1 --threads talk
osp-hosting growth --dir runs/d100c --subscribers 100 --days 5 --upload-mbps 20 --file-mib 4 --founding-members 4 --seed 1 --threads control
```

- **With talk,** each day Alice places 4 posts and every subscriber's node writes 3 replies to them, spread over the day's rounds: words where its owner may write, a reaction where she may not.
- **The control** has the same 4 posts placed a day and no replies. The posts are drawn from a seed of their own, which nothing else draws from, so both runs place them in the same rounds at the same sizes. Each member writes one text note, stage 4.6's kind of record, once: every node tries at one round a day until its owner's note is written, so the founding members write on their first day and a newcomer on the first day her node counts her a member at her round. What a node refused is in the harness's file as not done.
- **Two kinds of note are counted apart.** The members' comparison notes are the ones the harness had written; the report gives their delivery by the lists their authors' nodes were on, in a table of their own beside the replies'. Stage 4.6's own announcements of Alice's files are the same kind of record, are in both runs, and have a row of their own.
- **Without `--threads`** the world is stage 4.6's as before, to the byte of its settings.

Three things differ from the plan as written. **The maintainer accepted all three (2026-12-28).**

1. **The founding record names Alice a founder, in the talk and in the control.** Stage 4.6's founding record names members and no founder, and then nobody may place a post. Both worlds of the pair get the same record, so the pair still differs in talk alone, but neither is stage 4.6's world to the letter: a founder's node keeps no horizon.
2. **Alice alone places.** The plan gives world D no Writers. Her files still go out as stage 4.6's notes do, by the same schedule, so the file marks read the same records in both worlds.
3. **Only members can write the control's note.** The plan had "the same subscribers each write one text note". A node refuses a note from a subscriber who isn't a member, and before stage 6 a newcomer had no record of her own to send at all. So the control shows what the lists do to a member's record; for a newcomer's there is nothing to compare her reaction with, and a reaction that stays in on a little-listed newcomer's node is put down to the lists only by the pulls recorded around it.

**World C as built.** One community of 20 subscribers' nodes with Film's talk for 8 days, and Mallory's three nodes; the control is the same command with `--control`.

```sh
osp-threads c --seed 1 --dir runs/c
osp-threads c --seed 1 --dir runs/c-control --control
osp-threads compare --run runs/c --control runs/c-control
```

- **Mallory's nodes are endpoints the harness runs,** each in front of one founding member's node: the endpoint of the node test `community_flood`, moved into the simulator. It lists the flood with its true authors and dates, sends each reaction with its text when asked, and passes every other request on to the node behind it, so to a subscriber's node it is a peer that holds more than the others.
- **The flood** is reactions the harness signs with keys of its own, each identity with a declaration, each reaction dated in the minutes before it is first listed: on day 2 one identity's 1,000, on day 3 a thousand identities' ten each, on day 4 a chain 2,000 deep of which the deepest 300 are listed, on day 5 5,000 under one reply. They go in the newest thread that stands.
- **How subscribers' nodes meet them:** as each day starts, from day 2, every subscriber's node is given each of Mallory's nodes as a contact of the community, by the request the app sends for any contact. What the node then does with it is its own rules'.
- **Seven marks were added to the judge.** Four are for every world: no round past its 3 minutes, what waits within 200 a community and 1,000 a node (read after every round), no community paused, and stage 4.6's mark for a placed post's file (below). Three need Mallory's nodes: no pull reads more than 10 pages of a list or of a path (counted by Mallory's nodes, for each asker in each round); no node holds more than 10 reactions of one day by one of the flood's identities; and no work is noted for one of their records, no day credited to one or from Mallory's nodes, no voucher for or by one.
- **`compare`** puts each mark's verdict beside the control's, the records each world signed, and each day's figures over the subscribers' nodes: the median node's essential bytes and discussion bytes, a round's mean and longest time, records fetched and stored, the most that waited, and the bytes the nodes' pulls received in discussion's lists and paths and in the answers that carry records.

Four things differ from the plan as written. The maintainer accepted the first, the reuse of test 4's hostile endpoint for Mallory's nodes, and the correction to a node's database at shutdown (2026-12-28); the second and third are accepted with what is said under each.

1. **"Essential bytes are the control's, to the byte" is reported, not marked.** Two runs don't sign the same vouchers and receipts, so their essential bytes part ways for reasons that have nothing to do with Mallory. `compare` shows both columns by day.
2. **"Within a tenth once anything else wants the room" isn't judged from a run's files.** They don't say what a node's newcomers held at the moment a member's reply went. The report gives what each node holds of the flood at each day's end beside its tenth. It stays a mark, held by node tests ([the newcomers' tenth](#the-newcomers-tenth-a-mark-a-node-test-holds)). What a run's files do say is judged in every world: no member's reply and no copy of a file goes for a newcomer's reply past the tenth.
3. **Credited work is read from the nodes' own logs,** not by stage 5.6's judge, which follows each credited day to its evidence and needs its own world's description. Acceptable for exploration; not for a formal acceptance ([before formal acceptance](#before-formal-acceptance)).
4. **World C has no copies:** a copy doesn't start Mallory's nodes again.

**The third small world** (`osp-sim/tests/threads_hostile.rs`) is world C at CI's size: seven subscribers' nodes for three test days, two of Mallory's with a tenth of each flood on the second day, and its control, about three and a half minutes. It checks that Mallory's nodes are met and asked, that the flood is counted as the harness made it (1,800 reactions), that the three marks that read it are reached and each notices a fault planted for it (an eleventh page, more than ten of one identity's day, a voucher for one of the flood's identities), that the three marks for every world each notice theirs, that the file's mark is measured with Mallory's nodes and in the control and notices a file that came seven hours late, that what the pulls received was taken, that the control has none of the flood and misses no integrity mark, and that the comparison is made.

**The second small world** (`osp-sim/tests/threads_over.rs`) is stage 4.6's world at 12 subscribers for two test days, once with talk and once as the control, about a minute and a half. It checks that the layer writes what it says (4 placements a day, words from members and reactions from newcomers, each reply a record; in the control no reply, the same posts placed on the same days at the same sizes, and one note a member, counted apart from stage 4.6's announcements), that both reports are written and no integrity mark is missed, and that stage 4.6's own report and saved figures are still made.

**The small world** (`threads_small.rs`) is one community of seven subscribers' nodes and a visitor's for two test days, then two one-day copies (the founders' nodes off for 4 hours; little room): about a minute and a half on a desktop, on the runners the standing worlds use. It checks the harness, not the node:

- every count against the records: replies written and reply records, placements signed and placement records, what was taken back and delete records;
- each of the 34 marks' verdicts in the honest world: 25 met and 9 with nothing to judge there (three of them world C's);
- for each mark, a change made to a copy of the run's files that the mark must notice and no other mark may: 22 changes: 21 with one fault each (a deleted reply's words shown, a reply kept that is dated inside a closure, a placement called confirmed on one receipt, a placement the members' nodes held that nobody witnessed, copies of files let go for a newcomer's reply past the tenth, a file that came seven hours late, a line missing from an event log, a visitor's identity in a subscriber's home, and so on), and one that no mark may notice (receipts that a node's notes say left it before it is first seen calling their placement confirmed);
- the figures reported beside the marks: with room for every record the shares over all the subscribers there are the marks' own; in the little-room copy they are lower; each community's newcomers and first vouchers add up; what the pulls received was taken;
- that every mark was reached but two no world this small can reach, a newcomer's words (a voucher takes days) and a reply let go outside a closure's dates, and world C's three, which the third small world reaches.

**What building it corrected in this plan:**

1. **Aim 4's room mark** asked for more than the rule (see the mark, above). The node's reason for letting a reply go now tells a newcomer's reply inside the tenth from one past it, and only the second is judged.
2. **The Writer who resigns** is a member a founder recognizes the day before, who accepts. A Writer the founding record names holds no recognition to give up, and her node refuses to resign.
3. **"Behind" is judged by the room a node hasn't tried.** A node is rightly behind, and says so, in four cases, which the judge counts apart: its records leave under 1 KiB of its room once the replies that could give way are taken off; less than a tenth of its room could be made, which a node waits for before it starts its lists over; it has started them over with that much room, or within a tenth of it, and a record still found none; or it fell behind in the round before the hour's line, and tries its room as its next round begins (the world notes whether each node was behind before its last round). An hour behind outside those four is a miss. The replies that could give way are added up from the replies a node holds, not taken from the node's totals. The room it last tried with is the node's own figure.
4. **"Confirmed" is judged the day a node first says so.** A node goes on calling a placement confirmed after it lets receipts go for room; those days are counted and reported. With a line a day, the first line that says so can come after a receipt went: a node built for the simulator notes each receipt that leaves it, and the judge counts with the receipts held those that left before the line.
5. **A copy begins with a line of what each node held,** so what leaves during its first day is read against it.

### Corrected after the external review (2026-12-28)

The review of the harness asked for eight corrections. Each is in the judge or the worlds now, and each new judgment has a fault planted for it in a small world.

1. **A placement's chance of being confirmed is judged apart from the receipts signed.** The judge used to count a placement's witnesses from the receipts in the run, so a placement nobody signed for read as "fewer than two witnesses" and was left out. It now asks who could have witnessed it: a recognized member at the placement's date (a founding member, or one the run holds vouchers for from two issuers, each valid then), neither its author nor its sponsor, whose node took the placement within 24 hours of that date and was there when it did; and anyone who did sign an eligible receipt. With two of them the placement is judged, and with fewer than two receipts it is a miss that names them. With fewer than two of them it stays unconfirmed by the rule, as before. One case is still left out and counted: a placement its author withdrew, or whose post she deleted, within the 24 hours with fewer than two receipts signed. Not read from a run's files: whether a member's node had read its peers' lists to their end, which a node requires before it signs. A member whose node was behind therefore counts as able, and a miss names the members so its reader can tell.
2. **Delivery to everyone a record was for is reported beside the marks.** The delivery marks are judged over the nodes that could hold a record: a node that said it had no room for it is left out. That stays as accepted. Beside it, every table of the report now gives the share over all the subscribers there when the record was signed, with those nodes counted as not reached, and a table gives each marked kind of record both ways: how many reached 95% of the nodes that could hold them within the hour, and how many reached 95% of all.
3. **First vouchers are each community's own.** For Philosophy and for Film apart: the newcomers, how many got a first voucher and after how many days, and how many no voucher names by the run's end, with how long they had been there.
4. **World D's two runs have the same placed posts, and its notes are told apart** ([World D as built](#the-harness-as-built-2026-12-28)).
5. **Copies of files are checked as members' replies are.** A new integrity mark: no copy of a file is let go for a newcomer's reply once the newcomers' replies fill their tenth. The newcomers' own guarantee is a mark a node test holds (below).
6. **What a node's pulls receive is taken, lists included, and a placed post's file has its mark.** A node built for the simulator counts the bytes of its peers' answers by what was asked for: pages of discussion's list, of the other lists, of paths, of opened threads, and the answers that carry records, with the replies among them. The report gives them by day with the lists' bytes for each reply received, and `compare` puts them beside the control's. Stage 4.6's mark for a new post's file, 95% of the subscribers within 6 hours, is judged in every world for each post with a file that the world places, from the placement's signed date and from each node's log of the files it fetched. It leaves out a post whose placement was never confirmed (the placements' mark has it) and one its author took back within the 6 hours.
7. **Credited work** ([before formal acceptance](#before-formal-acceptance)).
8. **The little-room copy's integrity marks are ordinary assertions again.** The small world's test asserted every integrity mark in that copy but two: "behind", and "a reply offered is a reply taken". What was behind their misses is corrected, in the node (#642) and in the harness ([what the small worlds showed](#what-the-small-worlds-showed)). The copy now asserts every integrity mark, and that its nodes were behind for reasons the judge can account for.

### Corrected after the exploratory round (2026-12-29)

The exploratory round missed two integrity marks in world A that weren't the node's doing, and the external reviewer confirmed both causes. Each is corrected here, and each correction has a fault planted for it in the small world. The round's own verdicts stay as they were given: a run judged again is written elsewhere (`osp-threads report --dir … --to …`), never over the report it was first given.

1. **The node's log says what becomes of a reply a round looks at again** (`Retried`). A reply whose voucher isn't walked yet, or whose thread isn't shown yet, waits. The round looks at it again once the walk has decided or the thread is shown, and stores it, doesn't hold it, or leaves it waiting for something else. The node logged what became of a reply that a newly arrived record woke, and nothing for one the round took up, so the log of a node that joins said "waiting" and nothing after. Every way out of waiting has a line now: woken, looked at again, waited out its 20 minutes, or let go while it waited. The event is written by the simulator's build only, as the others are.
2. **A retry that waits on is a reply that waits.** The judge read any line for a waiting reply as its wait ended. A reply woken or looked at again and left waiting for something else stays waiting in the judge, from when it first came, and what becomes of it is still owed: a line that says, or a miss.
3. **Stored in the end isn't stored in time** (corrected after the external review, 2026-12-29). A reply that waits has its 20 minutes and two rounds. Stored within them, it is taken. Stored after them, it misses the mark, unless the node's log said by then why the wait ended: it let the reply go while it waited, and what was stored is the reply come again. The first version of this correction counted a reply stored late as taken and only named it apart in the table of what became of replies; the reviewer's ruling is that eventual storage after the permitted wait, with no qualifying explanation by the deadline, is a miss.
4. **A post shown on a placement that was never confirmed may stop being shown, at 72 hours.** The plan's mark is for placements two eligible witnesses could have confirmed; the judge applied it to every post a node showed, so it read the rule of [ADR 0049, 6.1](../decisions/0049-community-threads-and-replies.md#61-placements-and-receipts) as a fault. "A post a node shows doesn't stop being shown but by its author" is now judged on the posts a node held two eligible receipts for. The 72 hours are kept, as a mark of their own: **a post shown on a placement the node never held two eligible receipts for stops being shown 72 hours after the placement's date, not before and not later.** That makes 34 marks; in the small honest world, two days long, the new one has nothing to judge.

**World A's saved files, judged again by the corrected judge and written beside its report** (the report and the verdicts it was given on the day are untouched):

| Mark | As judged on the day | Judged again |
| --- | --- | --- |
| A post a node shows on a confirmed placement doesn't stop being shown but by its author | Missed, 2 of 29,950 | Met, 0 of 29,944 |
| An unconfirmed placement's post stops being shown at 72 hours (new) | – | Met, 2 of 2: the two posts above, each stopped at its 72 hours |
| A reply offered is a reply taken | Missed, 1,787 of 372,597 | Missed, 1,800 of 372,597 |

Every other mark is as it was: 26 met, 6 with nothing to judge, 2 missed. The saved logs were written before the new line, so "a reply offered is a reply taken" stays missed, and by thirteen more: replies that a newly arrived record woke and left waiting for something else, with no line after. The judge as it was counted those as taken. No reply in the saved files of worlds A and C or of the little-room copy was stored after its 20 minutes and two rounds, so the rule of point 3 leaves all three readings as they were: 1,800 of 372,597 in world A, 58 of 448,359 in world C, 476 of 72,998 in the little-room copy.

**Corrected after the second review (2026-12-28): the check that the machine kept up.** The plan's check is "more than 2% of pulls time out" on a day. The judge had taken, for each node, its failed pulls divided by its rounds, and the median of that over the nodes. That is neither a share of the pulls nor of the timeouts: a node makes several pulls a round, a pull refused by a busy peer counted as a timeout does, and the median hid a few nodes that timed out all day. A node's round now counts the pulls it made of its peers and, among those that failed, the ones that stopped on a wait that ran out (`Pulled::pulls`, `timed_out`; two counters, nothing a node does is changed). The judge adds both up over the day's nodes and applies the 2%. The report gives each day's pulls made, timed out and their share, and those that failed otherwise in a column of their own.

- `community_pull_counts` (node): a peer that answers, one that refuses, one that never answers a request and one that is off the network are each one pull; the second failed and didn't time out, the last two timed out.
- `the_machine_kept_up_unless_two_in_a_hundred_pulls_timed_out` (judge): a day the old measure threw out for busy peers is kept, with its failures still counted; a day it passed while two nodes of seven timed out on a fifth of their pulls is not; 20 of 1,000 is within the 2% and 21 isn't.
- The small world plants both in a run's files: a tenth of every node's pulls failed otherwise leaves every verdict as it was, and the same failures as timeouts on the second day take that day out and leave the first.

One limit, as counted: a pull of a peer that is switched off stops on a wait too. In the small world's copy with the founders' nodes off that was 20 of 8,890 pulls (0.2%), since a peer that didn't answer isn't asked again for an hour; the small world itself had none in 17,319. A world with many nodes off at once could pass 2% for that reason, and its report gives the day's figures to tell.

**The storage rule the marks follow,** as the maintainer stated it (2026-12-28): newcomers are guaranteed their tenth of discussion's half. Members may borrow unused space, and newcomers may reclaim that allocation. Beyond the tenth, newcomers must not displace members or files. Pending discussion records count against the appropriate newcomer allocation. The owner's own replies remain protected.

#### The newcomers' tenth: a mark a node test holds

A run's files say what left a node and why. They don't say what its newcomers held at the moment a reply was refused or taken, so they can show that nothing of a member's and no copy of a file went for a newcomer's reply past the tenth, and can't show the guarantee itself. That part is a mark held by node tests, and it has to be met before a formal acceptance like any other:

- **Held at the store today:** past the tenth a newcomer's reply takes the place of a newcomer's only, and inside it a newcomer's reply takes room as a member's does, so the newcomers get their tenth back from members' replies that borrowed it (`newcomers_are_sure_of_a_tenth_and_one_who_floods_loses_its_own_first`, `what_goes_for_room_is_noted_with_why_and_what_stays_isnt`).
- **Held on a node, through its own budget** (#642): with discussion's half full of members' replies, newcomers' replies come in up to the tenth and no further, nothing of a member's and no copy of a file goes for one past it, and replies that wait for what they name are counted in the newcomers' part (`community_little_room`, third part, and `what_waits_past_the_newcomers_tenth_goes_before_a_members_reply`). The node test `community_flood` holds the bound from above under a flood.

#### Before formal acceptance

- **Credited work is verified independently.** The judge reads what each node logged of work noted and days credited, which is the node's own account. The maintainer accepted that for exploration (2026-12-28). Before a formal acceptance, the plan's mark, no day's work credited for a record no member stands behind, is to be established by something that doesn't take the node's word: stage 5.6's judge, which follows each credited day to its evidence, run on these worlds' files where its world's description can be written for them, and a check of its own where it can't.
- **The newcomers' tenth** is held on a node by a node test (above).

**Accepted by the maintainer as built (2026-12-28):** Alice as founder in both of world D's runs; Alice alone placing its posts; the control's notes written by members only; test 4's hostile endpoint reused for Mallory's nodes; the correction to a node's database at shutdown; essential bytes reported beside the control's, not marked. Stage 5.6's world copies its homes after stopping its nodes in the same way and hasn't shown the fault: that stays in the backlog.

**What the small worlds show for the new figures** (CI's size, no measured result):

- In the small world and in the hostile one every node had room for every record, so both shares are the same and every marked record reached 95% of all the subscribers there within the hour. In the little-room copy the two part: every member's reply judged reached 95% of the nodes that could hold it, and none reached 95% of all the nodes it was for (11 of 11 against 0 of 13 in one run); a member's reply was on 100% of the first after an hour and on 64% of the second.
- No placement that two members could have witnessed went unwitnessed in any of the three. One, withdrawn at once by its author, reached no member's node and stays unconfirmed by the rule.
- No newcomer got a voucher in two test days in the small world (2 of 2 never); one of two did in the hostile world's three.
- The pair of world D placed the same 8 posts over its two days; the control's 4 notes and stage 4.6's 40 announcements are counted apart.
- A placed post's file was on 95% of the subscribers within about a tenth of an hour: 1 judged in the small world, 3 in the hostile world and in its control.
- Lists are most of what a node receives. In the small world a day's pulls brought about 0.8 to 1.2 MiB of discussion's lists over the seven nodes and 3.4 to 3.8 MiB of the other lists, against 0.5 to 0.9 MiB of answers with records; for each reply received, about 5 KiB of discussion's lists beside a record of about 500 bytes. On the hostile world's flood day the nodes received 20 MiB of discussion's lists and paths and 14 MiB of records, against 1.2 and 0.8 in the control.

### What the small worlds showed

The little-room copy is seven nodes for one test day with far less room than their community's records want. When the harness was first built it showed three things about such a node. The maintainer authorized their investigation and correction (2026-12-28). Each cause was shown by a node test that fails on the code as it was, and the corrections are in [#642](https://github.com/Jayotis/open-social-p2p/pull/642), brought forward for review ([ADR 0049, "Room, clarified"](../decisions/0049-community-threads-and-replies.md#room-clarified-and-what-a-flood-on-a-small-node-found-2026-12-28)). The figures are from single runs at CI's size, before and after, and are no measured result.

| What the copy showed | What was behind it | Before | After |
| --- | --- | --- | --- |
| A node let the same replies go again and again | The horizon went back as soon as a tenth of a small room was free. What was refused was fetched again from every peer each time the lists started over | Replies went about 2,800 times, about 2,600 of them a reply that had gone before, one up to 50 times. Horizons moved on after about 95 rounds and back after about 75 | 155 times, 12 of them a reply that had gone before, none more than twice. On after 14 rounds, back after 1 |
| A node full of its owner's replies fetched everything and kept nothing | The node counted as room that could be given what never goes: the owner's replies, the replies above hers, evidence, deletes | Kim's node fetched about 21,000 records in the day and stored 11 to 48 | It fetched 66 and stored 5 |
| Nodes were behind for hours while they held others' replies | The same overcount; and a community that stayed behind started its lists over every round for a record that still found no room | 44 to 59 of 153 node-hours not explained | None not explained |

**The nodes are still behind most of the day, and that is the copy, not a fault.** Its records grow several times over in the day against a room fixed at its start. In one run after the corrections the nodes were behind for 111 of 153 node-hours: 60 with under 1 KiB of room once what could give way is taken off, 26 where less than a tenth of the room could be made, and 25 where the node had tried with that room and a record still found none. What changed is what a node does while it's behind: it fetched a record at most 4 to 6 times in the day (15 on Kim's node, below), where one node had fetched one reply about 70 times.

**Two more faults of the node's, found as the assertions went back in,** each shown by a node test and corrected in #642:

- In one run Alice's node let a reply go to make room for that reply's own answer, and then offered the answer with nothing above it; Jo's node asked her for the reply above and got nothing. Until a node holds an answer to it, a reply is a tip like any other. The reply an incoming one is under doesn't go for it now.
- In one run Alice's node started its lists over twice for one record. The round that starts them over ends with the community not behind when it doesn't meet the record again, and the node then forgot the room it had tried with. It keeps the figure now.

**Four faults of the harness's own, corrected here:**

- *A thread was read again only when the node held different replies.* A node that let a reply go and got it back between two readings had said "part isn't kept" and the day's line didn't have it. What a node says of a thread is now read every day.
- *A reply that waits and is let go leaves nothing in the node's event log:* for room, or with its author's declaration when that finds none. The judge counted each as a reply asked for that never came. A node built for the simulator notes them with what left discussion, and the judge reads why.
- *A node was seen calling a placement confirmed on one receipt,* in one run of three: it had held two, its own and another witness's, and the other was gone by the day's end. A line a day can't tell that from a node that never held two. A node built for the simulator notes each receipt that leaves it, and the judge counts those that left before the line.
- *A node was judged behind with room it hadn't tried, in the one round it has no chance to:* on CI's runner, one node-hour of 153. A node falls behind in a round's pulls and tries its room as its next round begins. With a line after every round instead of every hour, a run showed that state four times in about 3,000 lines, each for one round, each followed by a try. The world notes whether a node was behind before its last round, and the judge counts the hour apart.

**Left as they are:**

- A receipt whose placement finds no room waits its 20 minutes, is offered again and waits again, and the placement is asked for each time: on Kim's node, one placement 15 times in three hours. Bounded by the wait, and not looked into.
- A node that lets a placement's receipts go for room goes on calling it confirmed (as built; a question, not a fault).
- A node keeps its owner's replies in a thread whose placement it let go for room, and so holds part of a thread it can't show (seen in two runs of about ten).
- In one early run a newcomer's node had eight replies waiting for hours with neither a wake nor a "waited out" in its log (files not kept). A reply let go while it waited would have read that way; that it was the cause isn't shown.

**The small hostile world shows nothing against the node,** and it isn't a measured result either. With room to spare (50 MB a node), every subscriber's node took the flood inside the rules: 1,710 of its 1,800 reactions on each, all but 90 of the one identity's hundred, which the day's limit kept to ten. No node read more than 2 pages of Mallory's list in a round, nothing waited at any round's end, no community paused, and no work was noted or day credited for the flood. Members' replies reached everyone within the hour, as in the control. A round took about 100 ms on the flood's day and the day after, against about 20 in the control (wall time, at CI's size). It doesn't put a node that is short of room under a flood: the node test `community_flood` does that on one node and found four misses there (#642), and the measured world does it with the rooms the plan gives.

**One fault of the harness's own, found by CI and corrected.** The first small world failed twice on CI's runner as it kept its homes for the copies: a file listed in a node's home was gone when it came to be copied. Once the world's errors said which, it was a database's `-shm` file, which SQLite removes when the last connection to the database closes. A node's shutdown stops its tasks without waiting for each to end, so one can hold the database a moment after the shutdown returns; on a desktop that moment never met the copy (six runs, five of them held to two cores), on the runner it did. The world now waits for every home's database to be closed before it copies the homes or the judge reads them. A copy made in that moment could also have held a database without its last pages, which no mark would have noticed.

## Order of work

1. The five tests, each its own small PR, merged once green. **Authorized.**
2. The harness and the node's events for it, with one small world in CI (a few nodes, two test days) that checks the harness counts what it says it counts. It comes forward as a draft PR for external review. **Authorized.** What the simulator needs of the node stays behind the simulator's own feature, so a built node has none of it.

Not authorized yet, each waiting for the maintainer's word:

3. The size trial, then the exploratory round: A, its copies, C. **The size trial alone is authorized (2026-12-28):** world A at its full size for two test days, then a report.
4. A PR that fixes the marks' numbers from what those showed, for the maintainer's review.
5. The formal round, one world at a time, each started when ready.
6. World E, once the device checks are over and that machine is free.
7. The report here, with every miss explained; then stage 6's end-of-stage review.

Then 6.6, and after it the [consolidation round](../42-p12-build-plan.md#consolidation-after-stage-6-decided-2026-12-27) before stage 7.

**The five tests:**

| # | Test | Carries |
| --- | --- | --- |
| 1 | With Alice's node and every founder's node off, a newcomer's emoji gets round. Her node then earns a voucher by real work, and her next text reply is taken on every node, and none dated before the voucher | Aim 1's path, in one piece. **Built:** `osp-node/tests/community_newcomer_to_words.rs` |
| 2 | **Generated.** Random threads fed to two nodes in different orders, some records twice, with a restart: the same thread on both, and no deleted text shown once its delete is stored | The rules of aims 2 and 3. **Built:** on the store, five nodes a thread, `osp-node/src/db/community_threads.rs` |
| 3 | A file every node wants takes discussion's room down to half on a real node, and no further | Aim 4: files against talk. **Built:** `osp-node/tests/community_file_and_talk.rs`. It found [a defect](../decisions/0049-community-threads-and-replies.md#found-by-stage-65s-tests-a-wanted-file-never-got-talks-room-2026-12-27), corrected with it |
| 4 | **Generated, with a scale test.** One identity's 1,000 replies, 1,000 identities' reactions, a chain 2,000 deep and 5,000 replies under one, fed to one node beside members' replies: at most 10 pages a pull, the pending table within its bound, newcomers within their tenth, no member's reply displaced, and a round's database steps unchanged | The bounds of aim 4. **Built:** `osp-node/tests/community_flood.rs`. It found [four defects](#found-by-test-4-a-flood-on-a-small-full-node), corrected in [#642](https://github.com/Jayotis/open-social-p2p/pull/642), which is brought forward for review. With them: `osp-node/tests/community_little_room.rs`, a node with room for a few replies |
| 5 | One post placed in two communities: two threads with their own replies, receipts and withdrawal; the post's delete takes it from both | Aim 6: Doc 25 G's sixth scenario. **Built:** `osp-node/tests/community_post_two_communities.rs` |

**Seen while building test 2, and left as built.** None of the three shows anyone a deleted word or changes a finished thread, and the test says each in its comments.

- *A deleted reply's words can sit unseen for up to 20 minutes.* Kim's reply reaches Jo's node before the record that proves she may write, so it waits, with its words beside it. Her delete arrives meanwhile. The waiting copy isn't shown or served, and goes with the wait's 20 minutes; a post that waits is dropped at once when its delete comes, and a reply isn't. The test's rule is therefore "no deleted text is *shown*".
- *A post's delete can arrive ahead of the placement it names.* Bob's node keeps a member's delete until the placement comes. If Bob placed the same post twice, the earlier placement arriving in between is shown until the named one comes: the node only keeps content out on a delete it has checked against its record. The test's rule is "a node that holds the delete and the placement it names shows the post nowhere".
- *A reply can be left waiting for a record its node let go.* A round lets a newcomer's declaration go when no reply held names it and it is 20 minutes old. A reply that named it and was still waiting for something else then waits for the declaration, and at the store nothing asks for it again until the reply is offered again. Seen at the store only; between nodes another peer's list offers the reply again, and the harness's comparison of nodes will show whether it ever costs a reply.

### Found by test 4: a flood on a small, full node

**The setting.** Jo's node has 800 KB for Gardeners. Alice, Kim and Jimmy have said 120 long replies under Alice's post, 637 KB: past discussion's half, in room no file wants, which the rules allow. Mallory's peer, one of the two Jo's node pulls from, then lists 16,300 reactions by 1,701 identities nobody has heard of, all properly signed and dated today. The test runs it twice, with a tenth of the flood (1,630 reactions, 171 identities) and with all of it, in rounds five minutes apart.

**What it found.** Four things the rules say don't happen, all while the node's room was full and records were waiting:

1. **A member's reply was away from Jo's node, one at a time,** for about a quarter of an hour, in 5 of 16 rounds with the whole flood.
2. **The community was over its room,** by 26 bytes with a tenth of the flood and 2,667 with all of it.
3. **The community was marked "behind", and every list started again,** in 4 of 20 rounds with a tenth of the flood.
4. **The list didn't end.** With a tenth of the flood, Jo's node was still fetching 622 records in the twentieth round and storing none: 23,888 fetches for 1,630 reactions listed.

The test kept them as named exceptions until their causes were corrected. The maintainer clarified the rule of room on 2026-12-28 and authorized the corrections. The first of the four was a violation of the rule as clarified. Each cause, the test that shows it and its correction are in [ADR 0049, "Room, clarified"](../decisions/0049-community-threads-and-replies.md#room-clarified-and-what-a-flood-on-a-small-node-found-2026-12-28). The corrections are in [#642](https://github.com/Jayotis/open-social-p2p/pull/642), brought forward for review and not merged.

**What the test holds a node to now,** with the corrections, every one an ordinary assertion:

| Mark | Seen |
| --- | --- |
| A pull asks Mallory's peer for at most 10 pages of lists and 10 of paths | Every round |
| At most 200 records wait for the community | 144 at most |
| No identity holds more than 10 reactions of a day | Every round, the one identity's 1,000 included |
| The subscription stays active, the placement confirmed, no pull fails | Every round |
| No member's reply is away, the community is within its room, and it isn't marked behind | After every round |
| The list ends, and no more than twice what was on offer is fetched | In 3 rounds and 8; 2,110 fetches for 1,630 on offer, about 16,550 for 16,300 |
| Unused room is used: the flood is held while nobody else wants the room | 105 and 107 of its reactions held |
| Once members say 60 more replies, the flood's go first, down to newcomers' tenth, and only then the members' oldest | Within one reaction of the tenth; held are the members' newest |
| With Mallory's peer quiet again, a round with nothing new costs the same after a tenth of the flood and after all of it | About 7,500 database steps a round after either; about 7,100 before |

**What a flood costs now, and whom.** Mallory needs a node that Jo's node pulls from, about 170 identities, which cost nothing, and 1.5 MB of signed reactions. Jo's node fetches each of them about once, keeps what newcomers' room allows, and its lists end. Nobody sees a wrong thread, and no member's reply is away. It still needs a node whose room for the community is nearly full of members' talk. At the default room of 10 GiB that is a long way off, and copies of files give way first.

**The node with little room** (`osp-node/tests/community_little_room.rs`) holds what the flood doesn't reach: a node that let replies go fetches nothing in rounds with nothing new and gets them back when they fit; a node full of its owner's own replies passes others' by and gets them when she raises her budget; a node full of what its owner answered counts on none of that room, fetches nothing it can't hold, says it's behind, and gets all of it, once, when it fits; and newcomers have their tenth on a node's own budget, and take nothing of a member's or a file's past it. Its first two parts fail on the code as it was. The part about what the owner answered was written for what the harness's world with little room showed after the first corrections: it fetched 75 records in 5 rounds for 5 on offer before the correction, and none after. A fifth part holds what the same world showed next: a record with no room, here a note larger than all that could go for it, was fetched every round, and is now tried once more and then only when there's a tenth more room, also when the record is met again rounds after the lists start over. The world's last miss, a reply offered that its taker could get no path for, was a reply that had gone for its own answer: the store test `a_reply_never_takes_the_room_of_the_one_its_under` holds that it doesn't.

**What they add to CI.** A few minutes of the Rust tests' parts between them, and the three small worlds about a quarter of an hour on the first of the runners the standing worlds use, which took 30 minutes of its 45 with them (2026-12-28; 14 before). That is against the direction of [the consolidation round](../42-p12-build-plan.md#consolidation-after-stage-6-decided-2026-12-27), which will have to carry them: they are new behaviour covered, and the round's target is met by how tests are built and grouped, not by leaving these out.

## Decided (2026-12-27)

The maintainer accepted the plan with these decisions and amendments. Each is in the text above.

**Approved as proposed:**

1. **The formal size is 250.** No run at 1,000 unless a node's cost is found to grow with the community.
2. **The control without talk runs at 100,** paired with the world with talk there.
3. **One seed a world,** and a second for a numerical result near its line. **Integrity failures remain failures regardless of subsequent seeds.**
4. **Interruption and permanent loss are read apart:** the 48 hours without the author's and the founders' nodes carry aim 1's marks; the fifth of the nodes gone for good is a fault scenario.
5. **Simulator-only instrumentation in the node.**
6. **The single-board computer measurement is included** (world E), once the device checks are finished and the machine is available.

**Amended:**

- **Variant A is today's distribution implementation.** Variant D remains experimental and unselected. The plan as first written named D as today's rules, which was wrong.
- **World D measures ordinary subscribers' reply delivery at both sizes,** those with few or no nodes listing them included, and records enough to tell the known peer-retention problem from a stage 6 regression ([how](#replies-from-nodes-that-few-others-list)). Neither experimental peer-retention change is enabled.
- **Agreement marks apply to nodes holding the same relevant evidence,** and propagation is measured separately ([aim 2](#aim-2-every-node-shows-the-same-conversation-from-the-same-records)).
- **Closure restrictions apply during closed intervals** (aim 2).
- **Placement confirmation requires two eligible independent witnesses** ([aim 6](#aim-6-a-placement-legitimately-made-stands)).
- **World C's node count is reconciled:** 20 honest nodes and Mallory's 3, with the 20 alone as the control.
- **The quiet and busy workloads are specified** ([world A's two communities](#world-as-two-communities)).

**What follows from it.** The five tests and the harness, with its small world in CI, go ahead. Routine test-only PRs merge once green. The finished harness and the simulator's instrumentation come forward as a draft PR for external review. Behavioural coverage is preserved, and simulation stays apart from production. No exploratory campaign, formal run, single-board computer measurement or stage 6.6 work yet. The [consolidation round](../42-p12-build-plan.md#consolidation-after-stage-6-decided-2026-12-27) stays where it was put: after 6.6 and before stage 7.
