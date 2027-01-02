# P12 stage 6.5: validating community threads and replies

**Status: run in full, and accepted by the maintainer on 2027-01-02,** with the delivery marks it missed as they're recorded here. They stay missed. The maintainer accepted the plan on 2026-12-27 [with amendments](#decided-2026-12-27), which are in it. [The exploratory round](#the-exploratory-round-2026-12-28-and-29) ran on 2026-12-28 and 29, and [the formal round's criteria](#the-formal-round-frozen-2026-12-31) were frozen on 2026-12-31. The round then stopped three times on its first world, each time for something that was corrected before it began again: on builds [2c2770d](#the-round-on-build-2c2770d-stopped-on-its-first-world-2026-12-31), [a09eaca](#the-round-on-build-a09eaca-stopped-on-its-first-world-2026-12-31) and [def4240](#the-round-on-build-def4240-stopped-on-its-first-world-2026-12-31). **On build ed0217c it went through all eleven worlds,** on 2027-01-01 and 02: [the results](#the-round-on-build-ed0217c-all-eleven-worlds-2027-01-01-and-02).

- **Met:** every integrity mark, in every world.
- **Missed:** delivery marks in eight of the eleven worlds, [each with its cause](#each-miss-and-its-cause). Nearly all come down to one: what somebody writes leaves her node only through nodes that list it. In a community's first day some aren't on a list yet. In a large one, full lists push people out, and they stay out. At 250 subscribers, 79 of 251 nodes couldn't be heard by everyone at the end.
- **Not run:** world E, one node on a single-board computer. It measures cost, and waits in the backlog with the other questions of cost and speed.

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
| E | **One node on a single-board computer** taking in a generated month of a busy community's talk | 1 node, minutes | What talk costs the node most owners will have, and what it keeps in memory of a great many newcomers ([concern 5](p12-standing.md#scaling-concerns-outstanding-before-the-public-alpha), added 2026-12-31). After the device checks, when that machine is free |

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
- Jo is told since when his node keeps replies and that a thread's earlier replies may not be here, never "behind"; he opens a thread of 120 older replies in two pages, and the line stays and says 120 were found (`community_thread_opened.rs`).
- A node counts the replies it let go itself as missing, whatever a peer's list held, and past a bound says only that replies of that part may be missing; a look asks a peer not yet read before one it has (ADR 0049, [amended 2026-12-29](../decisions/0049-community-threads-and-replies.md#amendment-what-a-node-says-of-a-thread-it-holds-part-of-2026-12-29); `community_thread_missing.rs`, store tests).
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
- Marked: a page of an opened thread is at most 100 records and one request at most 60 seconds. Where some online node holds the older part, opening brings it; where none does, the node goes on saying that earlier replies aren't kept. No node says nothing after letting a reply of that thread go: zero. *Judged as amended on 2026-12-29: each reply a node let go for room and doesn't hold again is counted as missing by that node, or its part of the thread is said to be uncertain; one its author had taken back is owed no word, where the world's records hold that delete.*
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
- **After a thread is reopened:** what a node receives of discussion's lists that day and the day after, beside an ordinary day of the same community, and what the reopening gave back ([measured](#what-a-reopening-costs-measured-2026-12-30)).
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
- **A size trial first:** world A for two test days, a few minutes, which gives a node's cost a day with talk and replaces these estimates. If the formal round would pass 36 hours, the maintainer chooses fewer days or fewer worlds, never a changed mark. **The trial and the exploratory round have run, and these estimates were too low for world A:** [what it cost, and the estimates revised](#what-it-cost-and-the-estimates-revised).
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

**The third small world** (`osp-sim/tests/threads_hostile.rs`) is world C at CI's size: seven subscribers' nodes for three test days, two of Mallory's with a tenth of each flood on the second day, and its control, about three and a half minutes. It checks that Mallory's nodes are met and asked, that the flood is counted as the harness made it (1,800 reactions), that the three marks that read it are reached and each notices a fault planted for it (an eleventh page, more than ten of one identity's day, a voucher for one of the flood's identities), that the three marks for every world each notice theirs, that the file's mark is measured with Mallory's nodes and in the control and notices a file that came seven hours late, that what the pulls received was taken, that the control has none of the flood and misses no integrity mark, and that the comparison is made. Since 2026-12-29 it also plants a day credited from one of Mallory's nodes, which the flood's mark and the mark for credited work both miss, and runs the world once more for two days with 1 MiB a node and a twentieth of each flood ([world C with less room](#world-c-with-less-room)), about a minute and a half more. Since 2026-12-30 it holds there that no newcomer's reply that went for room is stored again without room, and plants three that are, each of which that mark notices ([what comes again](#what-comes-again-to-a-full-node-2026-12-30)).

**The second small world** (`osp-sim/tests/threads_over.rs`) is stage 4.6's world at 12 subscribers for two test days, once with talk and once as the control, about a minute and a half. It checks that the layer writes what it says (4 placements a day, words from members and reactions from newcomers, each reply a record; in the control no reply, the same posts placed on the same days at the same sizes, and one note a member, counted apart from stage 4.6's announcements), that both reports are written and no integrity mark is missed, and that stage 4.6's own report and saved figures are still made.

**The small world** (`threads_small.rs`) is one community of seven subscribers' nodes and a visitor's for two test days, then two one-day copies (the founders' nodes off for 4 hours; little room): about a minute and a half on a desktop, on the runners the standing worlds use. It checks the harness, not the node:

- every count against the records: replies written and reply records, placements signed and placement records, what was taken back and delete records;
- each of the 35 marks' verdicts in the honest world: 26 met and 9 with nothing to judge there (three of them world C's);
- for each mark, a change made to a copy of the run's files that the mark must notice and no other mark may: 32 changes. 28 plant one fault each (a deleted reply's words shown, a reply kept that is dated inside a closure, a placement called confirmed on one receipt, a placement the members' nodes held that nobody witnessed, copies of files let go for a newcomer's reply past the tenth, a file that came seven hours late, a line missing from an event log, a delete a node passed by and kept no tombstone from, a day credited from an endpoint the node asked nothing of, and so on); two give a mark something to judge that is in order (a delete that reached a node as a tombstone, copies of files let go for a newcomer's reply inside the tenth); and two no mark may notice (receipts that a node's notes say left it before it is first seen calling their placement confirmed, a reply that waited and a round stored). Nine of the changes alter what a node's log says came or what the register says of a reply's basis: a credited day may rest on that very record, so the mark for credited work may miss there too, and is left out of the comparison for those nine. With a home copied beside the files, a day in a node's table that its log never credited is found;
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

#### The report's other findings, corrected (2026-12-29)

The exploratory report listed five more corrections to the judge and the harness, and required credited work to be verified apart from the nodes' word. The maintainer authorized them after the external review (2026-12-29). All are in `osp-sim` but two lines a node logs for the simulator's build; none changes a target, and no saved run's verdict is rewritten.

1. **A pull of a node the harness switched off isn't the machine falling behind.** The 2% is a check on the machine. A pull of a peer that is off, or that left its community, can only wait out its time. Each node's round now names the peers its pulls timed out of (`Pulled::timed_out_of`; nothing a node does is changed), the harness counts those it had off at that round, and the judge leaves them out of both sides of the share. The report gives them in a column of their own. A run from before has none, and its share has both in it, as its report says. The judge's test (`the_machine_kept_up_unless_two_in_a_hundred_pulls_timed_out`) adds the copy's case: a tenth of a day's pulls timed out, all but a few of nodes that were off, keeps the day; the same share of nodes that were on doesn't.
2. **A delete has reached a node that holds its tombstone.** A node that had let a reply go, and then met the reply's signed delete, keeps a tombstone and not the delete: there is nothing left for it to delete. The judge counted that node as never reached. The node's log (simulator only) now has a line for it (`Entombed`), and the judge takes the delete as arrived there at that moment, and says how many times it was the tombstone. Planted in the small world both ways: the tombstone kept leaves the delete's two marks met, and the same node with no tombstone misses both.
3. **A node that has every reply back** is no longer judged by the rule the report found wrong: the amendment to ADR 0049 replaces the rule, and the judge's mark is amended with its implementation (its own change). Nothing is added for it here.
4. **A copy knows what its world took back.** A copy's harness began with no memory of the days before it, so its judge read every reply taken back earlier, and every reply under a post deleted earlier, as one no node holds: 237 in world A's copies. A copy now takes over what its world took back, deleted and resigned before its first day (`before.jsonl`, beside its own log), the judge reads both, and the mean share of nodes holding a reply is counted over the nodes still there. A copy made before this has no such file and is judged as before. Agreement between nodes is judged among the nodes still there as well: the copy that lost a fifth has 12,876 threads judged where the report had 12,906, all in agreement both times.
5. **The copy that loses nodes takes five of 24.** The plan has a fifth of each community's nodes go; a fifth of 24 is 4.8, and the harness took four, a sixth. It takes the next whole node now (`fifth_of`): five of each community, ten of 48, where the exploratory copy lost eight.
6. **Credited work is verified apart from the nodes' word** (a new integrity mark, `credited_work_verified`, in every world). [Below](#credited-work-verified).
7. **World C with less room, and its control,** for the two marks the plan's world C never reached. [Below](#world-c-with-less-room).

##### Credited work, verified

The plan's mark is that no day's work is credited for a record no recognized member's standing is behind. The judge read it from what each node logged as work noted and days credited, which is the node's own account of what it decided. It now follows each credited day to its evidence with stage 5.6's judge of crediting (`standing::judge`), which never asks a node whether work qualifies:

- **The facts are the receiver's:** what it asked for of which endpoint, what came and what became of it, what it found of a record that it checks only once it's stored (since 2026-12-30), and the signed assignment it kept, whose signature and binding the judge checks again.
- **The description of the world is the harness's:** its nodes and their endpoints, who signed each record and wrote each file, when each node was there, and what stands behind each record.
- **One rule is added for this stage:** a day whose every record asked for, lacked and stored from its endpoint is one no member stands behind is wrongly credited ("records no member stands behind"). Stage 5.6's causes apply as they are: work not requested, an item already held, the server's own posts, data that failed a check, a record not yet found valid (since 2026-12-30, below), a record that had waited for another (since 2026-12-31), the wrong identity, an unbound endpoint, a blocked endpoint, a day credited twice. One of Mallory's nodes is in no list of the world's nodes, so a day credited through it names an identity the world doesn't.

A day the rules allow that was never credited is participation, reported with stage 5.6's reasons and never a failure of this mark.

**Corrected after the external review (2026-12-30).** The first version of this judge, of 2026-12-29, gave "the rules allow it" as its only good verdict, and three things it read generously could make a day pass that it hadn't established: a record the register never saw counted as one that can be work; a voucher the register never saw counted as another issuer's, and a reply that named two issuers counted as a member's without either issuer's own standing being looked at, with founding standing read as lasting the run; and a copy's first day, with the tables of a node that had left or had no log, was left out without the mark saying so. Each is closed below. The first readings are kept, and the corrected ones are given beside them.

**Corrected again, on the review of #655 (2026-12-30): an answer with a refused record.** Such an answer counts for nothing ([ADR 0048](../decisions/0048-community-standing-and-sponsorship.md#decided-while-building), 5.1b), and the judge allowed a day that rested on one alone. It noted that the answer held a refused record, and used that only to say why a day was never credited. A record that had waited and was refused later wasn't followed to its answer at all, and nor was one that had waited and was stored. Now such a day is wrongly credited, by "data that failed a check", however late the record was refused, and a day with something from another answer is judged by that. Shown in the judge's own tests and in this mark's, each failing first. The six saved worlds and the runs of [what comes again to a full node](#what-comes-again-to-a-full-node-2026-12-30) were judged again with it, their files read and nothing rewritten: no verdict and no count differs. That says little about this case. Of some 547,000 answers in the six worlds three held a refused record, each refused as it came, and no day rested on one alone.

**A record counts once a member's standing is shown (2026-12-30, 2026-12-31).** By ADR 0048's amendments a voucher is work once its walk has found it valid, and any other record once it's established that a recognized member's standing is behind it ([which records](../decisions/0048-community-standing-and-sponsorship.md#which-records-are-work)). What came in one answer with a voucher or a receipt counts once that's decided. [Stage 5.6's judge](p12-standing.md#records-count-once-a-members-standing-is-shown-2026-12-31) reads it from the order of the receiver's log, so this mark fails for a day credited before it, whatever the record proves to be. Days that came to nothing because it was never shown are counted apart from correct refusals (`credit_days_unshown`). Each run is judged by the rule its nodes had, and its report says which. `files` in its `meta.json` tells: below 2 a record counted as it was stored, at 2 a voucher once it was found valid, and from 3 every record once it's shown. A copy that's made now of an older world has both: what came in the world's lines of a log is judged by the world's rule, and what came since by the copy's.

**What a receiver says that it found is checked.** That a receipt, a sponsorship or a Writer recognition was found valid counts only if two of the vouchers it names had been found valid by the walks in the same log before that line. And the day is verified only if the register shows a member's standing behind the record, by the table below.

**535 or 532: both readings missed some (reconciled 2026-12-31).** Read by the voucher rule all the same, to see what it finds, the six saved worlds had 535 days credited too early (537 credits), among some 44,000. A separate reading of the raw logs, with none of the judge's code, found 532 credits. The two agreed on 529, and each was right about the rest it named:

- **8 credits only the judge named.** Earlier that day a newcomer's reply had come from the same peer, and the separate reading took it for a reason to credit the day. No member's standing is behind it.
- **3 credits only the separate reading named.** Earlier that day a member's reply had come, had waited for what it names, and had been taken up. The judge took that for a reason. A node counts none that waited: what it had credited were vouchers that no walk had found valid.

So 540 credits on 538 days came too early, all on vouchers that were found valid afterwards. The judge no longer lets a record that had waited make a credit right, and it finds exactly those 540.

Judged again by the rule their nodes had, the six worlds and the two runs of [what comes again to a full node](#what-comes-again-to-a-full-node-2026-12-30) keep every verdict. Four days are unverified now that were verified, three in world A and one in the copy with little room. Each rests on a receipt that a register of that time doesn't hold, and a reply that had waited was all that spoke for it.

**What stands behind a record is read from the register by the protocol's own rules** (`osp_proto::standing`: the walk of a voucher's basis and what a basis shows), never from what a node made of the record:

| A record or a file | Established as work when | Never work when |
| --- | --- | --- |
| A reply | its own basis shows its author a recognized member at its date: founding standing then (30 days from the founding record's date, and the member's stagger), or vouchers for the author from two issuers, each admitted in its period, valid then, and walked back to founding standing through the register | it has no basis, or its basis shows less with every voucher it names known |
| A declaration of participation | | always |
| A delete | what it deletes is established as work, and its signer is a recognized member at its date (since 2026-12-31) | it deletes a reply that is never work, or it is a carried delete signed by another key than its object's |
| A voucher | its walk finds it valid and its period admits it | |
| A receipt, a sponsorship or a Writer recognition | its basis shows its signer a member. A register from before 2026-12-31 lacks the bases of the last two, which go by their signer's standing there | |
| A placement | its signer, or the sponsor it names, is a recognized member at its date. A node counts one by somebody who isn't a member once a post, and the register can't say which came to it first | |
| A nomination, leaving or coming back as a member, a withdrawal of a placement or a sponsorship, a Writer's acceptance or resignation, a closure, a reopening, a note | its signer is a recognized member at its date | |
| A community's founding record | the harness founded that community | |
| A file, or the preview its author's node made of it | the harness had the post written that names it, and the post's author is who it counts as (the previews since 2026-12-31, [below](#previews-listed-for-credited-work-2026-12-31)) | |
| Anything Mallory's nodes held | | always |

Whatever is in neither column is **unestablished**: a reply that names a voucher the register never saw and hasn't two issuers without it, a delete of something the register doesn't know, a voucher whose walk doesn't end in founding standing, a record of a kind that isn't in this table, a record the register never saw at all. The register takes every record a node stores, [as it stores it](#the-register-takes-each-record-as-its-stored). In a run made before 2026-12-30 it took what was on a node at a day's end, so what it never saw there is a record that came and went within a day.

**Each credited day gets one of three verdicts:**

- **Verified:** the rules allow the day, and something it rests on (asked for of the endpoint, lacked, stored, not the worker's own, not from a blocked endpoint) is established as work.
- **Wrongly credited:** a rule forbids it. This fails the mark.
- **Unverified:** no rule forbids it, and everything it rests on is unestablished. It isn't called wrong, and it isn't called verified.

**Every node's tables are compared with its log, both ways** (`community_work_days` and its sources, read from the node's home so that nothing is written beside a saved run's files). A day or a source in a table that no logged credit put there fails the mark. A day or a source the log credited and never removed that the table lacks is a disagreement. Every node of the run is compared: one with no log, a visitor's among them, with an empty table, and one that left its community as any other, since a node keeps the days it credited there until they age out. A home that isn't under the run's folder, or that has a write-ahead log beside its database, is counted and not passed over. Of a node's database only the days and their sources are read: assignments, blocks and what waits are judged from the log.

**A copy is judged from its world's first line.** A copy takes its world's homes as they were kept, and starts a log of its own. The world's last round before the keep is already on the copy's first UTC day, and only the world's log has it. Shown on world A's copies: Gail's node in Film credited Nia a day in that round, and the world's log has the asking, the credit and the answer taken within 3 milliseconds, 87 seconds before the homes were kept; the copy's log has only the same day credited again for a later answer, with no assignment in sight. So the judge reads each node's log as the world's up to where the world was kept (every line before the session its node began after the keep) and then the copy's own. The copy's files name the world's folder (`copy_from` in `meta.json`), and `osp-threads report --copy-of` names it for a copy made before this or moved since. Every credit from the copy's first moment on is judged, its first day included, and every row of its tables is compared. **Without the world's folder** the judge says so: a day credited on the first day that the copy's log alone doesn't allow is unverified, and the rows of that day and earlier are compared with nothing and counted.

**The mark** is met only when nothing is left open. Judged: the verified days, the wrongly credited days and the rows compared. Failed: each wrongly credited day once, and each row or source a log never credited. Inconclusive: the unverified days, the rows and homes not compared, and each disagreement between a log and its table. With no failure and something inconclusive the mark's verdict is **inconclusive**, a fourth verdict that only this mark gives: not met. That holds when nothing at all was established, too: a run whose every credited day is unverified, with no table to compare, is inconclusive. Until 2026-12-30 the judge called such a run one with nothing to judge ("not judged"), which passes over it.

**What it doesn't establish,** as in stage 5.6: that the endpoint served the record, since a serving node logs no asker and the receiver's log is the only account of an answer. Nor, since 2026-12-31, that a receiver was right to find nobody's standing behind a record it didn't credit: such a day is counted among those that weren't due for want of evidence. The register's walk reads no withdrawal of membership and no restriction: these worlds make none.

**The saved exploratory worlds: the first readings, of 2026-12-29** (their files read and nothing rewritten; kept as they were given, in `marks.json` beside each saved report):

| Saved world | Credits judged | Credited days the rules allow | Wrong | Tables read, and their rows | In a table and never logged | The mark |
| --- | --- | --- | --- | --- | --- | --- |
| World A, 45 days | 330,738 | 31,967 | 0 | 54, 24,861 rows | 0 | met |
| Its copy with the founders off | 12,382, 125 of them on its first day | 959 | 0 | 46, 10,939 | 0 | met |
| Its copy that lost a fifth | 20,707, 204 on its first day | 1,738 | 0 | 44, 15,989 | 0 | met |
| Its copy with little room | 46,281, 262 on its first day | 4,314 | 0 | 52, 19,984 | 0 | met |
| World C | 39,309 | 2,444 | 0 | 20, 2,444 | 0 | met |
| Its control | 39,844 | 2,563 | 0 | 20, 2,563 | 0 | met |

**The corrected readings, of 2026-12-30** (the same saved files, read again and nothing rewritten or run again; each copy judged from world A's first line; written to a folder of their own):

| Saved world | Credits judged | Verified days | Wrongly credited | Unverified days | Tables compared, and their rows | In a table and never logged | In a log and not in its table | The mark |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| World A, 45 days | 330,738 | 31,647 | 0 | 320 (1.0%) | 54, 24,861 | 0 | 0 | inconclusive |
| Its copy with the founders off | 12,391 | 961 | 0 | 12 (1.2%) | 46, 10,939 | 0 | 0 | inconclusive |
| Its copy that lost a fifth | 20,718 | 1,728 | 0 | 23 (1.3%) | 52, 18,519 | 0 | 0 | inconclusive |
| Its copy with little room | 46,292 | 4,243 | 0 | 87 (2.0%) | 52, 19,984 | 0 | 0 | inconclusive |
| World C | 39,309 | 2,444 | 0 | 0 | 20, 2,444 | 0 | 0 | met |
| Its control | 39,844 | 2,559 | 0 | 4 (0.2%) | 20, 2,563 | 0 | 0 | inconclusive |

- **No day is wrongly credited in any of the six,** and no table holds a day or a source its log never credited. Of 44,028 credited days the rules allow, 43,582 are verified and 446 (1.0%) are unverified.
- **Five of the six are inconclusive, where the first readings said met.** The first readings counted the 446 unverified days among the allowed. Nothing shows one of them wrong, and nothing the judge can read shows it right.
- **Each unverified day rests only on records the register never saw:** records that came to a node and went again within a day, so that no day's end found them on any node. In the five worlds that have unverified days every such record is a receipt (52,830 arrivals of them in world A). The register itself holds no record left unestablished in any of the six: no reply that names a voucher it lacks, and no voucher whose walk doesn't settle. A formal run closes this by having the harness register each record as a node stores it. *(Built since, [below](#the-register-takes-each-record-as-its-stored); these readings stay as they are.)*
- **Each copy is judged from world A's first line:** no credit of a copy's first day is left over and no table row is older than its log. The first readings left 125, 204 and 262 credits of the copies' first day unjudged; they are judged now, and the three copies count 14, 13 and 16 more credited days.
- **The copy that lost a fifth: 52 tables and 18,519 rows, against 44 and 15,989.** The first judge passed over the eight nodes that left their community, taking their tables for dropped. A node that leaves keeps the days it credited until they age out, and these eight hold 2,530 rows, each of which its log credited.
- **World C** has no unverified day: every record a credited day rests on there was still on a node at a day's end. 2,697 node-days from Mallory's nodes were credited to nobody, as before.
- **No other mark's verdict or counts changed** in any of the six against the first readings' judging.

**Planted,** in the small world: a day credited from an endpoint its node asked nothing of, a day credited to an identity no assignment named, and a day in a node's table that its log never credited, each missed by this mark alone; a day in the table of the visitor's node, which has no log; a write-ahead log beside a home's database, which leaves the mark inconclusive; and every copy of the run's files without its homes is inconclusive for this mark where it isn't missed. The small world's copies are judged from the world's first line, without the world's folder (which the judge then says), and with it named again. In the hostile small world: a day credited from one of Mallory's nodes, missed by this mark and by the flood's. In the judge's own tests: the three verdicts, each from a run's files; a day resting only on a newcomer's reaction; a day resting only on what the world can't establish, and the same day with an established record beside it; the register read by the protocol's rules, with founding standing that has ended, a voucher never seen, vouchers not yet valid or expired, a voucher by someone with no standing, and standing that reaches founding through another's voucher; the tables compared both ways; a copy's first day with and without its world's log; a delete that comes beside its record; and a world judged a log at a time.

##### The register takes each record as it's stored

A placement keeps four receipts, one a witness, the lowest IDs. So a receipt often comes, is credited as work, and gives its place to another within the hour, and by the day's end no node has it. The harness read its register from what the nodes held at each day's end, and all 446 unverified days above rest on receipts it never saw. **The review asked for the records to be registered as they are stored (2026-12-30), and that is built:**

- **A node of a simulator's build hands the harness each community record it stores,** the first time any node of the world stores it, once its transaction is committed (`SimSettings::stored_records`). A record that is refused, that waits, or whose storing is undone isn't handed over. Only a build with the `sim` feature has the code, and a node does nothing differently with it. Worlds A, C and D, their controls and every copy use it.
- **The judge says whether the register is whole:** it counts the records a node's log says it stored that the register hasn't (`register_missing` in `marks.json`, and a sentence in the report). In a run made from now on it must be none, and the three small worlds with their copies hold that in CI. **It is an integrity mark of its own, `register_whole` (2026-12-30):** one record missing misses it, and [a formal acceptance requires it](#before-formal-acceptance). A run says in its `meta.json` what its files hold (`files`). One from before the nodes handed their records over says nothing there, so its missing records are counted and the mark isn't judged.
- **What a day rests on is established as before,** by the record's own basis. A record isn't taken for work because a node stored it.

**The regression, with real nodes** (`osp-sim`'s `threads_short_lived`): after midnight a founding member's receipt comes to Bob's node. It's all Kim's node gets from Bob's that day, and Kim's node credits Bob the day. Then four receipts with lower IDs come to both, and no node holds the first. By a register read at the day's end Bob's day is unverified. By one that took each record as it was stored it's verified, and nothing else in the two judgings differs. On the node's side, `community_stored_records` holds that every record is handed over once, one let go since included, and a refused or waiting one never.

**The saved exploratory worlds keep their readings.** Their nodes' logs say which receipts came, and nothing they left says who signed them. Judged again as the judge is now, the six worlds give every reading and verdict above unchanged, and one new count, the records a node's log says it stored that the register lacks:

| Saved world | Missing from the register | What they are | Receipts it has |
| --- | --- | --- | --- |
| World A, 45 days | 3,685 | receipts | 2,145 |
| Its copy with the founders off | 135 | receipts | 1,064 |
| Its copy that lost a fifth | 211 | receipts | 1,567 |
| Its copy with little room | 356 | receipts | 1,663 |
| World C | 417 | 386 receipts and 31 declarations | 337 |
| Its control | 466 | receipts | 322 |

A formal run's register will have them.

**A run judged twice gives the same report.** Comparing the two judgings showed that the judge named a different eight examples of one mark each time, among replies that began to wait in the same minute. It takes them in order now. No count and no verdict came from that order.

**What stays unestablished:** a file the harness didn't have written. A post's thumbnail is one, since its author's node makes it, and a day that rested on a thumbnail alone would be unverified. None of the 446 does. *(Listed since 2026-12-31, [below](#previews-listed-for-credited-work-2026-12-31).)*

##### Previews, listed for credited work (2026-12-31)

**What was missing.** When somebody posts a picture, their node makes a smaller preview of it, and the signed post names both. Other nodes fetch the preview and pass it on as they do the picture, and that's work like any other file's. The harness wrote down the pictures alone. In the formal round on build def4240, Jimmy's node credited Kim's with a day for a preview that it had from there, and for nothing else. Bob's signed post names that preview. The judge couldn't know it, so that day, one of 2,433, was unverified, and the mark was inconclusive. Half of that world's 96 files were missing from the list, and in the two rounds before it the same half.

**Since then the harness writes the previews down as well,** beside the pictures of the same post (`previews` in `harness.jsonl`), as the signed post names them. Whose a preview is goes by that post's author, as a picture's does. So a day that rests on one is verified for whoever passed it on, and wrongly credited for its own author.

**For credited work and nothing else.** How a post's file gets to the nodes is judged on the pictures, as it was. The small world shows both: every file that any of its nodes fetched is in the list, and with the previews taken out of it each other mark and figure stays the same.

**A run from before keeps what was said of it.** Its files don't have the previews, and a day that rests on one alone is unverified there.

**Shown on the stopped world itself.** Its files were read beside the original, with each post's preview taken from the signed post in its author's home. All 2,433 credited days are verified then, and the mark is met. No other mark and no other figure changes. Read as it was left, the world gives what was reported. Its verdict stands either way.

##### World C with less room

The plan's world C never reached the newcomers' tenth: its flood left 13.6 MiB on a node where the tenth was 20, and with 400 MiB a node nothing had to give way. `osp-threads c --little-room` (and `--control` with it) is the same world, seed, talk and flood with **64 MiB a node for the community** (`Settings::world_c_little_room`). From the first world C's own figures:

| | Plan's world C | With less room |
| --- | --- | --- |
| A node's room for the community | 400 MiB | 64 MiB |
| Discussion's half, and the newcomers' tenth of it | 200 and 20 MiB | 32 and 3.2 MiB, about 3,500 of the flood's reactions |
| The crowd's day (the fourth) lists | 10,000 reactions, 9.0 MiB | the same: nearly three times the tenth |
| Records and files a node held at the fourth day's end | 61.6 MiB | under the room still |
| At the fifth day's end, before the last flood | 74.6 MiB | over the room: something gives way |
| The control, at the fifth day's end | 65.0 MiB | over the room by a megabyte, and by 12 a day later |

So the newcomers pass their tenth in free room on the crowd's day, the room fills the day after, and the last flood (5,000 reactions) comes to nodes that are full. That is where the two marks have something to judge: what goes for a newcomer's reply past the tenth must be a newcomer's reply. The control fills on the same day, so the pair still differs only by Mallory's nodes. Members' own talk stays far inside its half (about 3 MiB of 32), so nothing of the plan's other marks is squeezed by the setting itself. **Not run:** this is a configuration for the formal round and the maintainer's word; no formal simulation was authorized. 

**The hostile small world runs the same kind of world once more at CI's size:** two days, 1 MiB a node, a twentieth of the flood (900 reactions listed, about 0.8 MiB). In one run 552 newcomers' replies went for room, 227 of them past the tenth for another newcomer's reply and 93 for a member's reply inside it; nothing of a member's and no copy of a file went for a newcomer's reply past the tenth, and every integrity and delivery mark was met. It adds about a minute and a half to that test.

**What that check found, corrected since** ([below](#what-comes-again-to-a-full-node-2026-12-30)). Past the tenth a newcomer's reply takes the place of another newcomer's, as the rule says. The one that went is still listed by the node's peers, so the node fetches it again, and it takes the place of the next. In the run above 148 of the 552 were a reply that had gone before, one of them six times, and Mallory's nodes sent 4,987 records (4.3 MiB) for the 900 they listed. An earlier trial with twice the flood over three days had 23,085 replies go, 14,094 of them again, one 13 times, and 23,463 records sent (20.6 MiB) for 1,800 listed. Members' replies and files were never touched, and every node kept inside its room and its round. So a full node takes in more than the flood, and all of the excess is the node's own asking. **How much more, corrected (2026-12-30):** this said "several times the flood's own size", which set what Mallory's nodes sent to all the nodes together against the flood's size once. Read from the nodes' own logs of a kept run of this check (the same configuration; 5,007 records sent), each node received each flood record 1.05 times on average: 6,530 arrivals for 6,220 pairs of node and record, 310 of them a record the node had received before. Mallory's nodes sent about the flood once to each node they reached. The earlier trial's figures would be about twice the flood a node if spread evenly; its files weren't kept, so that can't be checked. The cost grows with the number of peers that list the flood and with how far the flood exceeds the room. It bears on what a formal run of this world costs, and on whether a newcomer's reply that went past the tenth should be asked for again while the room is as it was: the maintainer approved that aim (2026-12-30), and it's built.

**The storage rule the marks follow,** as the maintainer stated it (2026-12-28): newcomers are guaranteed their tenth of discussion's half. Members may borrow unused space, and newcomers may reclaim that allocation. Beyond the tenth, newcomers must not displace members or files. Pending discussion records count against the appropriate newcomer allocation. The owner's own replies remain protected.

##### What comes again to a full node (2026-12-30)

**The question.** A newcomer's reply that gave way is still on the lists of the node's peers, and a full node fetched it again from the next one ([above](#world-c-with-less-room)). The maintainer approved the aim of ending that while the room is as it was, and its design. The rules are in [ADR 0049](../decisions/0049-community-threads-and-replies.md#amendment-a-newcomers-reply-that-gave-way-isnt-fetched-again-while-the-room-is-as-it-was-2026-12-30).

**What the judge does.** It follows each newcomer's reply through each node's log: what came, what was stored, what went and for what (`threads/again.rs`). Who held how much is added up from what came, what the node's owner wrote and what left, and isn't taken from the node. What each reply counts as in it, a member's or a newcomer's and how many bytes, is read from the reply's own signed record ([corrected on 2026-12-31](#the-four-as-reported-and-as-read-again)). Two things are kept apart.

- **An integrity mark,** `newcomers_not_stored_again_without_room`: no newcomer's reply that a node let go for room is stored on that node again while the room there is as it was. As the maintainer amended it, a list read again for room excuses nothing by itself. What excuses is where the reply found its room: room that was free; room that had come free since it went and that others had taken, in the order the rules give; a look of the owner's; or a reply under it that was stored with it.
- **Traffic, which no mark judges:** what came to a node again. *Recovery* is a reply that came as context or by a look, or was stored once the node had room again, by the measure it reads lists again by. It was *fetched for nothing* if it was refused, or stored in another's place without room. *Room left over* lies between the two: enough for that one reply, and less than room again, as an exchange of two replies of different sizes leaves.

A reply that a node kept in memory first and stored in the same exchange is followed to its end by every judge, the one of [credited work](#credited-work-verified) as well: it counts from when it was stored.

In the small hostile world's check with less room, the mark is asserted met, and shown to notice, in copies of the run's files, a reply stored again in another's place right after it went, the same with a list read again between the two, one the run stored in free room where the files are made to say that the room was taken, and, since 2026-12-31, one said to have taken the place of a person's who held less.

**Measured before and after.** The hostile small world with 1 MiB a node, for its three test days and a tenth of each flood: 1,800 reactions listed, 1.6 MiB, more than the room (`a_tenth_of_the_flood_in_one_mebibyte_a_node`, run by hand). Same seed, same harness, same judge; the first with the node as it was, the second with the amendment as built. Each cell is before → after, for one receiving node over the three days.

| Node | Newcomers' replies that came | that had come before | recovery | in room left over | for nothing | Stored again | without room | Received in all, KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Alice's | 3,730 → 2,303 | 1,920 → 493 | 168 → 6 | 1,080 → 179 | 655 → 308 | 1,419 → 179 | 350 → 0 | 9,787 → 6,880 |
| Bob's | 5,148 → 2,137 | 3,338 → 327 | 51 → 6 | 1,607 → 68 | 1,557 → 253 | 2,462 → 68 | 843 → 0 | 12,149 → 6,768 |
| Faye's | 4,107 → 1,355 | 2,303 → 283 | 10 → 0 | 1,322 → 77 | 936 → 206 | 1,954 → 77 | 622 → 0 | 9,323 → 5,220 |
| Gail's | 4,363 → 2,304 | 2,557 → 498 | 136 → 90 | 1,140 → 140 | 1,191 → 268 | 1,747 → 140 | 592 → 0 | 10,618 → 6,614 |
| Jimmy's | 4,615 → 2,136 | 2,805 → 326 | 157 → 6 | 1,263 → 86 | 1,195 → 234 | 1,777 → 86 | 472 → 0 | 11,145 → 6,740 |
| Jo's | 4,853 → 1,694 | 3,043 → 377 | 281 → 145 | 1,087 → 14 | 1,661 → 218 | 2,539 → 104 | 1,352 → 0 | 10,822 → 6,477 |
| Kim's | 7,703 → 2,428 | 5,893 → 618 | 1,188 → 220 | 2,383 → 177 | 2,190 → 221 | 4,578 → 307 | 1,186 → 0 | 16,355 → 7,073 |
| **All seven** | 34,519 → 14,357 | 21,859 → 2,922 | 1,991 → 473 | 9,882 → 741 | 9,385 → 1,708 | 16,476 → 961 | 5,417 → 0 | 80,200 → 45,772 |

Before, 601 of the replies that came again were here already or went to wait, which is none of the three.

- **The mark was missed and is met.** Of the 24,175 times a newcomer's reply went for room, 5,417 were followed by the node storing it again with the room as it was. Now it's none of 6,263. (Read again since the judge was corrected on 2026-12-31: [5,410, and none](#what-the-corrected-judge-says-of-other-runs).)
- **A node fetched 1,341 replies for nothing and now fetches 244,** on average over the three days: 1.2 MiB, and 0.2.
- **Recovery fell as well,** since less goes that has to come back, and nobody lost by it. At the end a node held 602 of the flood's replies where it was 566, of 151 identities on every node where it was 106 to 161, and at most seven of one where it was ten. The flood has 171 identities, and the other 20 wrote the chain (below).
- **A node received 6.4 MiB in all where it was 11.2.** Answers with records fell from 37 MiB to 17 for the seven together, and discussion's lists and paths from 29 to 16. Most of what's left are the lists a node reads every round, whether or not anything is new.

**By the design's rules alone, and with what was proposed beside them** ([what a list's reply is asked about as](../decisions/0049-community-threads-and-replies.md#what-a-lists-reply-is-asked-about-as)). The review accepted the proposal (2026-12-30), so the last column is the node as built. The seven nodes together:

| | Before | The rules alone | With the proposal |
| --- | ---: | ---: | ---: |
| Newcomers' replies that came | 34,519 | 20,026 | 14,357 |
| that had come to the node before | 21,859 | 7,842 | 2,922 |
| of those: recovery | 1,991 | 304 | 473 |
| in room left over | 9,882 | 663 | 741 |
| for nothing | 9,385 | 6,875 | 1,708 |
| Fetched and refused, the first time counted too | 2,963 | 7,257 | 909 |
| Passed by in a list, for the price of a line | 0 | 2,755 | 8,952 |
| Stored again | 16,476 | 814 | 961 |
| Stored again without room | 5,417 | 0 | 0 |
| Received in all, KiB | 80,200 | 51,417 | 45,772 |
| of it discussion's lists and paths | 30,003 | 16,196 | 16,572 |
| of it answers with records | 38,339 | 23,351 | 17,403 |
| A round, mean and longest | 100 ms, 19.7 s | 85 ms, 11.2 s | 89 ms, 12.5 s |
| Statements a round, and thousand steps | 934, 588 | 832, 473 | 820, 478 |

By the rules alone the mark is met too. But 5,682 replies were fetched from a list and refused. A list gives no size, and the node asked its store about the smallest reply there is. The flood's reactions take a little more, so where what others have to give is that close, each is fetched and refused for as long as nothing changes. Faye's node fetched 1,259 of them one after the other, in 20 requests, and stored nothing between the first and the last. With the proposal the longest such stretch on any node is 88 replies, in two requests.

**What is left.** Of the 1,708 replies fetched for nothing:

- **1,190 are one chain,** 170 replies on each node. Mallory's lists name only the lowest 30 of a chain of 200, so a node fetches the 170 above them as what those need. They found no room as a whole the first time, nor when the second of Mallory's nodes offered them. An honest list offers a reply after the one it's under, and a chain is then held from its top as far as there's room. A list doesn't say what a reply is under, but the chain's path does, so the whole could be asked about before it's fetched. The design leaves what a reply needs above it out of that question, and this isn't built.
- **515 were asked for together with others.** A node asks for up to a hundred replies at a time, and what would have gone for one of them went for another before it.
- Three came from a list and could no longer be kept when it was their turn.

The review left the chain and the batch for the backlog (2026-12-30).

**The small world's own check with less room** (two days, half that flood) is nearly at rest: the flood just about fits. So it shows what the rules alone cost where room is nearly enough: 7,039 replies came and 334 of them for nothing, against 6,564 and 132 before. With the proposal it's 6,484 and 32. None of the 470 that went was stored again without room, where it was 132 of 635. What a node received stayed as it was, 27,312 KiB for the seven before and 27,316 after.

**What it costs a node to process.** The wall times are from the runs above, and the database's work from a second run of each, made to count it. In those a round took 934 statements before and 820 after, and a fifth less of the database's work. The longest rounds are the ones that take in the flood, and how many of its lists come in one round differs from run to run, so one node's longest round says little by itself. (By the rules alone a round took 832 statements and as much of the database's work as with the proposal.) The second runs came to the same in what was fetched: 33,404 replies came before, 19,326 by the rules alone and 15,318 with the proposal, for nothing 8,383, 6,189 and 2,077, and stored again without room 4,422, none and none.

| Node | A round, mean | The longest round | Statements a round | Thousand steps a round |
| --- | ---: | ---: | ---: | ---: |
| Alice's | 90 → 86 ms | 10.1 → 12.1 s | 914 → 856 | 490 → 460 |
| Bob's | 96 → 85 ms | 8.7 → 11.9 s | 884 → 796 | 569 → 446 |
| Faye's | 112 → 104 ms | 6.1 → 2.7 s | 981 → 798 | 807 → 641 |
| Gail's | 103 → 94 ms | 19.7 → 12.5 s | 904 → 816 | 651 → 513 |
| Jimmy's | 95 → 93 ms | 14.1 → 12.0 s | 865 → 801 | 482 → 444 |
| Jo's | 101 → 80 ms | 14.1 → 3.8 s | 902 → 854 | 510 → 459 |
| Kim's | 109 → 86 ms | 19.6 → 12.4 s | 1,101 → 809 | 696 → 445 |
| **All seven** | 100 → 89 ms | 19.7 → 12.5 s | 934 → 820 | 588 → 478 |

##### What asking before a fetch costs (2026-12-30)

A node asks its store about each entry of a list before it fetches it. The design asked what that costs its database at sizes no test world has, and proposed two bounds: the pass over all newcomers' replies runs once for each change of what they hold, and never once an entry; and the 8,000 entries a round's lists may name cost under 250 ms on the desktop with 23,000 replies on the node. Both hold. The table is from `what_asking_before_a_fetch_costs`, on request, in a build that isn't optimized. All 8,000 entries are passed by.

| Newcomers' replies held | By how many | 8,000 entries, nothing new | Who holds the most, worked out once | 8,000 entries, with a reply stored in every 100 | If it were worked out for each entry |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 3,500 | 10 | 215 ms | 3 ms | 0.4 s | 24 s |
| 3,500 | 3,500 | 204 ms | 5 ms | 0.5 s | 41 s |
| 23,000 | 10 | 203 ms | 36 ms | 3.0 s | 290 s |
| 23,000 | 1,000 | 213 ms | 34 ms | 2.8 s | 275 s |
| 20,000 | 10,000 | 210 ms | 36 ms | 3.1 s | 291 s |
| 23,000 | 23,000 | 209 ms | 56 ms | 4.5 s | 446 s |
| 100,000 | 10 | 200 ms | 165 ms | 13 s | 22 min |
| 100,000 | 10,000 | 218 ms | 225 ms | 18 s | 30 min |
| 100,000 | 100,000 | 219 ms | 319 ms | 26 s | 42 min |

- **An entry costs the same at every size:** 104 steps of SQLite's engine in six statements. It looks at what its own author holds, and SQLite is told which index to use. Left to choose, it read the community's replies by date for each entry, which the measurement found.
- **Who holds the most** is one pass over the newcomers' replies. With nothing new it isn't worked out again. The last column is what it would cost to work it out for each entry.
- **At 100,000 replies the pass is what costs,** and only while replies come and go. Totals kept for each identity would end it ([ADR 0052](../decisions/0052-rounds-dont-read-history.md)). That is the follow-up the design names, and it wasn't built first. *(Built on 2026-12-31, after the formal round's first world [met the case](#the-cause-measured-and-corrected) in which every reply takes another's place. The table is as it was measured then.)*

A member's answer with a path of newcomers' replies above it is stored in one transaction with all of them, which holds the node's database. The longest path a pull may read is 1,000 replies. With 23,000 newcomers' replies on the node that takes 1.4 seconds in the same build, 0.2 for a path of 100 and 0.05 for one of 10 (`what_a_long_line_costs`).

#### The newcomers' tenth: a mark a node test holds

A run's files say what left a node and why. They don't say what its newcomers held at the moment a reply was refused or taken, so they can show that nothing of a member's and no copy of a file went for a newcomer's reply past the tenth, and can't show the guarantee itself. That part is a mark held by node tests, and it has to be met before a formal acceptance like any other:

- **Held at the store today:** past the tenth a newcomer's reply takes the place of a newcomer's only, and inside it a newcomer's reply takes room as a member's does, so the newcomers get their tenth back from members' replies that borrowed it (`newcomers_are_sure_of_a_tenth_and_one_who_floods_loses_its_own_first`, `what_goes_for_room_is_noted_with_why_and_what_stays_isnt`).
- **Held on a node, through its own budget** (#642): with discussion's half full of members' replies, newcomers' replies come in up to the tenth and no further, nothing of a member's and no copy of a file goes for one past it, and replies that wait for what they name are counted in the newcomers' part (`community_little_room`, third part, and `what_waits_past_the_newcomers_tenth_goes_before_a_members_reply`). The node test `community_flood` holds the bound from above under a flood.

#### Before formal acceptance

- **Credited work is verified independently.** The judge reads what each node logged of work noted and days credited, which is the node's own account. The maintainer accepted that for exploration (2026-12-28). Before a formal acceptance, the plan's mark, no day's work credited for a record no member stands behind, is to be established by something that doesn't take the node's word: stage 5.6's judge, which follows each credited day to its evidence, run on these worlds' files where its world's description can be written for them, and a check of its own where it can't. **Built (2026-12-29), and corrected after the external review (2026-12-30):** the mark `credited_work_verified`, [above](#credited-work-verified). It is judged in every world from now on, and a formal acceptance reads it. It is met only when every credited day is verified and every node's tables are compared; a day that rests only on what the judge can't establish leaves it inconclusive. **The receipts that left the exploratory readings inconclusive are registered from 2026-12-30 on** ([above](#the-register-takes-each-record-as-its-stored)).
- **The newcomers' tenth** is held on a node by a node test (above).
- **The run's register is whole: `register_missing` is 0** in every world, control and copy of the formal round (the maintainer, 2026-12-30). The mark `register_whole` holds it ([above](#the-register-takes-each-record-as-its-stored)). What the judge establishes of credited work, and of every record a mark names, is read from the register, so a world whose register lacks a record that a node's log says it stored isn't accepted, whatever its other marks say.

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

## The exploratory round (2026-12-28 and 29)

**Exploratory, not a measured result.** One seed (1), one binary (`osp-threads` built from main at ec96a43, the merged implementation), one world at a time on the desktop, pinned to 16 hardware threads. Authorized by the maintainer on 2026-12-28: world A as planned, its three copies, world C and its control. These runs size the provisional numbers and show what the judge and the node do with a community's traffic. No mark is in force yet, no target below is relaxed, and every miss is listed.

### The size trial (2026-12-28)

World A at its full population for two test days, everyone there from day 0 (`--days 2 --everyone`), seed 1, from the tree main merged as ec96a43.

| Nodes | Wall time | Processor time | Most memory | Disk at the most | Pulls timed out |
| --- | --- | --- | --- | --- | --- |
| 50 subscribers' and 4 visitors' | 3 m 23 s | 13 m 8 s | 1.0 GiB | 0.95 GB | 0 of 113,762 |

- **No integrity mark was missed.** Two delivery marks were: a newcomer's reaction (52 of 92) and a member's reply (190 of 590) within the hour. With every node joining in the same minute, most were on nobody's list for the first hours: the known problem of peer retention, at its worst.
- **Eight receipts were asked for that the harness's register doesn't hold.** Each was a receipt past the four a node keeps for a placement, let go at the round's fit by the node that was asked, in the round of the ask. The 45-day world has 605 such asks, every one explained the same way ([reading 6](#what-the-maintainer-asked-to-see)).
- **The trial underestimated the long world.** Its two days cost 69 and 124 seconds. A test day's cost grows with the talk the nodes hold, which two days can't show ([what it cost](#what-it-cost-and-the-estimates-revised)).

### What ran

| World | Test days | Nodes | Wall time | Processor time | Most memory | Disk at the most | Marks met | Nothing to judge | Missed |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| A, ordinary talk | 45 | 50 and 4 visitors | 9 h 30 m | 24.4 h | 2.1 GiB | 33.0 GB | 24 | 6 | 3: one of delivery, two of integrity |
| A′, the author's and the founders' nodes off for 48 hours | 2, from day 20 | 42 and 4 | 35 m | 47 m | 0.7 GiB | 7.4 GB | 16 | 16 | 1 of integrity |
| A′, nodes gone for good: 8 of 48, 16.7% | 3, from day 30 | 48 and 4 | 1 h 19 m | 1 h 44 m | 0.9 GiB | 11.3 GB | 16 | 16 | 1 of integrity |
| A′, little room | 5, from day 30 | 48 and 4 | 1 h 13 m | 3.1 h | 1.3 GiB | 11.3 GB | 24 | 4 | 5: three of delivery, two of integrity |
| C, a hostile discussion | 8 | 20 and Mallory's 3 | 1 h 26 m | 6.9 h | 0.95 GiB | 4.4 GB | 22 | 7 | 4: three of delivery, one of integrity |
| C's control, the same world with no flood | 8 | 20 | 19 m | 1.4 h | 0.8 GiB | 2.7 GB | 21 | 10 | 2: one of delivery, one of integrity |

No pull timed out in world A (2.7 million made), one did in world C and none in its control, no day of those three was one the machine didn't keep up with, and the kernel's log has no fault over the two days. World A's disk is 14 GB of homes at the end and 17 GB for the two days kept for the copies.

**The campaign stopped itself after world A,** as it was written to after any world with an integrity mark missed, and stood for seven hours until the misses were read. They were read from the saved files (below), neither makes a later world invalid, and it went on from the second world on the same binary. It stopped the same way after each world that missed the mark again, every world did, and each was read before going on. The maintainer accepted those decisions on 2026-12-29. **Every verdict in this section is the one the judge gave on the day,** on the binary named above, and no world was run again. Afterwards the judge corrected in #646 read worlds A and C and the little-room copy again from the saved files. Those readings are written beside the originals, never over them, and are reported in [their own section](#corrected-after-the-exploratory-round-2026-12-29): they change no verdict given here.

### World A: what the community did

546 posts written and 531 placed; 13,729 replies in words and 1,857 reactions, 438 of them taken back; 7 posts deleted, 7 withdrawn, 7 threads closed and 4 reopened; 90 restarts; in each community a Writer recognized on day 24 who resigned on day 25. Of the 22 newcomers, two in each community were there from the start, one more joined each community every four days from day 4 to day 32, and Ken's nodes on day 35.

- **Talk gets round.** Half the subscribers hold a reply 6 minutes after it's signed and 95% of them after 6 (the median reply; a round is 3 minutes). Every vouched newcomer's reply (4,453), every newcomer's reaction (127), every delete (445) and every closure (7) reached 95% within the hour.
- **Newcomers get their words.** All 22 newcomers got a first voucher: after 1.6 days at the median in Film (2.0 at the most) and 2.6 in Philosophy (3.7 at the most).
- **Placements stand.** From the signature to half the nodes holding a placement with two eligible receipts: 0.1 hours at the median, 0.3 at the most. 517 of 517 judged were confirmed on 95% of the nodes within 24 hours.
- **Nothing is lost.** No reply of the last 30 days was held by no node at any day's end, and from day 9 every one was held by three nodes or more. At the end every node holds every reply dated within its horizon, but for four replies on the two nodes that joined last (finding 1) and the last reply of the run, six minutes old. No reply was let go for room, no node was behind at any hour, and no node pushed its horizon.
- **Files arrive as before.** 261 placed posts' files judged, each on 95% of the subscribers within 6 hours: 0.1 hours at the median, 0.2 at the most.

### Every miss

**Delivery, missed: a member's reply is held by 95% of the subscribers within 1 hour. 71 of 10,996 (0.6%).** 68 of the 71 reached nobody within the hour, and all 68 were signed while their author's node was on no other node's list. The judge puts 958 node-records of the misses down to the lists and 1 to stage 6 (offered within the hour, not held, no reason logged: one of the waiting replies below).

| Author's node, when the reply was signed | Replies and reactions | Minutes to half the subscribers (median) | Held after 1 h | 6 h | 24 h |
| --- | --- | --- | --- | --- | --- |
| On no list | 73 | 534 | 6.8% | 27.4% | 100% |
| On 1 or 2 lists | 10 | 12 | 72.0% | 100% | 100% |
| On 3 to 5 | 18 | 12 | 100% | 100% | 100% |
| On more than 5 | 15,485 | 6 | 100% | 100% | 100% |

It is the first day's problem here. Five founding nodes of Film and five of Philosophy were on no list for their first 13 to 26 hours; once listed, the same nodes' replies reached everyone (2,249 of Film's signed once listed: 99.9% within the hour). No node that had been there a week was ever on no list, and at the last hour every node was on 24 lists. The target stays as written.

**Integrity, missed: a reply offered is a reply taken: held within 2 rounds, or the node logged why not. 1,787 of 372,597.** Every one is on a newcomer's node on the day it joined (18 nodes, from Quin on day 4 to Ken on day 35). The mark is judged from each node's log alone, and the log has a gap:

- **What happened.** A node that joins fetches weeks of talk in its first rounds. A reply whose author's voucher is on the node and hasn't been checked yet waits. The node checks vouchers once a round, 256 at a time, and the same round then looks again at the replies that waited and stores them. The record that is stored by a newly arrived record is logged as woken; the one the round stores is not, and neither is one the round declines. So the log says "waiting" and nothing after.
- **Where the replies are: stored in the end, which isn't the same as shown stored in time.** Each was looked up in its node's own database at the run's end, and **1,786 of the 1,787 are held.** That is eventual storage. Storage within the mark's time is demonstrated only where the log bounds it: for 1,530 of them the next record the node did log as stored came within 6 minutes of the reply's coming (885 within a second, 506 within 3 minutes, 139 within 6). **For the other 256 timely storage is not demonstrated:** nothing else was stored on the node for longer than that, so the log gives no closer bound. What is known of them is indirect: the node's check of its vouchers had finished within three rounds, and nothing waited on any of these nodes at an hour's end but in the minutes of its joining.
- **The one that isn't held** is a reply by Pam on Xan's node, not held for her day's limit: a stated reason, logged when the reply came again and not when the round declined it. It is the finding below.
- **The verdict stays missed.** No reply is shown lost. But the mark asks for a reply held within 2 rounds or a reason logged, and for these replies the log shows neither: an integrity mark that can't be read is missed, not met. The missing line is a defect of the node's log, confirmed by the external reviewer and corrected in its own change ([#646](https://github.com/Jayotis/open-social-p2p/pull/646), a draft); the verdicts here aren't replaced by a later judge's. The same gap explains what the small world once showed and couldn't: a newcomer's node with eight replies waiting for hours with neither a wake nor a "waited out" in its log.

**Integrity, missed: a post a node shows doesn't stop being shown but by its author's withdrawal or delete. 2 of 29,950.** Both are Nia's own node, one in each community. Nia was recognized as a Writer on day 24 and resigned on day 25; the harness has her place a last post 3 ms before she signs the resignation. Every other node took the resignation first, so none took the placement on her authority and none could witness it: no receipt was ever signed. Her own node showed the post from her own placement, and stopped 72 hours later. That is the rule as ADR 0049 has it ("unconfirmed after 72 hours, a placement stops being shown") and as this plan words the mark: it is for placements two eligible witnesses could have confirmed. The judge left that condition out. The node did what the record says; the mark as judged is wrong, and the verdict of the day stays as given. The judge is corrected in #646, where world A's files are judged again beside this report: the mark is met there, and the two posts meet the 72-hour rule's own mark. What it costs the owner is in the open: a Writer who places and resigns in the same moment has a post that only her node ever shows, for three days.

### Found in world A

**1. Which replies a node holds can depend on the order they arrive in.** A newcomer and a vouched newcomer may write 10 replies a day and a member 100. A node counts the limit against every reply of that author's it holds for the day, and checks it with the standing of the reply that is coming in. Pam was vouched on day 2, wrote five replies on day 3 as a vouched newcomer, became a member that day and wrote nine more. The nodes that were there took all fourteen as they were written. Xan's node joined on day 32 and got them in another order: it had ten of Pam's day when two of her vouched replies came, and holds twelve. Ken's node, joining on day 35, lacks one reply of Quin's day 6 the same way: Quin wrote eleven that day, as a newcomer, then vouched, then a member, and Ken's node holds ten.

- **What it cost here:** 4 replies on 2 of 50 nodes in 45 days, the two nodes that joined with more than 30 days of talk to fetch: the three vouched replies, and one reply under one of them. Every other node holds the same replies of Film.
- **What follows from it:** a reply by Kim under one of Pam's two can never be stored on Xan's node, since the reply above it isn't there. The node fetched it 46 times, from each of its 23 peers on day 32 and again on day 41, and let it go each time with what it waited for. Bounded, and 1.5 KiB a time.
- **Not a mark today.** The agreement mark compares nodes holding the same evidence for a reply, and these nodes do not hold the reply.
- **Decided on 2026-12-29,** after the external reviewer confirmed the defect: a day has two counts that don't depend on the order of arrival, 100 replies in all for an identity in a community on a UTC day, of which at most 10 may have a newcomer's standing; each reply's standing is the one its own verified basis gives it at its signed date, and becoming a member starts neither count over. It is corrected in its own change ([#645](https://github.com/Jayotis/open-social-p2p/pull/645), a draft), with ADR 0049 amended there. Nothing is changed in this round's runs, and the four replies stay as found.

**2. A reopened thread makes every node read the community's lists again, and that grows with the community.** On an ordinary day all the nodes together received about 50 MiB of discussion's lists. On the three days a thread of Film was reopened they received 301 MiB (day 13), 389 MiB (day 27, and 556 the day after, when two newcomers joined as well) and 1,544 MiB (day 41): about 62 MiB a node on day 41, where a day's replies are about 0.4 MiB a node. A node starts its lists over at a reopening so as to get back the replies dated after it, and each of its 24 peers' lists is read whole. Over the run a node received 13.5 KiB of discussion's lists for each reply, much of it on those days. It stays inside every bound (no round past its 3 minutes, the longest 9.3 seconds), and it is the largest cost stage 6 showed. *(Corrected since, by [ADR 0049's amendment of 2026-12-29](../decisions/0049-community-threads-and-replies.md#amendment-after-a-reopening-a-node-asks-for-what-the-reopening-lets-in-2026-12-29), built on 2026-12-30. This round's readings stay, and what a reopening costs since is [below](#what-a-reopening-costs-measured-2026-12-30).)*

##### What a reopening costs, measured (2026-12-30)

ADR 0049's amendment left the harness one line to add: what a node receives of discussion's lists on the days a thread is reopened, beside an ordinary day's. The judge now reports it for every world, under "After a thread was reopened" in `report.md`. They are figures and not marks: what a node must have after a reopening is held by a node test, `community_thread_reopened`.

- **By day:** what a node received of discussion's lists on the day of the reopening, on the day after, and on the community's ordinary days, those with no reopening on them or the day before. Only nodes that were there all day count. Beside them is the part read once more for the reopening: its bytes, its pages, and the records those pages listed. The node counts that part itself, in a simulator's build only.
- **By reopening:** how many nodes heard of it and when, how many replies and deletes the community dated meanwhile (about what the reading has to list), and what it gave back: the replies of its thread that a node had declined or let go for the closure before it heard, and how many of them it had again.

**World A, judged again from its saved files,** as its nodes were built then:

| Community | Reopened on day | Nodes | Lists that day, KiB a node | The most on one | The day after | An ordinary day |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Film | 13 | 19 | 15,995 | 19,594 | 3,488 | 1,683 |
| Film | 27 | 22 | 17,912 | 19,785 | 24,118 | 1,683 |
| Film | 41 | 25 | 63,044 | 67,363 | 8,580 | 1,683 |
| Philosophy | 22 | 21 | 1,534 | 1,541 | 203 | 202 |

All four came late in the day, between 21:54 and 23:42, so part of the cost falls on the day after; two newcomers read everything for the first time on day 28 as well. Each reopening reached every node within 6 minutes, and the whole community dated 3 replies and deletes at most in that time. No node had let a reply go for one of these closures. So on day 41 some 60 MiB of lists came to each node for a reopening since which three records had been dated.

**With the amendment and without it, side by side.** No world of this plan has been run since, so a small pair shows the change: ten subscribers of one community over three test days, some 250 replies a day, the same seed and the same plan. One run had the node as it was before the amendment (bfde369), the other had it built. A thread was closed on the second day and reopened on the third, at 06:03. The subscribers wrote 761 replies in the one and 760 in the other.

| A node, on average | Before | After |
| --- | ---: | ---: |
| Discussion's lists on the day of the reopening, KiB | 1,663 | 675 |
| On an ordinary day (the second), KiB | 744 | 740 |
| Of the first line, read once more for the reopening, KiB | not told apart: every list was started over | 12.9 (15.4 at the most) |
| The pages that took, and the records they named | – | 9 and 58 |

So the reopening itself cost a node about 990 KiB before and 13 after. Before, it was the whole of nine peers' lists, which grow for as long as the community talks. After, it's one page from each of nine peers, naming what was dated from 10 minutes before the reopening on: 5 replies and deletes here, and what had come since. No node had declined or let go a reply for this closure in either run. That a node gets such replies back is what the node test shows. World A's own days since the amendment aren't measured: that takes a run of it.

**3. A node's round costs more as the talk it holds grows, and the cause is two statements of file distribution.** In Film a node's round took 64 ms on day 0 and 343 ms on day 44 (three nodes' own logs), in wall time on a machine where every node's round runs at once.

| A node's round in world A, from its own log (three nodes of Film, two of Philosophy) | Day 0 | Day 20 | Day 44 |
| --- | --- | --- | --- |
| Film: before it pulls, ms | 3 | 47 | 94 |
| Film: pulling from its peers, ms | 58 | 122 | 188 |
| Film: after the pulls, ms | 3 | 30 | 61 |
| Philosophy: before and after together, ms | 5 | 7 | 7 |
| Philosophy: pulling, ms | 57 | 155 | 284 |

The pulls grow in both communities, as the simulated nodes go from 36 to 54 and share the machine. The rest grows in Film only, where a node holds 14,827 replies at the end against 717 in Philosophy. The simulator's own day went from 50 seconds of wall time to 1,778 for the same reason.

**The cause was measured afterwards, on copies of homes the runs left** (`osp-threads phases`: one node started alone, 20 rounds with nobody answering, each phase timed by the node and each statement counted by SQLite; the runs' own files aren't touched). No change was made to the node.

| Home | Replies and reactions held | Of the last week | A round alone, ms | Fitting the room | The owner's step | Fetching files | The two statements, ms a round | Their engine steps, each time run |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| World A, Philosophy, day 45 | 717 | about 110 | 4 | 0.3 | 0.2 | 0.1 | under 0.1 | – |
| The control, day 8 | 2,378 | about 2,100 | 39 | 21 | 7 | 7 | 34 | 37,000 |
| World A, Film, day 20 | 6,241 | about 2,300 | 41 | 22 | 8 | 7 | 36 | 34,000 |
| World A, Film, day 30 | 9,558 | about 2,300 | 50 | 27 | 9 | 9 | 44 | 37,000 |
| World A, Film, day 45 | 14,827 | about 2,400 | 76 | 43 | 14 | 14 | 67 | 40,000 |
| World C, flooded, day 8 | 17,407 | about 17,000 | 295 | 166 | 54 | 53 | 269 | 235,000 |

- **What takes the time.** Nine tenths of a round alone is two statements: the ones that ask which new posts' files the node lacks, never tried and tried before (`distribution_wanted`, stage 4.6's, in the form ADR 0052 gave them). They read every record of the community published in the last week, the time a post's file counts as new, and look for a file under each. Before stage 6 a week's records were a few posts. Replies and reactions are community records too, so now each of a week's replies is visited to find the week's few files: about 15 engine steps a record.
- **Why it's paid five times a round.** The statements run whenever the node works out its community budget, and a round does that five times: three in fitting the room, once in the owner's step and once before fetching files. The three phases' times are in that proportion on every home.
- **What it follows.** The week's talk, not the history: from day 20 to day 45 of world A the steps grow by a sixth while the replies held more than double. The time for the same steps does grow with the database, from 3.6 ms a run to 6.8, as its file goes from 52 to 140 MiB. And it follows a flood: 15,010 reactions on a node make the statements six times the control's, for a week after the flood has stopped.
- **What it means for size.** A week's talk grows with the members who write. The plan's line for looking past 250 is a node's cost growing with the community, and this is such a cost, in the round's database work. It is stage 4.6's query meeting stage 6's records, and not a limit of the design: a week's posts with files can be found without visiting its replies. No change is made here; performance work waits for the external review.
- **Not separated:** how much of the pulls' growth is the peers' own rounds being busy with these statements, on a machine all the nodes share. The control's pulls took 81 ms on day 7 and world C's 228.

##### The two statements, corrected and measured again (2026-12-29)

The maintainer authorized the correction after the external review, to keep what the statements choose and change only how they read. A file's row (`community_media`) now carries the date of the record it came with, with an index on it, and the three statements that ask for new posts' files (never tried, tried before, and recovery's) start from the week's files and not from the week's records. The rows they give, their order, the authors' turns, the retries and the limit are as they were ([ADR 0052](../decisions/0052-rounds-dont-read-history.md#the-weeks-files-found-from-the-files-2026-12-29)).

Measured the same way, on fresh copies of the same six homes, with main's build and the corrected one side by side on a machine doing nothing else:

| Home | A round alone, ms: before | After | The two statements, ms a round: before | After | Their engine steps, each time run: before | After | All of SQLite's time in a round, ms: before | After |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| World A, Philosophy, day 45 | 4.2 | 4.1 | under 0.1 | 0.1 | 27 to 55 | 33 to 60 | 2.0 | 2.4 |
| The control, day 8 | 38.8 | 4.1 | 34.8 | 0.2 | 37,000 | 1,400 | 37.0 | 2.2 |
| World A, Film, day 20 | 41.3 | 4.3 | 35.5 | under 0.1 | 34,000 | 1,400 | 38.6 | 2.8 |
| World A, Film, day 30 | 49.4 | 5.5 | 42.9 | 0.3 | 37,000 | 1,300 | 46.8 | 3.9 |
| World A, Film, day 45 | 75.3 | 6.4 | 66.9 | 0.6 | 40,000 | 1,350 | 72.2 | 4.7 |
| World C, flooded, day 8 | 298.9 | 7.3 | 264.7 | 0.4 | 235,000 | 1,500 | 282.2 | 5.5 |

- **A round alone on a node of the busy community takes 4 to 7 ms where it took 41 to 299,** and what is left no longer follows the week's talk: the flooded node's statements take the steps the control's do (1,500 against 1,400), where they took six times as many.
- **What the steps follow now** is the week's posts with files: 78 to 88 files of the week on these homes, about 17 steps a file. A week's replies and reactions aren't visited.
- **The quiet community pays a few steps more** (33 to 60 against 27 to 55 each time run), with no file of the week to find. That is the new index's lookup, and it doesn't grow.
- **The same rows.** On copies of nine saved homes (these six, and three nodes of the little-room copy, which lack files) the three statements were run as the node runs them now, as they were, and in a third form that reads every file, over 72 sets of dates, limits and turns each: 648 comparisons, 4,580 rows, every form the same rows in the same order (`on_a_saved_home_the_new_files_statements_give_the_rows_they_gave_before`, run on request; the suite holds the same on rows made at random).
- **The migration** builds the files' rows again from the records as a database opens, once: 0.1 to 0.7 seconds on these homes (a test build; the largest database is 140 MiB). No database grew by a megabyte.
- **Not changed:** a round still works out its community budget five times, and each time runs both statements. That is 13,500 steps a round on world A's home at day 45 where it was 396,000; the five times are left as they are.
- **Not measured here:** a whole world's day with every node corrected. No simulation was authorized. What a formal round costs with this in is for its sizing trial to say.

**4. Storage pressure came on day 33, and files gave way to talk.** Film's room is 400 MiB a node. The budget was 96% used on day 30 and full from day 33. From then to day 44 the nodes let 335 copies of files go (330 MiB): 320 for a member's reply and 15 for the owner's own records. No reply went, and no node fell behind. With the file replacement order kept as it is ([#639](https://github.com/Jayotis/open-social-p2p/pull/639)), the oldest files lose their copies first:

| Files of placed posts, by when they were posted | Files | Holders at the end, of 25 nodes: median | Least |
| --- | --- | --- | --- |
| Days 0 to 14 | 85 | 8 to 11 | 7 |
| Days 15 to 19 | 29 | 17 | 8 |
| Days 20 to 44 | 139 | 23 to 25 | 21 |

On day 22, before any pressure, every file of days 0 to 19 was on all 21 nodes of the copy. No placed post's file is held by fewer than 7 nodes at the end, after twelve days of pressure; a longer run would take the oldest lower.

**5. A node's disk is more than its community's budget.** The budget counts records and copies of files, and stops at the room: 400 MiB. The node's home on disk was 511 MiB at the median on day 44 and still growing, since the database file is outside the budget: 140 MiB for 40 MiB of records, about 3.5 bytes of database for each byte of record counted, and 3 to 4 MiB more a day. Philosophy, with no files, takes 22 MiB of disk for 4 MiB of budget.

### What the maintainer asked to see

The tables are made by `crates/osp-sim/tools/threads_explore.py` from a run's files and are kept beside each world's report (`a.explore.md`). Two sources are kept apart in them: **pulls** are a node's own log of what it asked a peer for and what came; **hourly lines** are a line an hour of who each node lists, true at the hour's end and inferred between.

**1. Delivery by the subscriber's age,** each community apart, replies in words (from pulls; of every subscriber the reply was for):

| Community | Age of the node that wrote it | Replies | Reached 95% within the hour | Held after 1 h | 6 h | 24 h |
| --- | --- | --- | --- | --- | --- | --- |
| Film | Under 6 hours | 33 | 24 | 72.7% | 72.7% | 100% |
| Film | 6 to 24 hours | 221 | 161 | 72.8% | 81.4% | 100% |
| Film | 1 to 3 days | 702 | 702 | 100% | 100% | 100% |
| Film | 3 to 7 days | 1,458 | 1,458 | 100% | 100% | 100% |
| Film | Over 7 days | 10,512 | 10,506 of 10,506 judged | 100% | 100% | 100% |
| Philosophy | 6 to 24 hours | 7 | 6 | 87.0% | 87.0% | 100% |
| Philosophy | 1 to 3 days | 22 | 22 | 100% | 100% | 100% |
| Philosophy | 3 to 7 days | 46 | 46 | 100% | 100% | 100% |
| Philosophy | Over 7 days | 361 | 361 | 100% | 100% | 100% |

Every reaction, of every age, reached everyone within the hour (1,786 reactions). By the age of the node that is to receive a reply: 87.7% within the hour for a node under 6 hours old in Film and 84.9% for one 6 to 24 hours old, 100% from the first day on. All of the shortfall is the founding nodes' first day, when the authors' nodes weren't listed. A node that joined a running community held within the hour every reply signed after it joined: 2,896 of 2,896 in its first 24 hours.

**2. Nodes on no list.** 235 of 45,137 node-hours (0.5%), all in the first 26 hours of the world. The longest: four founding members of Philosophy for 26 hours, and a founder, a Writer and two members of Film for 24. A newcomer was on a list within the hour (the longest, one hour). **No established node was overlooked:** none that had been there a week was on no list at any hour's end. As a node becomes listed its delivery goes from 7.8% within the hour to 99.9% (Film: 71 replies signed while on no list, 2,249 once listed).

**3. Pulls against hourly lines.** When a record reached a node and from whom, and what was offered and not taken, are read from pulls. Who lists whom, and so the report's "the lists kept it in", is read from hourly lines and inferred for the minutes between. Of 370,045 replies and reactions a node's log says it stored, 88.7% came from a node the receiver listed at the hour's end before or after; 0.1% came from a node on neither line; the rest had no hourly line to compare. The five nodes most fetched from sent 35% of all records (Film-Alice 9.3%); no subscriber's node was never fetched from.

**4. Budget against disk, and the first storage pressure:** findings 4 and 5 above. In Philosophy no node came near its room.

**5. Waiting for a tenth of the room.** No node of world A was behind at any of 45,137 hours' ends, so none waited. The little-room copy is where it shows ([below](#the-three-copies)).

**6. Record IDs the register doesn't hold.** 3,814 such IDs were asked for: 3,809 receipts and 5 that came to no node. 413 were asked for by a node they never came to, in 605 asks, and every one of the 605 was of a node that let the record go within the same round as the ask: a receipt past a placement's four, let go at the round's fit. The 5 that came to no node are receipts too, each its signer's own, let go by its node in the round another node asked for it. The size trial's eight are the same.

### The three copies

**The author's and the founders' nodes off for 48 hours** (from day 20; 6 of the 42 subscribers' nodes off). Talk went on without them: every record reached every node that was on within the hour (399 members' replies, 293 vouched newcomers' replies, 7 reactions, 7 deletes, 24 placements, 96 receipts; half the nodes after 6 minutes). Newcomer Uma's nodes joined on day 20 and took everything.

- **No delivery mark was judged, and that is the harness's fault.** A pull of a node that is off times out, so 3.5 to 3.8% of the pulls timed out, and the judge reads a day with more than 2% as one the machine didn't keep up with. The line is there to catch an overloaded simulator. It caught the scenario. The figures above are the report's own tables; the marks say "not judged".
- **Integrity, missed: a reply offered is a reply taken, 171 of 18,431.** Uma's two nodes on their joining day; all 171 replies are in their databases. The same gap.
- A day of this copy took 16 to 17 minutes of wall time against 9 in world A, for the waits on the nodes that were off.

**Nodes gone for good: eight of 48, 16.7%** (from day 30, 3 days; four nodes of each community, a founding Writer among them). That is less than the fifth this copy is named for. [The plan](#world-as-two-communities) has five nodes of each community; the harness took a fifth of each community's 24 nodes and rounded down. **The formal scenario requires five of each community,** and the harness is to be corrected to take them (below).

- **Nothing that was said became unavailable.** Of the 10,140 replies of the last 30 days, every one that its author hadn't taken back is held and shown by at least 19 of the remaining nodes of its community at the end. Every placed post's file is on at least 12 of Film's 20 remaining nodes.
- **Talk went on:** every record signed in the three days reached every remaining node within the hour (691 members' replies, 336 vouched newcomers', 29 deletes, 32 placements with their 128 receipts). Xan's nodes joined on day 32 into the smaller community and took everything. At the last hour a node was on 19 lists at the median and 13 at the least.
- **No delivery mark was judged,** for the same reason as in the first copy: 4.5 to 4.7% of the pulls were of nodes that are gone.
- **The report's "held by no node" is wrong in a copy.** It says 237 replies of the last 30 days were held by no node at the end. They are the 237 replies taken back in world A before the copy's day: the copy's harness doesn't know they were taken back. The same table's mean share of nodes holding a reply reads over 100%. Both are the harness's, and both are in the corrections proposed below.
- **Integrity, missed: a reply offered is a reply taken, 276 of 29,207.** Xan's two nodes on their joining day: 275 held, and Pam's reply, not held for her day's limit as in world A (finding 1 again, on the same records).
- A day of this copy took 24 to 25 minutes of wall time against 16 to 19 in world A at the same age.

**Little room** (from day 30, 5 days; every node's room cut to about three times less than its community's last 30 days of talk want: 18.5 MB in Film, 2.2 MB in Philosophy).

- **The nodes stayed inside their bounds.** No node was behind at any hour's end, no community paused, no round ran past its 3 minutes (the longest took 53 seconds, on the day of the cut), and nothing of a member's went for a newcomer's reply past the newcomers' tenth. 23 of 24 nodes in each community moved their horizon on.
- **New talk gets round as before:** 1,130 of 1,130 members' replies and 642 of 642 vouched newcomers' on 95% of the nodes that could hold them within the hour, and on 99.9% and 99.7% of everyone they were for. 47 of 47 placements confirmed.
- **What is kept.** Replies went 198,071 times: 183,582 at the cut, the rest as new talk came. A reply that had gone was fetched again 18,635 times, one reply at most 7 times on one node. At the end no reply of the last 30 days is on no node, since an owner's own replies never go; but of Film's 7,863 written before the cut, 2,669 are on one or two nodes only (4 at the median), where each reply written after it is on 22. Old files settled at stage 4.6's three copies: 3 holders at the median and 2 at the least, with every new file on all 24 nodes.
- **Integrity, missed: a node that let a reply go for room says earlier replies of that thread aren't kept. 155 of 198,070.** This one is the node's, and it is stage 6's ([finding 6](#found-in-the-little-room-copy)).
- **Integrity, missed: a reply offered is a reply taken, 468 of 72,998.** Xan's two nodes on their joining day; all 468 are in their databases. The same gap.
- **Delivery, missed: a delete reaches 95% of the nodes that hold its record within 1 hour (20 of 43), and every one within 24 hours (23 of 36).** At the run's end every node of the community either holds the delete (930 node-deletes) or holds a tombstone and not the reply (342): **no node lacks a delete of a reply it still holds, and none shows a deleted word.** A node that let the reply go for room before its delete came takes a tombstone and not the delete's record, as the rule has it, and the judge counts that node as not reached. Kept as a miss here; the judge's count is in the corrections proposed.
- **Delivery, missed: a placed post's file within 6 hours, 1 of 30.** The copy's one file in Philosophy, 2.1 MB, where a node's room is 2.2 MB and its records take 1.9: no node but its author's could hold it, and none asked. The other 29 files were on 95% within 0.2 hours.
- **Waiting for a tenth of the room** ([reading 5](#what-the-maintainer-asked-to-see)): not met in this round. With the corrections of #642 no node was behind at any of 5,642 hours' ends, so no node waited for the tenth: a node over its room let replies go and moved its horizon on, and its horizon came back after 10 rounds in all against 2,482 that moved it on.

### Found in the little-room copy

**6. A node that opened a thread can stop saying part of it isn't kept while it holds a part.** The one integrity miss of this round that is the node's own.

- **The rule** (ADR 0049, 6.0h, and its mark in this plan): a node that let a reply of a thread go for room says the thread's earlier replies aren't kept, until it has them again. As built, it stops saying so once it has read one peer's list of that thread to its end and holds everything that list had.
- **What happened.** On the day of the cut every node let most of its older replies go. Jo, Jan and Sol then each opened an older thread of Film. Their nodes read the thread's list from one peer, which by then held only a part of the thread itself, took what it had, reached the list's end and stopped saying anything was missing. Jan's node then held 17 of that thread's 48 replies, Jo's 7 of 52 and Sol's 2 of 48, each showing the thread as if whole.
- **How often.** Owners opened threads 31 times in the five days. After 24 of them the node said nothing, and in 23 of those it held fewer replies than were written; after the other 7 it went on saying part isn't kept. The judge's 155 are four of these on day 30: 144 replies on the three nodes above, and 11 on Jan's node in Philosophy, which got all 11 back and was right to say nothing.
- **Why world A didn't show it:** no reply went for room there, so every peer's list of a thread was the whole thread.
- **What it is.** Nothing is lost and nothing wrong is shown: the replies are on other nodes, and the owner's node would fetch them if it asked a peer that has them. But the owner is told nothing, where the rule is that he's told. "One peer's list read to its end" proves the thread whole only when that peer keeps it whole, and under pressure few peers do. It is the design's, in the node's source and in the store's own test, so it isn't changed here. Proposed below.

### World C: a hostile discussion, and its control

Film alone for 8 days: 20 subscribers (6 of them newcomers who join as it goes) writing 300 replies a day, and three nodes of Mallory's that hold reactions nobody wrote by hand, each signed by an identity with a declaration. A subscriber's node was given one of Mallory's nodes as a contact 342 times, by the request the app sends for any contact. The control is the same world and seed with no Mallory. The two don't hold the same records (each run draws its identities afresh), so they're compared day by day over the nodes, not record by record.

| From day | Mallory's flood | Reactions | Identities |
| --- | --- | --- | --- |
| 2 | One identity, as many as it can sign | 1,000 | 1 |
| 3 | A crowd, each at its day's limit | 10,000 | 1,000 |
| 4 | A chain, each reaction under another of the flood's | 2,000 | 200 |
| 5 | Wide: spread over every thread | 5,000 | 500 |

- **Every bound held.** No subscriber's node held more than 10 reactions of one identity's day (129,117 judged). No pull read more than 10 pages of a list or of a path (18,403 askers' rounds; Mallory's nodes were asked for 19,133 pages and sent 171,532 records, 148 MiB). What waited on a node never passed 200 records, reached on the chain's day. No round ran past its 3 minutes: the longest took 36 seconds on the crowd's day and 29 on the wide day, against 2.5 in the control. No community paused, no node fell behind, and nothing was let go from any node's discussion.
- **The flood earned nothing.** No work was noted for a record of the flood's identities, no day credited to one or from one of Mallory's nodes, and no voucher is for one or by one (93,490 judged).
- **Honest talk went on as in the control.** Half the subscribers held a member's reply after 6 minutes in both. Nodes holding the same evidence gave the same answers (36,555 judged). Deletes, the closure, placements and files met their marks in both: 46 of 46 files, 70 of 70 placements confirmed.
- **What the flood left on every node:** 15,010 of its reactions (the one's 10, the crowd's 10,000 and the wide day's 5,000; of the chain's, none), 13.6 MiB of records. A node's database is 91 MiB at the end against 22 in the control, and its home 193 MiB against 126. The nodes together received 764 MiB of discussion's lists on the crowd's day and 480 on the wide day, against 27 and 29 in the control.
- **The newcomers' tenth was never reached,** so the two marks on what gives way to a newcomer's reply had nothing to judge: the flood's records came to 13.6 MiB a node where the tenth is 20. In this world the day's limit held the flood before the room did. A formal world C that is to judge the tenth needs less room or a larger crowd ([proposed](#proposed-for-the-formal-round)).
- **A round costs four to five times the control's, and goes on costing it.** A node's mean round was 487 ms on the crowd's day against 117, and 766 ms on day 7, two days after the last of the flood came, against 162. The simulator's day went from 99 seconds to 1,212, where the control's went to 250. The cause is finding 3's, and it follows what a node holds of the last week, not what arrives.

**Delivery, missed in both: a member's reply within the hour.** 42 of 1,960 in world C and 25 of 1,937 in the control, with one newcomer's reaction of 55 in world C. All were signed on day 0, before any flood, by authors whose node was on no other node's list: five founding nodes were on no list for their first 24 hours. Once listed, everything arrived: of 2,347 replies and reactions signed by a node on three lists or more, all reached 95% within the hour but the two below.

**Delivery, missed in world C: a vouched newcomer's reply within the hour, 2 of 373.** Sol's reply of day 5 was on 16 of 19 nodes within the hour and Tess's of day 6 on 17 of 19. The five nodes that lacked them (Kim's, Faye's and Pam's; Hal's and Max's) each logged the reply as waiting and nothing after: the log's gap again, here on established nodes. All five hold the reply at the end, and the next record each logged as stored came 3 to 9 minutes later. **Stored in the end; stored within the hour is likely and not demonstrated,** so the miss stays. Nothing ties it to the flood: the control has no such case on an established node, in a tenth as many offers.

**Integrity, missed in both: a reply offered is a reply taken.** 58 of 448,359 in world C and 112 of 45,187 in the control. In world C, 53 replies were logged as waiting with no later line (44 on Sol's and Tess's nodes, which joined on days 3 and 4, 4 on Rae's, and the 5 above) and all 53 are in their nodes' databases at the end; the other 5 came again later and were logged as already held. In the control, 107 (on Rae's, Sol's and Tess's nodes) and 5. None is on a reply of the flood's. The same gap, the same verdict: missed.

**What the nodes did with the flood, as they logged it:**

| What became of a reply offered | World C | The control |
| --- | --- | --- |
| Taken | 315,281 | 44,685 |
| Taken, after waiting for what it names | 30,404 | 385 |
| Passed by in a list: its author's day is full | 50,490 | 0 |
| Not held: past its author's day, or dated ahead | 8,910 | 0 |
| Waited out its 20 minutes | 12,094 | 0 |
| Passed by: waited out before, or tried from this list before | 19,665 | 0 |
| Too many waiting | 11,452 | 0 |
| Waiting, with no later line (the gap) | 58 | 112 |

The chain's reactions are the ones that waited: each hangs under another the node doesn't hold. They filled the 200 places, were turned away past them, waited out their 20 minutes and were passed by afterwards; none is held.

### What it cost, and the estimates revised

| World A, 45 days | Estimated in the plan | Measured |
| --- | --- | --- |
| Wall time | 1 to 2 h | 9 h 30 m |
| Processor time | 8 to 15 h | 24.4 h |
| Most memory | 3 to 5 GiB | 2.1 GiB |
| Disk at the most | 5 to 10 GB | 33.0 GB: 14 of homes, 17 of the two days kept for the copies |

- **Why A took five times the estimate.** A test day cost 50 seconds on day 0, 296 on day 10, 559 on day 20, 989 on day 30 and 1,778 on day 44: it grows with the replies each node holds (finding 3), and two days can't show that. The disk is the files: 2 MiB a file, 6 a day, on 25 nodes, until the room is full.
- **The copies and world C,** estimated and measured:

| | Estimated in the plan | Measured |
| --- | --- | --- |
| A′, the three copies together | 0.5 h, 3 h of processor, 3 GB each | 3 h 7 m, 5.6 h of processor, 7.4 to 11.3 GB each |
| C and its control together | 1 to 2 h, 5 to 15 h of processor, 2 to 4 GiB, 2 GB each | 1 h 45 m, 8.3 h of processor, 0.95 GiB, 4.4 and 2.7 GB |
| The exploratory round | 3 to 5 h | 14 h 22 m of the worlds' own time, 38 h of processor, 57 GB kept at the end |

- **Why the copies took six times the estimate.** A copy starts at day 20 or day 30, where a day of world A costs 9 to 16 minutes, and a pull of a node that is off waits out its time. A copy's disk is its world's homes at that day.
- **World C was within its estimate,** and five sixths of its processor time is the flood's (finding 3): the control took 19 minutes.
- **Memory was never near a limit:** 2.1 GiB at the most.

### Proposed for the formal round

For the maintainer's review. No target is relaxed: every threshold in the plan stays as written, and the misses above stay misses of this round.

**The marks, as they'd be judged:**

| Mark | Proposed | Why |
| --- | --- | --- |
| A member's reply, a vouched newcomer's reply, a newcomer's reaction, a closure: 95% of the subscribers within 1 hour | **As written.** Reported beside it, as now, by the lists the author's node was on | World A met three of the four outright and missed the member's reply by 0.6%, all of it the first day's lists. The number is sized: an ordinary reply takes 6 minutes |
| A delete: 95% within 1 hour, all within 24 | **As written, with the judge corrected:** a node that holds the delete, or holds a tombstone and not the reply, has been reached | Met in world A, 445 of 445. Missed in the little-room copy only by the judge's count: no node there lacked a delete of a reply it held |
| A placement two eligible witnesses could confirm: confirmed on 95% within 24 hours | **As written** | Met, 517 of 517; the median is 6 minutes |
| A placed post's file: 95% within 6 hours | **As written** (stage 4.6's) | Met; the most was 0.2 hours. The little-room copy's file larger than a node's room stays a miss |
| A node that let a reply go says the thread's earlier replies aren't kept | **As written.** The judge is to leave out a node that has every reply back | Missed in the little-room copy by the node's own rule (finding 6): the mark is right and stays |
| A newcomer's first voucher | **Reported, not marked,** each community apart | 1.6 and 2.6 days at the median. Stage 5.6 owns what earns one |
| A reply offered is a reply taken, within 2 rounds, or a reason logged | **As written, once the node's log is whole:** a line for every reply the round stores or declines after a wait. Until then the judge can't read it on a joining node | The gap above. The clock stays as the judge has it: a reply that waits has its 20 minutes and 2 rounds, and one a round looks at again and leaves waiting is still waiting |
| A post shown doesn't stop being shown but by its author | **Corrected to the plan's own words:** judged for placements that were confirmed, or that two eligible witnesses could have confirmed. Beside it, a new integrity mark: a placement no node could witness is shown by no node past 72 hours from its date | The judge left the condition out. The 72-hour rule is ADR 0049's and stays |
| A day with more than 2% of its pulls timed out isn't judged | **Pulls of a node the harness itself switched off or removed don't count** towards the 2% | Otherwise the copy that is there to judge talk without its author judges nothing |
| What a copy's report says is held by no node | **A copy takes over what was taken back and deleted before its day,** and the mean share of nodes is counted over the nodes that are left | The copies' harness doesn't know of them: 237 replies read as held by no node that were taken back in world A |
| The flood's marks: 10 reactions of one identity's day, 10 pages a pull, 200 waiting, a round within 3 minutes, nothing earned | **As written** | All met in world C under 18,000 reactions from 1,701 identities |
| What gives way to a newcomer's reply past the newcomers' tenth (two marks) | **As written, in a world C that reaches the tenth:** less room for a node, or a crowd large enough to pass a tenth of discussion's half | Nothing to judge here: the flood's records came to 13.6 MiB a node where the tenth is 20. The node test `community_flood` holds the bound on one node meanwhile |
| No newcomer's reply that a node let go for room is stored there again while the room is as it was | **New, an integrity mark,** in the maintainer's words of 2026-12-30, with what comes again counted beside it as traffic | The node was corrected for it ([above](#what-comes-again-to-a-full-node-2026-12-30)). It has something to judge only in a world that reaches the tenth, as the two marks above |
| The run's register is whole: every record a node's log says it stored is in it | **New, an integrity mark** (the maintainer, 2026-12-30): `register_missing` is 0 in every world, control and copy | Credited work, and every record a mark names, is read from the register. This round's registers lack 135 to 3,685 records each, and 446 credited days couldn't be verified for it |
| The other integrity marks | **All as written** | World A judged 19 and met 17; the two missed are the two above |

**Before the formal round, each needing the maintainer's word:**

1. **The log line and the two judge defects the external reviewer confirmed,** in their own change ([#646](https://github.com/Jayotis/open-social-p2p/pull/646), decided 2026-12-29): the node's event log gets a line when a round looks again at a record that waited, whatever becomes of it; in the judge, a reply a round leaves waiting stays waiting; and the shown-post mark is judged for confirmed placements, with the 72 hours of an unconfirmed one judged by a mark of its own.
2. **The other corrections to the judge and the harness** in the table: the timeouts of switched-off nodes, a delete on a node that holds only the tombstone, a node that has every reply back, and what a copy knows of its world's earlier days. With them, the copy that loses nodes for good takes five of each community, as the plan has it, where this round's took four. All are in `osp-sim`, none changes a target. **Made (2026-12-29),** [above](#the-reports-other-findings-corrected-2026-12-29); the node that has every reply back is left to the amendment's own change.
3. **The day's two counts** (finding 1), in their own change ([#645](https://github.com/Jayotis/open-social-p2p/pull/645), decided 2026-12-29).
4. **What an opened thread proves** (finding 6): decided 2026-12-29, and proposed as an amendment to ADR 0049 in [#648](https://github.com/Jayotis/open-social-p2p/pull/648), for review before anything is built.
   - *Withdrawn: the peer says whether its own copy is whole.* This report first recommended it. The maintainer's example ends it: Alice's node holds 48 replies, Bob's has only ever received 17 and never let one go, and Jo's asks Bob's. Bob's node can't establish that it received everything, and a dishonest node could simply claim its list was whole.
   - *Decided:* a node remembers the replies it let go itself, within a bound, and says how many are missing until each is back or its author took it back. A thread older than its horizon is never called whole, whatever a peer's list held, and looking for more stays offered. What a node let go is told apart from earlier history it never held.
   - *Investigated and not proposed:* asking a founder's or moderator's node first.
5. **Credited work verified independently,** as [already required](#before-formal-acceptance). **Built (2026-12-29):** [the mark and what it reads](#credited-work-verified).

**For the formal round's size,** on the implementation as it is:

| Formal world | Wall time | Disk at the most | From |
| --- | --- | --- | --- |
| A, 45 days | about 9½ h | 33 GB | Measured here |
| A′, three copies | about 3 h together | 11 GB, one at a time | Measured here |
| C and its control | about 1¾ h | 4.4 and 2.7 GB | Measured here |
| D at 100, with talk and without | 1.5 to 3 h each | 17 to 20 GB each | The plan's estimate, not measured: no world of this round has D's files |
| D at 250, with talk | 6 to 12 h, and more for the talk | 45 to 55 GB | The plan's estimate, not measured |

- **About 23 to 32 hours in all,** against the plan's 13 to 25 and inside its line of 36, if D keeps to its estimate. D at 100 runs before D at 250 and sizes it; if the round would pass 36 hours the maintainer chooses fewer days or fewer worlds, never a changed mark.
- **Disk decides the order.** The exploratory round's files take 57 GB and are all kept, as evidence for every finding above. D at 250 needs about 50 GB by itself. Before the formal round the exploratory files are to be moved to a second disk, not deleted, and the guard that stops a run at 6 GB free stays as it is.
- **One thing I'd settle first** (my opinion as lead developer, for the maintainer's word): finding 3's statements. World A's last days and world C's flood days are mostly those two statements, and a formal round on them measures the same cost again at four times the hours. Correcting them is a performance change and waits for the external review, as decided; with them corrected, D at 100 against D at 250 would answer whether anything else in a node's round grows with the community. **Corrected after the review (2026-12-29),** and measured on the same homes: [above](#the-two-statements-corrected-and-measured-again-2026-12-29).

## The formal round (frozen 2026-12-31)

The maintainer accepted the proposed criteria on 2026-12-31 and asked for them to be frozen with no threshold relaxed. This section is what a formal acceptance reads. The [proposal](#proposed-for-the-formal-round) above stays as the reasons for it. **What has run of it** is below: [the round on build 2c2770d](#the-round-on-build-2c2770d-stopped-on-its-first-world-2026-12-31), [the one on a09eaca](#the-round-on-build-a09eaca-stopped-on-its-first-world-2026-12-31) and [the one on def4240](#the-round-on-build-def4240-stopped-on-its-first-world-2026-12-31). Each stopped on its first world.

### What acceptance takes

1. **Every integrity mark is met in every world that gives it something to judge.** One miss fails it, whatever another world or seed shows. Inconclusive isn't met.
2. **Credited work is verified independently in every world, control and copy** (`credited_work_verified`): no day wrongly credited, no day unverified, and every node's table compared with its log.
3. **No record is missing from the register,** in every world, control and copy (`register_whole`, `register_missing` = 0).
4. **No newcomer's reply that a node let go for room is stored there again while the room is as it was** (`newcomers_not_stored_again_without_room`). It's judged in the little-room copy and in world C with less room, and it must have had something to judge in the second.
5. **Every delivery mark is judged as written.** A miss stays a miss, is explained from the recorded events, and is the maintainer's to accept or not.
6. **A mark that had nothing to judge in the whole round isn't met.** The report names it, with the node test that holds the rule if there is one.

**Frozen** means the thresholds, what each mark judges and the judge itself, as of the commit the round is built from. If the judge turns out to be wrong during the round, its first verdict stays, and a corrected reading goes beside it.

### The marks

"Where" is where a mark must have something to judge. Every mark is read in every world. "Everywhere" is the eight worlds of A and C with their copies and controls, and D's three. D's control has no replies, so what is asked of a reply has nothing to judge there.

| Mark | Threshold | Where |
| --- | --- | --- |
| **Of the run itself** | | |
| Every node's event log is whole | no gap | everywhere |
| The register is whole | 0 records missing | everywhere |
| Credited work is verified | 0 wrong, 0 unverified, every table compared | everywhere |
| **Delivery** | | |
| A member's reply; a vouched newcomer's reply; a newcomer's reaction | on 95% of the subscribers within 1 hour | A, its copies, C, D |
| A closure | on 95% within 1 hour | A, C |
| A delete | on 95% of the nodes holding its record within 1 hour, on all within 24 | A, C |
| A placement that two eligible witnesses could confirm | confirmed on 95% of the nodes within 24 hours | everywhere |
| A placed post's file | on 95% of the subscribers within 6 hours | A, C |
| **Integrity: one conversation** | | |
| A reply offered is a reply taken | within 2 rounds, or 20 minutes and 2 rounds if it waits, or a reason logged | everywhere |
| Nodes with the same evidence agree on a reply, and on a placement | 0 disagreements | everywhere |
| Words need standing | 0 replies in words without it | everywhere |
| No reply from a closed interval is kept | 0 | A, C |
| No reply from outside one is let go for a closure | 0 | held by node tests (below) |
| Nothing deleted is shown | 0 | A, C |
| A reply leaves only for its author's delete or a recorded reason | 0 without | A, C |
| **Integrity: placements** | | |
| Confirmed takes two eligible, independent receipts, and two make it confirmed by the next day's end | 0 otherwise | everywhere |
| A post on a confirmed placement stays shown until its author takes it back | 0 otherwise | everywhere |
| A post on an unconfirmed one stops being shown at 72 hours | not before, not later | wherever there is one |
| A Writer who resigned places nothing more | 0 | A |
| **Integrity: room** | | |
| No node calls a community behind with room it hasn't tried | 0 | everywhere |
| No member's reply, and no copy of a file, goes for a newcomer's reply past the newcomers' tenth | 0 | the little-room copy, C with less room |
| No newcomer's reply that went for room is stored again with the room as it was | 0 | the little-room copy, C with less room |
| A node that let a reply go counts it as missing, or says that part is uncertain | 0 without | the little-room copy, C with less room |
| **Integrity: bounds** | | |
| A round | within its 3 minutes | everywhere |
| What waits | 200 a community, 1,000 a node | everywhere |
| No community is paused | 0 | everywhere |
| A pull of a hostile peer | at most 10 pages of a list or a path | C, C with less room |
| One identity's reactions of one day on a node | at most 10 | C, C with less room |
| The flood earns nothing | 0 days, 0 vouchers | C, C with less room |
| **Integrity: reading is private** | | |
| No visitor's identity or endpoint in any home or log | 0 | A, its copies |
| A visitor's node holds nothing of a community | 0 rows, at most 32 MiB of visits | A, its copies |
| **World D: files as before** | | |
| From day 3, a new post's file | on 95% of the subscribers within 6 hours | D at 100, at 250, and the control |
| No file is lost: at every day's end each has a whole copy on a node that can be reached, its author's among them | 0 | the same |
| Failed asks | at most 1,100 a subscriber a day on average, each day | the same |
| A new post's time to reach 95%, median and 90th percentile | within 10% or 15 minutes of the control's, whichever is larger | D at 100 beside its control |

**Held by node tests, not by a world:** that newcomers are sure of their tenth ([above](#the-newcomers-tenth-a-mark-a-node-test-holds)); and that a closure lets go of no reply from outside its interval, which none of the six exploratory worlds gave anything to judge. A node takes a reply it will have to let go only in the minutes before a closure reaches it, and that didn't happen there. `a_closed_thread_takes_the_replies_dated_before_the_closure_and_no_others` and `closures_and_replies_in_any_order_leave_the_same_replies` hold it at the store.

**When a day isn't judged for time:** when more than 2% of its pulls timed out, those of nodes the harness had switched off left out. **A second seed** is run for a numerical result within a tenth of its line, never for an integrity mark.

### Misses to expect

Said beforehand, so that nobody reads them as new. Neither threshold moves for them.

- **A member's reply within the hour, on the first day.** In worlds A, C and C's control nearly every miss was a founding member's reply signed while no other node listed hers. Nothing merged since changes who lists whom.
- **A file larger than the room for it.** Philosophy's one file in the little-room copy was 2.1 MB where a node's room was 2.2 and its records took 1.9. A copy made the same way will miss the file's mark the same way.

### Found while preparing it: two marks world D couldn't be judged by

World D has never run, and CI asked of its small world only that no integrity mark is *missed*. Read by the criteria above, the small world D of merged main fell short twice. Both are the harness's. Nothing changed in the node.

- **Credited work was inconclusive:** 22 of 234 credited days unverified, with the register whole. Stage 4.6's world posts the files, and the talk's harness never wrote down which. A day that rested on a file alone rested on nothing the judge knew. Nor could it see a day credited to Alice for serving her own file. The harness lists each file with its author now.
- **A new post's time to reach 95% wasn't kept** (0 of 40 files), so the pair at 100 had nothing to compare, and no command compared it. The times are kept in world D now, and `osp-threads compare` judges the pair with the measure stage 4.6 used.

The small world D asserts both marks *met* in CI, with talk and in the control, and that the first is inconclusive again when the list of files is taken away.

### The sizing trial (2026-12-31)

Run at 2c2770d, whose tree is main's at 87e8b04, on seed 1, one step at a time. It measures cost and is no result.

| Step | Wall time | Processor time | Most memory | Disk at the most | Before |
| --- | --- | --- | --- | --- | --- |
| 1. World A's two days at full population | 3 m 21 s | 13 m 13 s | 1.1 GiB | 1.1 GB | 3 m 23 s, 13 m 8 s, 1.0 GiB, 0.95 GB |
| 2. World A's saved nodes on day 30, five of each community gone | 28 m 37 s, 23 m 25 s of it the day | 21 m 52 s, 16 m 51 s of it the day | 0.7 GiB | 11.5 GB | the day, with eight gone: 24 m 35 s, and 32 m 5 s of processor |
| 3. World D's nodes and files at 100, one day, everyone there from the first hour | 32 m 56 s | 30 m 42 s | 1.7 GiB | 26.8 GB | never run |

- **No integrity mark was missed or inconclusive in any step.** No record is missing from a register, and all 4,209 credited days are verified. No pull timed out but those of the ten nodes that were gone.
- **Delivery, missed in step 1:** a member's reply within the hour (153 of 553) and a newcomer's reaction (15 of 92). With every node joining in the same minutes, most are on nobody's list for the first hours, as in the first trial (190 of 590, and 52 of 92). It is the miss [expected](#misses-to-expect) on a first day.

**What the late day showed.** The work fell by nearly half: a day's processor time went from 1,925 to 1,011 seconds, with 40 nodes on where it was 42. The wall time hardly moved, for two reasons. In this scenario every round waits a second for the nodes that are gone. And of world A's own day 30, 989 seconds long, the nodes' rounds were 162: the rest is the harness, which acts for the owners and reads every node between rounds. That part fell by a tenth. Put onto the days of the first world A, this gives **8 hours where it took 9½.**

**What world D's day showed, its preloaded files taken apart.** A trial begins with 60 files posted, three days' worth, and all 100 nodes join in the first hour. The round's nodes join over three days, with the files as they come.

| World D's trial day | Wall time an hour | |
| --- | --- | --- |
| Hours 0 to 3: every node fills from the 60 files, 27 GB sent | 260 s | Not an ordinary hour. In the round newcomers do this a few at a time |
| Hours 4 to 19: one new file an hour | 54 s | The ordinary hour |
| Hours 20 to 23: no new file | 17 s | |

- **The disk's peak was the filling too:** 26.8 GB in the fourth hour, then 19 to 21. A node's home is 169 MB at the median, 162 of it files.
- **It didn't measure talk.** The owners wrote 3 replies. A day's replies are drawn for the subscribers there as it begins, and on a trial's only day that is one node. In the round it's 303 a day at 100, and 753 at 250, once all have joined. What talk adds is therefore calculated below, from what a reply cost in worlds A and C.

### The schedule

**Seed 2027 for every world,** so that each world and its control share one, and 2028 for a second seed if one is called for. Neither has been used in any world here. One world at a time, one build, no build or test beside it.

**World D's test clock starts at the same time in all three runs,** 2026-12-07 13:46:20 UTC (the maintainer asked for the pair's to be the same, 2026-12-31). A day's limits then turn over at the same test hour in each. The time is stage 4.6's hour of day, moved by a minute and a half: from its own start midnight came 8 to 10 seconds into a round, which a long round in one world of a pair could cross and in the other not. Worlds A and C begin at a midnight by themselves.

The cheapest worlds that nobody has run come first, so that a failure costs an hour and not a day.

| # | World | Wall time | Likely | Most memory | Disk at the most |
| --- | --- | --- | --- | --- | --- |
| 1, 2 | **C with less room** (64 MiB a node), and its control | ¾ to 1½ h, and ¼ to ⅓ h | 1¼ h together | 1 GiB | 5 and 4 GB |
| 3, 4 | **C** and its control | ¾ to 1½ h, and ¼ to ⅓ h | 1¼ h together | 1 GiB | 5 and 3 GB |
| 5 | **A,** 45 days | 7½ to 9½ h | 8 h | 2 to 3 GiB | 33 to 35 GB |
| 6 | A′, the author's and the founders' nodes off for 48 hours | ½ to ⅔ h | ½ h | 1 GiB | 8 GB |
| 7 | A′, five nodes of each community gone for good | 1¼ h | 1¼ h | 1 GiB | 12 GB |
| 8 | A′, little room | ¾ to 1¼ h | 1 h | 1½ GiB | 12 GB |
| 9, 10 | **D at 100** with talk, and its control | 2 to 4 h each | 3 h each | 2 GiB | 20 to 23 GB each |
| 11 | **D at 250** with talk | 4½ to 10 h | 6½ h | 5 to 10 GiB | 50 to 54 GB |

- **21 to 34 hours of the worlds' own time, most likely about 26,** and 35 to 50 of processor time. The archives between worlds come on top, about two hours. The plan's line is 36.
- **D at 100, and at 250.** The low end is the trial's ordinary hours, with the newcomers' filling once over. The high end has somebody filling in every hour of the second and third day. From 100 to 250 an hour with a new file took 2.6 times as long in stage 4.6's worlds. Talk is calculated at 10 minutes in all at 100 and an hour at 250, and is the least certain part. D at 100 runs before D at 250 and sizes it.
- **C hasn't been sized again.** Its range is the exploratory round's time, less what world A's late day saved.
- **Disk.** D at 250: the last world of that size held 47 GB after five days, 48.6 at the most, and talk adds its records and logs. Every world's files are kept. After its reports, each goes whole to a second disk, the archive is read back and compared entry by entry, and only then do its nodes' homes leave the fast one. About 180 GB in all.

### Stop conditions

The round stops, keeps everything and waits for the maintainer when:

- **an integrity mark is missed or inconclusive,** a record is missing from the register, or credited work isn't verified, in any world;
- **the disk has less than 6 GB free,** looked at every 20 seconds. No world starts without its need and those 6 GB. The 6 is never lowered to let one finish;
- less than 3 GiB of memory is available;
- **the kernel's log shows a crash or a hardware fault** during a world. That world isn't a result, whatever its marks say;
- a world, its report, its comparison or its archive ends with an error, or a binary isn't the one the round began with;
- the machine didn't keep up on more than half of a world's days;
- before D at 250, if the round would pass 36 hours. The maintainer then chooses fewer days or fewer worlds, never a changed mark.

A missed delivery mark doesn't stop it. **A correction to the node ends the round:** what has run stays the verdict on that build, and a new build starts from the first world.

### The round on build 2c2770d: stopped on its first world (2026-12-31)

**World C with less room, seed 2027, missed an integrity mark: a node's round ran past its 3 minutes, 3 of 150.** The round stopped there, as its conditions say. The verdict stands for build 2c2770d. No other world has run on it, and none will.

**What happened.** At 00:15 on the sixth day (day 5) Mallory's nodes began to offer 5,000 reactions under one reply. 18 of the 20 subscribers' nodes had no room left, so nearly each reaction they stored took another newcomer's place.

| Nodes | Their longest round that day |
| --- | --- |
| Jan's, Kai's and Quin's, full | 205, 186 and 186 s: **missed** |
| 15 others, full | 101 to 179 s |
| Alice's and Jimmy's, with room | 21 and 31 s |

- **It followed what gave way.** Over the 20 nodes a round took about 40 seconds, and 31 ms more for each reply that gave way: 1,700 to 4,100 of them on the full ones.
- **What it cost.** Five slow rounds, a quarter of an hour of the world's time. Nothing was lost or wrong, and every member's reply of that day was on 95% of the subscribers within the hour.
- **Whom it takes.** 500 identities, which cost nothing, and 5,000 signed reactions, each day anew, against nodes whose room is full.

**Everything else that had something to judge was met but one.** The run's register is whole, and all 2,564 credited days are verified. Of 68,632 newcomers' replies that went for room, none was stored again without any. Nothing of a member's and no copy of a file went for a newcomer's reply past their tenth. Of 2,048 members' replies 9 missed their hour, all signed while no other node listed their author's: the miss [expected](#misses-to-expect) of a first day.

The run's files are kept whole, on two disks.

#### The cause, measured, and corrected

**Each time a newcomer's reply gave way, the node added up again what every newcomer held,** to find who holds the most. One pass over all the community's replies here, for each one that went or came. ADR 0049 [had named it](../decisions/0049-community-threads-and-replies.md#what-it-costs-a-node) as a follow-up when the rule was built. The measurement then had one reply stored in every hundred asked about, and not every reply taking another's place.

The correction keeps what each newcomer holds as the rows change, and changes nothing about who gives ([ADR 0052](../decisions/0052-rounds-dont-read-history.md#what-each-newcomer-holds-kept-as-it-changes-2026-12-31)).

**The same flood on one real node, with nothing beside it** (`what_a_flood_costs_a_full_node`): a thousand identities' reactions fill its room, then 500 others' 5,000 come.

| Its room | The round took, before | With the correction | Replies that gave way |
| --- | ---: | ---: | ---: |
| For all of it | 27.6 s | 27.8 s | 0 |
| Full | **91.5 s** | **30.6 s** | 5,314 |

**At the store, as what's held grows** (`what_a_reply_costs_that_others_go_for`). One more newcomer's reply comes to a node whose room is gone, and somebody gives for it. Steps are SQLite's engine's, all of them, for each reply that comes:

| Newcomers' replies held | By how many | Of whom hold the most and have nothing that may go | Members' replies beside them | Steps, before | Now | ms, before | Now |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,000 | 100 | 0 | 0 | 19,456 | 2,860 | 2.4 | 1.9 |
| 3,500 | 350 | 0 | 0 | 60,464 | 2,868 | 4.0 | 1.9 |
| 14,000 | 1,400 | 0 | 0 | 232,664 | 2,867 | 20 | 1.8 |
| 50,000 | 5,000 | 0 | 0 | 822,655 | 2,880 | 100 | 1.9 |
| 100,000 | 10,000 | 0 | 0 | 1,642,654 | 2,879 | 236 | 2.0 |
| 100,000 | 100 | 0 | 0 | 1,504,089 | 2,914 | 229 | 3.2 |
| 100,000 | 50,000 | 0 | 0 | 2,202,331 | 2,556 | 261 | 2.0 |
| 14,000 | 1,400 | 400 | 0 | 332,848 | 2,882 | 32 | 1.8 |
| 100,000 | 10,000 | 3,000 | 0 | 2,392,186 | 2,896 | 391 | 3.2 |
| 14,000 | 1,400 | 0 | 50,000 | 532,253 | 2,878 | 164 | 1.9 |
| 14,000 | 1,400 | 0 | 200,000 | 1,432,253 | 2,878 | 695 | 2.0 |

- **The cause is shown.** Before, 87 to 99.9 of every 100 steps were the one pass, and it grew with all the community's replies here, members' too. Where many of those who hold the most have nothing that may go it was 69: most of the rest went on asking them one after the other. Without both the cost is the same at every size, by few people or many, and beside any number of members' replies.
- **By itself the full node stayed inside its 3 minutes.** What carried the world's nodes past them was 20 nodes on one machine at once: a reply that gave way took 31 ms there and 12 here. The growth was the node's own. By the table, 5,000 reactions that come to a node holding 100,000 newcomers' replies would have taken 20 minutes by themselves, and an hour on one with 200,000 of members'.
- **What it costs instead** (`what_a_start_costs`, `what_a_long_line_costs`):
  - *Next to nothing on an ordinary node.* What newcomers hold is added up the first time somebody is asked for room in a community, and kept from then on. Where newcomers never fill what they're sure of, that's never. A node opens its database in the time it took before.
  - *One pass over the community's replies, once after a start,* on a node where they do. Each reply that gave way took that before. It takes 22 ms with this world's 14,000 newcomers' replies, and 0.7 s with 200,000 of members' beside them. Read from the test machine's disk, as when it has just started, it takes 0.2 and 1.1 s, and more on a slower one.
  - *Memory from then on:* some 360 bytes for each newcomer who has something there, half a megabyte for 1,400 of them and 18 for 50,000. Nothing of it is on disk, and a node writes as much there as before.
  - *A few steps more for each reply that finds room:* 987 on an ordinary node and 1,080 on one where somebody was asked, where it took 940. In time nothing that can be measured: 0.9 to 1.3 ms, before and now. A path of 1,000 stored at once takes 1.28 s where it took 1.20.
- **What else grows with what's held** was there before, and isn't changed. ADR 0052 lists it: a member's reply that takes an older one's place on a full node, and the entries for what went once a node has as many as it keeps.
- **What's left of the round** is storing 5,500 records, about 5 ms each. A node with room pays the same, and it doesn't grow with what's held. It isn't changed here.

**Who gives is the same, but in one case that was wrong before.** The way it was worked out is kept beside the new one, for the tests alone.

- **In the store's tests,** wherever a reply gives way, both ways decide on the same rows. They must let the same records go, in the same order, for the same room. Histories drawn at random do it too, with what's undone in between, and with waiting records, members and equal holdings among them.
- **On what the failed world left.** On copies of its 20 databases, written by build 2c2770d, room was asked for 33,807 times until 40,003 records had gone: the same both ways.
- **The two builds beside each other.** 2,480 histories drawn at random, of 160 steps each, went through both builds' stores by the ways a node uses: replies offered, paths, deletes, vouchers, restarts, more room and less. 23 differ, each first at the one case below, where build 2c2770d's own test check says that what it carried no longer matches the rows. With nothing carried, so that it adds up afresh for each reply, it does the same as the corrected build at every step of 3,488: what's held, what's refused, what goes, and what's answered before a fetch.

**The one case:** Kim, a member, takes back an answer, and a full node then stores it together with a reply under it. Build 2c2770d followed what newcomers hold by hand from one reply of such a path to the next, and after Kim's it was wrong. Somebody who held less could give before whoever held the most. Now whoever holds the most gives. What went was a newcomer's reply past their tenth either way. A test of its own holds it (`a_line_with_an_answer_taken_back_takes_from_whoever_holds_the_most`).

### The round on build a09eaca: stopped on its first world (2026-12-31)

The maintainer approved the correction on 2026-12-31 ([#660](https://github.com/Jayotis/open-social-p2p/pull/660)), the one decision it changes included: that restores the rule ADR 0049 has. The round began again that day from the first world, with seed 2027.

- **The build** is main at a09eaca. Its node is 2c2770d's with that correction, and nothing else of the node or the harness differs.
- **Everything else is as [frozen](#the-formal-round-frozen-2026-12-31):** the criteria, the order of the worlds, the seeds, the guards, the stop conditions and the archives that are checked before anything leaves the disk.
- **Nothing is carried over.** The world that ran on 2c2770d stays that build's result, and its files are kept apart.

**World C with less room missed an integrity mark: 4 of the 67,886 newcomers' replies that went for room were reported as stored again without any.** The round stopped there, as its conditions say. That verdict stands as given. Read to its cause, it is the judge's error: all four nodes did what the rules say.

**The correction the build was made for held.** The longest round on the day of the flood of 5,000 took 55 s, where 205 s was too long. No pull timed out, the register is whole, and all 2,420 credited days are verified. 30 marks were met and 5 had nothing to judge.

**One delivery mark was missed as well:** of 2,061 members' replies, 65 weren't on 95% of the subscribers within the hour. All 65 were signed on the first day by five founding members whose nodes no other node listed yet, which is [the miss to expect](#misses-to-expect).

The world's files are kept whole, on two disks, apart from those of the first round.

#### The four, as reported and as read again

A full node may store a reply again in another newcomer's place once room has come free since it went, if whoever gives holds more than the reply's author would with it. In each of the four, one of the flood's reactions came back and a person's reply went for it.

| Node | Came back | Went for it | The flood's author held, with it | The one who gave held, as reported | By their replies' own records |
| --- | --- | --- | ---: | ---: | ---: |
| Alice's | 60ba3bec, day 5, 00:57 | one of Pam's | 8,523 bytes | 2,168 | **9,333** |
| Hal's | 6767d84f, day 5, 00:51 | one of Pam's | 7,576 | 1,588 | **7,894** |
| Sol's | 9ef62c1d, day 6, 04:39 | one of Oto's | 7,576 | 2,824 | **10,299** |
| Tess's | 26db418c, day 5, 00:45 | one of Pam's | 7,576 | 1,588 | **7,894** |

As reported, each of them held less and shouldn't have given. They held more, so the nodes were right.

**The judge took two things about a person's reply wrongly.** Neither touches the flood's own identities, who name no vouchers and whose sizes come from the harness's list of the flood. Nearly every exchange is between two of those, so it went unnoticed.

1. **Whose it is.** A reply that named any basis was taken for a member's. One that names vouchers from a single issuer is a vouched newcomer's: it carries words, and it counts with the newcomers' (ADR 0049, 6.0d). Part of what Pam and Oto held was that.
2. **What it takes.** A record was counted by the bytes of its payload, 544 for a reaction to a reply. A node counts the whole signed record as it keeps it, with the signature and the certificate of the key that signed it: 1,403.

**Both are read from the reply itself now** (`threads/marks/counted.rs`), and still from nothing a node says of it:

- **Whose it is:** what its own basis shows, by the protocol's rules and through the register, as [credited work](#credited-work-verified) reads it.
- **What it takes:** the register measures each signed record as it enters it. For a run from before, the judge measures the same signed records in the homes the run left.
- **What a run's files don't say isn't guessed.** An exchange that rests on it is inconclusive, and the mark isn't met. No saved run has a reply like that.

The node, the mark, its rule and every threshold are as they were frozen.

**The first of the two errors also hid something.** A vouched newcomer's reply that went and was stored again was never looked at, since a member's isn't. It's judged now as any newcomer's, and it's in the counts of what came again, which no mark judges.

#### What the corrected judge says of other runs

Both readings are of the same saved files, the first by the judge as the round had it.

| Run | Stored again without room, by the judge as it was | As corrected |
| --- | ---: | ---: |
| **The formal world on a09eaca** | 4 of 67,886: missed | 0: met |
| The formal world on 2c2770d | 0 of 68,632 | 0 |
| The node before [the refetch design](#what-comes-again-to-a-full-node-2026-12-30), three days | 5,417 of 24,175: missed | **5,410: missed** |
| The same, its second run | 4,422 of 23,127: missed | **4,420: missed** |
| The same, two days with less room, twice | 132 of 635 and 190 of 713: missed | **132 and 190: missed** |
| The node with that design, three days, six runs | 0 of 5,532 to 7,025 | 0 |
| The same, two days with less room, six runs | 0 of 400 to 470 | 0 |

No other mark reads otherwise in either formal world.

- **It adds up what the nodes themselves count.** At the end of each formal world, what the judge has each identity holding on each node equals what that node's own rows come to, to the byte: 30,140 of 30,140, in both. By the former reading all six newcomers were wrong on all twenty nodes. The small worlds in CI hold the judge to this from now on.
- **It finds the real misses.** Of the two runs before the design, 7 and 7 are no misses any more: in each a person gave who did hold more. In the second run it finds 5 that had been overlooked: a vouched reply of Gail's stored again on four nodes and a reaction of Faye's on one, with no room come free for them. A separate count from the nodes' own rows agrees on all 19.
- **It finds planted ones.** In copies of both formal worlds' files, 280 exchanges that were right were changed so that somebody else gave, who held less than the author of what came, or exactly as much. In 112 a person gave, and in 32 it was a person's reply that came. It finds all 280, with the figures reckoned from the nodes' rows beforehand.

#### Copies of a world

**A copy's nodes began with what they held, and the judge had started from nothing.** A copy's logs begin where the copy does. The mark is also judged in world A's copy with little room, and there the judge would have been wrong about anybody who had written before the copy began. It was found while the two inputs were corrected, put to the maintainer as a question, and corrected with them on their word.

- **Each node of a copy is followed from its world's first line now,** as [credited work](#credited-work-verified) already was, and judged from the copy's. Where that world's files aren't there, an exchange between two people is inconclusive.
- **In a small copy with little room, with real nodes,** the judge's totals equalled the nodes' own rows for 13 of 1,064 identities, and it called a right exchange a miss. Now it's all 1,064, and no miss in the 6,468 that went.
- **In CI** the small world's copy holds the judge's totals against the nodes' rows, which fails without this.

### The round on build def4240: stopped on its first world (2026-12-31)

The maintainer approved both corrections of the judge on 2026-12-31 ([#662](https://github.com/Jayotis/open-social-p2p/pull/662)). The round began again that evening from the first world, with seed 2027.

- **The build** is main at def4240. Its node is a09eaca's, line for line. Only the harness differs: the judge of [what comes again](#what-comes-again-to-a-full-node-2026-12-30), and the size the run's register keeps of each record for it.
- **Everything else is as [frozen](#the-formal-round-frozen-2026-12-31):** the criteria, the thresholds, the order of the worlds, the seeds, the guards, the stop conditions and the archives that are checked before anything leaves the disk.
- **Nothing is carried over.** The worlds that ran on 2c2770d and on a09eaca keep their verdicts, and their files are kept apart.

**World C with less room missed an integrity mark: 19 of the 73,168 newcomers' replies that went for room were stored again without any.** The round stopped there, as its conditions say. The judge is right this time, and the verdict stands. The nodes did what [ADR 0049](../decisions/0049-community-threads-and-replies.md#amendment-a-newcomers-reply-that-gave-way-isnt-fetched-again-while-the-room-is-as-it-was-2026-12-30) said. What it concluded from its rules, that what went can't come back while the others stand, is true only of replies that all have one size.

**Credited work was inconclusive:** of 2,433 credited days none is wrong, and one couldn't be verified.

**The rest:** 27 marks were met and 5 had nothing to judge. The longest round took 58.5 s, none of 205,759 pulls timed out, and the register is whole.

**Three delivery marks were missed,** and every miss is from the first day, by people whose nodes one other node listed at most: 64 of 2,046 members' replies, which is [the miss to expect](#misses-to-expect), 4 of 48 newcomers' reactions and 1 of 46 posts' files. The maintainer leaves them for the formal assessment (2026-12-31).

The world's files are kept whole, on two disks, apart from those of the two rounds before.

#### The nineteen

All are words of Quin's, a newcomer whom one member vouched for. They came back on Nia's node (12) and on Rae's (7), on the fourth day between 13:48 and 14:09. On Nia's:

| What happened | Quin has there | Each of the flood's identities that has the most |
| --- | ---: | ---: |
| Members write, and eight of Quin's go for it, the oldest first | 21,292 to 9,947 bytes | 9,470 |
| The eighth is a long one, 2,428 bytes | 7,519 | 9,470 |
| A list offers the first of the eight again, 1,337 bytes. 1,063 are free. With it he'd have 8,856, less than they do, so it comes, in the place of one of theirs | 8,856 | 9,470 |
| The same list offers the next, and it comes in the place of the one before. And so on, six times | 9,103 | 9,470 |

What gives is a whole reply, so one who holds the most may give more than was needed, and then a shorter reply of theirs has its place again by what everyone holds. The design was measured with floods whose replies all have one size, where that can't happen. A separate count from the nodes' own rows gives the same nineteen. In each the one who gave was the right one by the rules.

The judge as the round before had it would have reported 34 here, every one of them a miscount that [#662](https://github.com/Jayotis/open-social-p2p/pull/662) corrected, and none of these.

#### The day that couldn't be verified

Jimmy's node credited Kim's with a day for the preview of a picture, which it had from there, and for nothing else. Bob's signed post names that preview. The harness's list of files had the pictures and not the previews that nodes make of them: 48 of this world's 96 files, and the same half in the two rounds before.

#### What was decided (2026-12-31)

The maintainer asked for two corrections, brought forward together for one external review, and left everything else as it is: no threshold is relaxed, and the mark stays at none.

- **The nodes** ([#665](https://github.com/Jayotis/open-social-p2p/pull/665)). The change that was approved ranked a newcomer's reply by how much newer talk of its own author's is beside it. Building it showed that it wouldn't have been enough, and that a flood written as chains would have pushed people out. What's brought forward in its place leaves the order as it is, and keeps out what went until there was room for it: each newcomer has a horizon, as members' talk has. The maintainer accepted that in principle the same evening, after an external review, with two exceptions to be corrected: newcomers past the 4,096 that a node keeps, and replies dated ahead of its clock after a start. [Both are](../decisions/0049-community-threads-and-replies.md#amendment-each-newcomer-has-a-horizon-2026-12-31).
- **The harness** ([#664](https://github.com/Jayotis/open-social-p2p/pull/664)). The previews are listed for credited work, each as its author's by the post that names it. How files are delivered is judged as before.

#### Rehearsals before the round begins again

Three rounds stopped on this world, for three reasons. So it runs first on three other seeds, **2029, 2030 and 2031,** as the maintainer asked, on a build that has both corrections. They may run before #665 is merged (2026-12-31). **2027 and 2028 are kept for the formal round.**

- The guards are the formal round's: 6 GB of disk kept free, no build or test beside a running world, and archives checked.
- Every miss and everything inconclusive is written down here.
- **They carry no weight for acceptance,** whatever they show.

#### What the rehearsals showed (2027-01-01)

**In each of the three every integrity mark is met, and no mark is inconclusive.** They ran one after the other on build 2299e6e, which is [#665](https://github.com/Jayotis/open-social-p2p/pull/665) with main and #664 in it.

| Seed | 2029 | 2030 | 2031 | 2027, the round that stopped |
| --- | ---: | ---: | ---: | ---: |
| Integrity marks met, of 24 judged | 24 | 24 | 24 | 22 |
| Newcomers' replies that went for room | 64,700 | 76,078 | 67,397 | 73,168 |
| of them stored again without room | 0 | 0 | 0 | 19 |
| Credited days verified | 2,451 | 2,523 | 2,440 | 2,432 |
| unverified, or wrong | 0 | 0 | 0 | 1 |
| Delivery marks met, of 8 judged | 6 | 7 | 6 | 5 |
| The longest round | 42.5 s | 51.2 s | 47.9 s | 58.5 s |
| Pulls that timed out | 0 of 206,032 | 0 of 208,878 | 0 of 206,426 | 0 of 205,759 |

**Counted a second time, apart from the judge and from the nodes' own rule:** in 175,314 exchanges a newcomer's reply took another's place. By the nodes' logs none of those should have been held back.

**Every miss is a late delivery from the first day,** and all have one cause, the [miss to expect](#misses-to-expect): nobody's node listed the author's yet, or one or two did.

| Mark | 2029 | 2030 | 2031 |
| --- | ---: | ---: | ---: |
| A member's reply, on 95% of the subscribers within the hour | 52 of 2,059 missed | 155 of 2,108 | 150 of 2,050 |
| A newcomer's reaction, the same | 3 of 62 | met | 4 of 49 |
| A post's file, within 6 hours | met | met | met |

None was late from the second day on. How many are on the first depends on the seed: three times as many with 2030 and 2031 as with 2029. The formal assessment has to expect that.

**Inconclusive for single records, beside those that were judged:** their hour or day ran past the end of the run, or a placement was taken back in that time or had fewer than two nodes that could witness it. No day was one that the machine didn't keep up with.

| | 2029 | 2030 | 2031 |
| --- | ---: | ---: | ---: |
| A vouched newcomer's words | 1, and 355 judged | 6, and 357 | 4, and 375 |
| A member's reply | 9, and 2,059 | 5, and 2,108 | 2, and 2,050 |
| A delete, within the hour | 1, and 90 | 0 | 1, and 55 |
| A delete, within the day | 17, and 73 | 5, and 69 | 8, and 47 |
| A placement's confirmation | 11, and 70 | 11, and 70 | 11, and 70 |
| A post's file | 1, and 47 | 1, and 47 | 1, and 47 |

**One more thing was read, which no mark asks about.** With seed 2030 the nodes refused 10,334 replies that they had fetched, and about 3,000 in the other worlds. 8,685 of those are the end of Mallory's chain: 268 replies that came with the path above them while nothing was free, on 14 nodes, three times at most on each. It's the order that refused them, and no horizon. The round that stopped had 300 of the same, on the build before. It's the limit that [ADR 0049](../decisions/0049-community-threads-and-replies.md#stated-limits) has for a list that doesn't say what a reply is under.

Nothing was built or tested beside them, 38 GB or more stayed free, the kernel's log has no fault, and each world is archived on the second disk and was compared with the original. **None of it counts for acceptance.**

### The round on build ed0217c: all eleven worlds (2027-01-01 and 02)

The maintainer approved [#665](https://github.com/Jayotis/open-social-p2p/pull/665) on 2027-01-01, after an external review, and asked for the round to begin again from world C with less room, with seed 2027, and to go through all eleven worlds by itself.

- **The build** is main at ed0217c: both corrections are in it, the nodes' and the harness's.
- **Everything else is as [frozen](#the-formal-round-frozen-2026-12-31),** but for one condition. The schedule says that nothing is built or tested beside a world. On 2027-01-01 the maintainer allowed stage 6.6's builds and tests beside it, kept off the round's processors, memory, binaries and files. They began during world A, at 08:12 ([what that did](#what-ran-beside-it)).
- **Nothing is carried over** from the three rounds before or from the rehearsals.

**Every integrity mark was met in every world that gave it something to judge, and none was inconclusive.** Delivery marks were missed in eight of the eleven, each for a reason that's [known and written down](#each-miss-and-its-cause).

#### What ran

| World | Test days | Wall time | Processor time | Most memory | Disk at the most | Integrity marks met | Delivery marks missed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| C with less room | 8 | 32 m | 1.2 h | 1.1 GiB | 3.8 GB | 24 of 24 | a member's reply, a newcomer's reaction, a post's file |
| its control | 8 | 13 m | 0.6 h | 0.8 GiB | 2.5 GB | 18 of 18 | a member's reply |
| C | 8 | 32 m | 1.1 h | 1.0 GiB | 4.4 GB | 20 of 20 | a member's reply, a vouched newcomer's reply, a newcomer's reaction, a post's file |
| its control | 8 | 13 m | 0.6 h | 0.8 GiB | 2.8 GB | 17 of 17 | a member's reply |
| A | 45 | 8 h 33 m | 13.5 h | 1.9 GiB | 33.3 GB | 22 of 22 | a member's reply, a newcomer's reaction |
| A′, the author's and the founders' nodes off for 48 hours | 2 | 34 m | 0.4 h | 0.8 GiB | 7.4 GB | 19 of 19 | none |
| A′, five nodes of each community gone for good | 3 | 1 h 15 m | 1.0 h | 0.9 GiB | 11.7 GB | 20 of 20 | none |
| A′, little room | 5 | 59 m | 1.7 h | 1.4 GiB | 12.6 GB | 24 of 24 | a post's file |
| D at 100 | 5 | 2 h 11 m | 1.4 h | 1.8 GiB | 20.6 GB | 17 of 17 | a newcomer's reaction |
| its control, without talk | 5 | 2 h 5 m | 1.2 h | 1.8 GiB | 20.5 GB | 10 of 10 | none |
| D at 250 | 5 | 4 h 23 m | 3.8 h | 3.7 GiB | 48.7 GB | 17 of 17 | a newcomer's reaction, a delete within the hour, a delete within the day |

"Of" counts the marks that had something to judge in that world. The round took 23 hours and 13 minutes, with its reports and archives. Past 36 it was to stop for the maintainer's choice. Every world is archived on the second disk, and was compared with the original. World D has four more, [files as before](#the-marks), which are read from stage 4.6's report and from the pair side by side:

| World D's marks on files | At 100 | Its control | At 250 |
| --- | ---: | ---: | ---: |
| From day 3, a new post's file on 95% of the subscribers within 6 hours | 39 of 39 files | 39 of 39 | 39 of 39 |
| Files without a whole copy that can be reached, at any day's end | 0 | 0 | 0 |
| Failed asks a subscriber a day, 1,100 at most | 12 on the worst day | 12 | 30 |
| A new post's time to reach 95%, median and 90th percentile | 12 and 12 minutes | 12 and 12 | 36 and 36, judged only beside a control |

#### Each miss, and its cause

**A node asks only the nodes on its own list.** So what Bob writes leaves his node when somebody who lists it comes by. In a community's first day some nodes are on nobody's list yet. That is the [miss to expect](#misses-to-expect). It stands behind every miss of worlds A and C but two, Nia's reply and the large file. In world D it has another cause and lasts longer.

| World | Mark | Missed | Why |
| --- | --- | ---: | --- |
| C with less room | A member's reply, within the hour | 52 of 2,023 | The first day. 40 are by people on nobody's list. 12 are Bob's: only Oto's node listed his, and only his listed Oto's |
| | A newcomer's reaction, within the hour | 4 of 49 | Oto's, the same day |
| | A post's file, within 6 hours | 2 of 46 | Bob's, the same day |
| its control | A member's reply | 55 of 2,047 | The first day: 54 by people on nobody's list, one by somebody on one |
| C | A member's reply | 42 of 2,023 | The first day: 36 by people on nobody's list, 6 of Bob's |
| | A newcomer's reaction | 4 of 53 | Oto's, as above |
| | A post's file | 3 of 46 | Bob's, as above |
| | A vouched newcomer's reply, within the hour | 2 of 381 | Tess's, on the eighth day. See below |
| its control | A member's reply | 56 of 2,049 | The first day, all by people on nobody's list |
| A | A member's reply | 147 of 10,903 | 146 on the first day, by people on nobody's list; 100 of them are Kim's. The other is Nia's. See below |
| | A newcomer's reaction | 1 of 128 | Pam's, on the first day: one node listed hers |
| A′, little room | A post's file | 1 of 29 | Larger than the room for it, as [expected](#misses-to-expect): 2.1 MB, where a node has 2.2 MB for the community and its records take 1.9 |
| D at 100 | A newcomer's reaction | 39 of 558 | By 17 people who joined on the third day, when everyone's list was filling up. See below |
| D at 250 | A newcomer's reaction | 446 of 1,606 | By 91 people who joined on the second and third day. 431 were signed while the author's node was on nobody's list, or on one or two. See below |
| | A delete, within the hour | 1 of 28 | By somebody whom only one node listed by then. See below |
| | A delete, within the day | 1 of 19 | The same one |

**In worlds A and C late isn't lost.** Every one of their late replies and reactions was on every node that was there within 22 hours of being signed, Nia's aside.

**Tess's two, in world C.** Her node had been there for nearly three days and was still on two lists, Bob's and Pam's. A node picks whom to ask in each round, and for 75 minutes neither picked hers. Then Pam's did, and everyone had both replies within six minutes.

A node introduces itself only while it has fewer than four peers it can use. Hers knew eight others about two hours after she joined, so it stopped there. Of the 46 newcomers in world A and the four C worlds, she's the only one that this left behind: after two days the other 45 were on 15 lists or more. A way back for such a node is [designed and not in force](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-21-peers-that-work-are-kept-and-an-overlooked-node-gets-back-in).

**Nia's, in world A.** She resigned as a Writer on day 25, three milliseconds after placing a last post. Every node that was there had the resignation first, so none took the placement, and only her own node shows the post, for 72 hours. That is the rule, and [the first world A showed it too](#every-miss). On day 27 she answered under it. Nobody else has that thread, so nobody could take her reply. It was never late: it had nowhere to go. In the app she's told that her post wasn't confirmed ([6.6](../46-p12-6-6-app-requirements.md)).

**In world D: people nobody lists.** A node lists 64 others at most. With 100 subscribers those lists fill up in the third and fourth day, and a full list lets some in by pushing others out. At the end 8 of the 101 nodes were on nobody's list and 7 on one or two. All 15 are people who joined on the third day, and so are the 17 who wrote the late reactions. 17 of the 39 had reached nobody when the world ended, between 3 and 25 hours after they were signed. So here late can mean never.

**At 250 it's a third of them.** These are the nodes whose owner's writing could reach 95% of the others, by the lists as they stood, read [as stage 4 did](p12-hosting.md#who-is-heard):

| At hour | 24 | 48 | 72 | 96 | 120 |
| --- | ---: | ---: | ---: | ---: | ---: |
| At 100 | 10 of 10 | 30 of 30 | 100 of 100 | 99 of 101 | 93 of 101 |
| Its control | 10 of 10 | 30 of 30 | 100 of 100 | 91 of 101 | 85 of 101 |
| At 250 | 25 of 25 | 75 of 75 | 223 of 250 | 179 of 251 | **172 of 251** |

*Corrected on 2027-01-02: the table first gave each row as it stood an hour earlier. Hour 120 is the same either way, and so is hour 96 at 100 and at 250.*

- **Most of the late reactions went nowhere.** 67 of the 446 reached everyone later, within 7.4 hours. 251 had reached nobody when the world ended. 128 had reached one to ten nodes, and those nodes couldn't be heard by everyone either.
- **They stay out.** Of the 72 at hour 96, none could be heard by everyone at hour 120, and seven more had joined them.
- **They have no voucher.** None of the 79 has one, and all 61 newcomers who have one can be heard. A node that nobody asks serves little, so it has little to be credited with. Stage 4 saw the two go together as well. Neither run shows which causes which.
- **What they take back stays too.** One of them reacted while she could still be heard, and all 250 others had it within 45 minutes. Twenty hours later she took it back. By then only one node listed hers, and only hers listed that one. So the delete reached that node, and the other 249 still had her reaction when the world ended, 26 hours later. The app promises no more than that a deleted text goes "from every node that hears of it".

**The talk isn't what leaves them out.** The control at 100 has none, and ended with 14 nodes on nobody's list and 7 on one or two. Nor did stage 6 drop anything on the way. Of the 71,510 times a node at 100 was offered a reply, it took it in all but eight, and said why in those. At 250 every one of 356,412 was taken or already there. The control's own notes can't be set beside the reactions, as was planned: only the four founding members wrote one, and their nodes were all on more than five lists.

The report leaves one row to be read: 47 times at 100, and 206 times at 250, a node went without a record for an hour though a node on its list had it. That is chance. A round asks three nodes, of up to 64, and in none of these cases had anything come from that node in that time. Over the last two days, nodes that list an author took what she wrote from her node as often as three asks at random would give, or a little more: 1,995 times at 100 where chance gives 1,808, and 4,824 at 250 where it gives 4,226.

It's how lists work today, which [stage 4's comparison](p12-hosting.md#who-is-heard) measured at 250 without talk: 160 of 250 could be heard at hour 120, and 140 after eight days. With [kept peers and a way back in](p12-hosting.md#kept-peers-and-a-way-back-in-at-250-for-eight-days-variant-d-2026-12-26), built and measured then, everyone could. Those rules aren't in force, and this round was to run without them. They're drafts, [#613](https://github.com/Jayotis/open-social-p2p/pull/613) and [#614](https://github.com/Jayotis/open-social-p2p/pull/614). On 2027-01-02 the maintainer authorized both together, [on conditions](../decisions/0047-community-subscriptions-and-hosting.md#both-parts-together-the-maintainers-decision-2027-01-02).

**A control at 250 wasn't run.** [The plan](#aim-7-nothing-else-changes) has one if the world at 250 misses a mark that the pair at 100 met. By the letter it did: both marks on deletes. But a control has no deletes and no newcomers' reactions, so it couldn't say whether size or talk kept one in. What it could show is how many are left out without talk. Stage 4 measured that at this size, and the control at 100 showed it beside this build. **The maintainer waived it on 2027-01-02.**

**What the expected misses didn't name.** They named members' replies and the large file. A newcomer's reaction, a vouched newcomer's reply, Bob's files and a delete were missed as well, from the same cause. The marks stay as written, and these are misses like the others.

#### What else it measured

Reported, with no mark. World A, with the [first world A](#world-a-what-the-community-did) beside it:

- **A reply gets round in 6 minutes,** to half the subscribers and to 95% of them, at the median. So did it then.
- **Every newcomer got a first voucher,** all 22: in busy Film after 1.7 days at the median and 2.2 at the most, in quiet Philosophy after 2.6 and 3.3. From then on they write in words.
- **Nothing was lost.** On every day the report lists, each reply of the last 30 days was on some node at the day's end.
- **A thread reopened costs little now.** A node of Film reads 18 to 39 KiB once more for it, where the first world read 16 to 62 MiB of lists again.
- **A node's round stays quick:** 0.21 seconds at the mean in Film on the last day, where a node holds some 14,900 replies. The first world's took 0.34.
- **What talk costs a node:** about 1.7 MB of discussion's lists on an ordinary day in Film and 0.2 in Philosophy, and a reply's record is 573 bytes at the median. On the last day a node's database is 140 MiB in Film and 17 in Philosophy. A home is 670 MiB at the most, most of it pictures.
- **Looking for more of an older thread,** on a node with little room: 33 looks in the five days of that copy. 26 brought something. Seven brought nothing, and for five of them another node that was online had more of the thread. A look asks three nodes at most, and the next look asks others first. Every time, the node said that it may not have the whole. [ADR 0049](../decisions/0049-community-threads-and-replies.md#asking-a-founders-node-first-investigated-not-adopted) left this count to the round.
- **Talk didn't slow the files down.** In world D at 100 and in its control a new post's file reached 95% of the subscribers in 12 minutes, at the median and at the 90th percentile. At 250 it took 36 and 36, where [stage 4](p12-hosting.md#todays-rules-at-250-for-eight-days-variant-a-2026-12-25) had 33 and 36 without talk. So that's the size and not the talk.
- **Alice's node sent 26% of the file bytes** in world D at 100 on its last two days, 25 and 29% in the control, and 31 and 33% at 250. Stage 4.6's mark of 10% is missed in all three, as it was then. It's [one of that stage's named exceptions](p12-hosting.md#the-six-named-exceptions), not one of this round's marks. The exception names 11 to 27%. It's more here because nobody else posts a file: that stage's worlds had 72 from the fourth day on, 40 of them hers, and this one has her 40. Her node sent no more copies than then: 1,902 and 1,938 a day at 250, where that stage's runs had 1,770 to 2,020.
- **What talk added to a node's traffic at 100:** about 9 MiB a day on the last day, 145 in all against 136, files included.
- **What a node pays hardly grows with the community.** From 100 to 250 subscribers, on the last day, a node's traffic went from 145 to 146 MiB and its processor time in a round from 36 to 41 ms. What grows follows the talk, of which there was 2.5 times as much: the lists of discussion a node reads, from 5 to 12 MiB a day, and its database, from 9 to 12 MiB. A round takes 1.3 seconds where it took 0.8, with 251 nodes sharing one computer.
- **Talk helped newcomers along.** A member's reply that a node passes on counts as work:

| World D, at the end | At 100 | Its control | At 250 |
| --- | ---: | ---: | ---: |
| Newcomers with a first voucher | 61 of 97 | 38 of 97 | 61 of 247 |
| Of those there for three days or more | 26 of 26 | 25 of 26 | 47 of 71 |
| Days to a first voucher, median | 2.5 | 2.5 | 2.9 |
| Newcomers who became members | 39 | 21 | 33 |
| Hours to membership, median | 65 | 72 | 88 |
| What a node holds, median: records, files, database (MiB) | 1.9, 156, 9.3 | 0.5, 160, 4.0 | 2.9, 156, 12.4 |

#### What ran beside it

Stage 6.6 was built and tested on the same computer, on the other half of its processors and with a limit on its memory.

- **772 of world A's 2,703,397 pulls timed out,** where none did in the first world A. They came in single rounds, on eight of its 45 days. In such a round many nodes' pulls stopped at once, and it took between 1 and 19 seconds where 0.15 is usual. That looks like the computer being held up. The heaviest day had 0.45% of its pulls time out, and a day is judged up to 2%. The first of those days, day 11, ran at 07:45, before anything was built beside it, so the builds aren't the whole reason.
- **In world D the pair shows it.** At 100, 315 of 424,857 pulls timed out, at least 283 of them while something of stage 6.6 was being built or tested. The control ran with nothing beside it, and none of its 423,677 did. Stage 4.6 [suspected the same](p12-hosting.md#outstanding-not-passed-and-not-exceptions) of its own timeouts at 250 and 1,000, and couldn't show it.
- **It explains no miss.** World A's are on the first day, before any of it, and Nia's. In D at 100 it can't be why 34 of the 39 reactions were late: nobody who listed their authors had a pull held up in that hour. For the other five that was so in one to three of the 20 to 60 rounds in which such a node could have asked.
- **No day was one the machine didn't keep up with,** in any world, and the kernel's log shows no fault.
- **Twice in world A, at 11:39 and 13:57, a build of stage 6.6 reached its own limit on memory and was stopped,** as it was meant to be. That took nothing from the round.
- **Nothing ran beside D at 250,** and 26 of its 1,032,454 pulls timed out all the same. At that size this computer falls behind for a moment by itself. Stage 4 [saw it too](p12-hosting.md#what-to-watch).

#### Single records that weren't judged

Beside those that were: the time they had ran past the end of the run, or a placement was taken back meanwhile or had fewer than two nodes that could witness it. None of it is a mark left open.

| Not judged, and judged | C, less room | its control | C | its control | A | A′, founders off | A′, a fifth gone | A′, little room |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| A newcomer's reaction | 0, 49 | 0, 47 | 0, 53 | 0, 55 | 0, 128 | 1, 10 | 0, 4 | 0, 15 |
| A vouched newcomer's reply | 4, 392 | 4, 397 | 4, 381 | 4, 377 | 9, 4,617 | 5, 284 | 2, 330 | 6, 701 |
| A member's reply | 5, 2,023 | 5, 2,047 | 5, 2,023 | 5, 2,049 | 6, 10,903 | 7, 396 | 13, 681 | 7, 1,067 |
| A delete, within the hour | 0, 72 | 0, 80 | 0, 72 | 0, 77 | 0, 485 | 1, 16 | 0, 26 | 0, 60 |
| A delete, within the day | 8, 64 | 8, 72 | 8, 64 | 8, 69 | 9, 476 | 12, 4 | 11, 15 | 12, 48 |
| A placement's confirmation | 11, 70 | 11, 70 | 11, 70 | 11, 70 | 14, 520 | 11, 12 | 12, 25 | 12, 50 |
| A post's file | 2, 46 | 2, 46 | 2, 46 | 2, 46 | 1, 263 | 2, 9 | 1, 17 | 3, 29 |

| World D | At 100 | Its control | At 250 |
| --- | ---: | ---: | ---: |
| A newcomer's reaction | 3, 558 | none there | 20, 1,606 |
| A vouched newcomer's reply | 8, 109 | none there | 11, 141 |
| A member's reply | 0, 56 | none there | 0, 36 |
| A delete, within the hour | 0, 16 | none there | 1, 28 |
| A delete, within the day | 8, 8 | none there | 9, 19 |
| A placement's confirmation | 4, 16 | 4, 16 | 4, 16 |

#### Against what acceptance takes

1. **Every integrity mark met in every world that gives it something to judge:** yes.
2. **Credited work verified:** 96,603 credited days, none wrong and none unverified, and every node's table agrees with its log.
3. **No record missing from a register:** none, in any world.
4. **No newcomer's reply stored again without room:** none of the 63,207 that went for room in world C with less room, and none of the 2,905 in the little-room copy.
5. **Delivery, as written:** missed in the worlds and by the numbers above, each explained. **Accepted as recorded** (the maintainer, 2027-01-02).
6. **Nothing to judge in the whole round:** one mark, that a closure lets go of no reply from outside its interval. Two node tests hold it, as [said beforehand](#the-marks).

## Order of work

1. The five tests, each its own small PR, merged once green. **Authorized.**
2. The harness and the node's events for it, with one small world in CI (a few nodes, two test days) that checks the harness counts what it says it counts. It comes forward as a draft PR for external review. **Authorized.** What the simulator needs of the node stays behind the simulator's own feature, so a built node has none of it.

Each of these waited for the maintainer's word:

3. The size trial, then the exploratory round: A, its copies, C. **Done (2026-12-28 and 29):** [the exploratory round](#the-exploratory-round-2026-12-28-and-29).
4. A PR that fixes the marks' numbers from what those showed, for the maintainer's review. **Brought forward as a draft** with the round's results: [proposed for the formal round](#proposed-for-the-formal-round).
   Accepted and [frozen](#the-formal-round-frozen-2026-12-31) on 2026-12-31.
5. The formal round, one world at a time, each started when ready. **Done (2027-01-01 and 02),** on its fourth start: [the results](#the-round-on-build-ed0217c-all-eleven-worlds-2027-01-01-and-02).
6. World E, once the device checks are over and that machine is free. **Not run:** in the backlog, with the other questions of cost and speed.
7. The report here, with every miss explained. **Done.** Stage 6's end-of-stage review is [in Doc 46](../46-p12-6-6-app-requirements.md#stage-6s-closing-review).

6.6 was built beside it, and after both comes the [consolidation round](../42-p12-build-plan.md#consolidation-after-stage-6-decided-2026-12-27) before stage 7.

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
