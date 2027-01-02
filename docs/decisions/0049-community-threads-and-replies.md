# ADR 0049: Community threads and nested replies

**Status:** Accepted (2026-12-16). The maintainer reviewed the first draft and asked for nine revisions ([the table below](#what-the-review-changed)), then decided the six choices that were left and asked for the clarifications made in this version ([Choices decided](#choices-decided)). All of it is built, the last on 2027-01-01: [As built](#as-built) says how, and where the code differs from this record. Its numbers were set here unmeasured, and [the measured run](../testing/p12-threads.md#the-round-on-build-ed0217c-all-eleven-worlds-2027-01-01-and-02) says what came of them. The spec for stage 6 of the [P12 build plan](../42-p12-build-plan.md#stage-6--threads-and-nested-replies-docs-25-36-adr-0049). It carries out [Doc 25](../25-p12-5-thread-admission-and-nested-replies.md) and decisions 31 to 40 of [Doc 36](../36-p12-technical-thread-admission-and-replies.md), with **decision 35 amended by the maintainer** ([6.2](#62-replies)): a new subscriber takes part at once with emoji, and with text once a member's node has vouched for theirs. It amends [ADR 0045](0045-community-records-and-sync.md) (§2.2 to §2.4: a sixth scope, how discussion is listed and fetched, when a new epoch is made), [ADR 0047 §4.5](0047-community-subscriptions-and-hosting.md#45-one-budget) (where discussion sits in the order of room) and [ADR 0048](0048-community-standing-and-sponsorship.md) in three places (what counts as work, what a used sponsorship keeps, and which expired vouchers a node may trim), each as its part is built. Until then those records describe the code as it is. It changes nothing in how files are distributed.

## How to read this record

Stage 6 lets a community talk: an author places a post in a community, and subscribers answer it and each other. The review of 2026-12-16 read the plan against the code and found that the store, the budget and sync were built for records that members write and every node keeps. Replies are written by anyone who subscribes, and no node can keep them all. So this record has two parts.

- **[Foundations](#60-foundations)** (6.0a to 6.0i) are what has to be decided before any stage 6 code: what a node must keep and what may go, how much room talk may take and from whom, what a node holds when it holds part of a discussion, how sync lists it, how deletes keep working, and what earns standing.
- **[The stage's own parts](#61-placements-and-receipts)** (6.1 to 6.6) are the records and rules Doc 42 lists, written on those foundations.

[What changes in the code that exists](#what-changes-in-the-code-that-exists) lists every change to sync, to which records are let in, and to storage, each with the reason for it. This record is accepted. Stage 6's code keeps its place in the [order of building](#order-of-building): after stage 4.6 is accepted and the cleanup is merged.

The aim throughout is to reuse what exists: the checking path, the pending table, pulls, the voucher check, the tombstone table, the budget's order of room. Where something new is needed it's named as new.

People below: **Alice** writes posts, **Kim**, **Bob**, **Jo** and **Jimmy** subscribe, **Mallory** is hostile.

## Context

### What stage 6 must establish

Each is an aim the measured run (6.5) has to test.

1. **Kim can take part at once, and in words once her node has worked for a member's.** She subscribed today and has no standing. Her reactions and emoji replies reach other subscribers while Alice's node and every moderator's node are off. When one recognized member's node has vouched for hers, her text replies are taken everywhere, and nobody approved anything.
2. **Every node shows the same conversation from the same records.** Whatever order they arrived in, and after a restart, a reply sits under the reply it answered, and a closed thread holds the same replies.
3. **What an author deletes is gone, and what answered it stays.** The deleted text or post leaves every node that learns of the delete, and doesn't come back there while the node remembers the delete. The replies under it keep their place, through deletion, withdrawal and return.
4. **Talk can't be used to take a community away, or to earn standing.** No one identity, and no number of free identities, takes room from members' discussion, from files, or from the records a community is checked by. None of them pauses a community, and none earns a day's work by writing.
5. **A node that keeps part of a discussion says so.** It's never shown as behind for what it chose not to keep. A newcomer reads the recent discussion without listing the community's whole history, and can fetch older threads a page at a time.
6. **A placement legitimately made stands.** Nothing its author or sponsor signs later, whatever date they give it, takes it back. One made after the authority behind it ended doesn't count.
7. **Nothing else changes.** Ordinary replies (ADR 0028), follower sync, and file distribution as stage 4.6 measures it behave as before.
8. **Reading is private.** A visitor reads a public discussion without showing who they are, and a subscriber opening an old thread isn't tied to her community identity by it.

### What the code has today

Checked on main at e75d838.

- **One list of what a record needs.** `CommunityRecord::dependencies` (`osp-proto/src/community.rs`) names the records a record is checked against. A record waits for them in the pending table, each is written to `community_deps`, and **any record a kept record depends on is essential** (`ESSENTIAL` in `db/community_budget.rs`): never removed for room, able to take a fifth of the community's room back from ordinary records, and, if essential records alone don't fit, a reason to pause the community and remove everything. It was built for evidence: a sponsorship keeps the vouchers it names.
- **Records come before files, and nothing limits how many one identity sends.** A record that doesn't fit the budget left lets the community's copies of files go (`RecordRooms::reserve`). Where sponsorships are checked the code says: "No limit on how many is checked here: what a node holds depends on what arrived when, so limits are for signing." Limits bind honest nodes only. That's sound today because only members write content.
- **Whoever serves a record another node lacked is credited a day's work for it,** unless they wrote it (`note_work`, [ADR 0048 §5.1](0048-community-standing-and-sponsorship.md#51-community-work)). ADR 0048 counts on this: "More identities don't create more demand for work." That's true today for the same reason: only members write records.
- **Sync lists everything, oldest first.** Kim's node lists Bob's records in the order Bob's node stored them, from a cursor, and has caught up in a scope when it has read one peer's list to its end. A record it couldn't take for room is passed over and the community is marked behind; when room comes its cursors start over.
- **Every removal makes a new epoch.** An epoch is a random value a node gives with its lists; a peer that sees a new one lists all of that node's communities from the start. Seven places make one, all of them removals: ordinary records removed for room (two places), a community paused for room, a former subscription's remains removed or trimmed (three places), and expired vouchers trimmed.
- **A delete is essential and kept for good.** A delete that arrives before its target is kept only if its signer is the founder or a member, so free keys can't fill the store with deletes of nothing. A node that holds a record's delete serves the delete and no longer the record. When a community is paused, each delete is kept as a tombstone: the target's ID and its author, counted as 192 bytes.
- **Declarations stay home.** Kim's node signs a participation declaration when she subscribes. It's kept only on her node and served to nobody (`OWN_ONLY`).
- **Standing is checked by what a record names,** at the record's own signed date. `basis_check` (`osp-proto/src/standing.rs`) reads a basis, founding or named vouchers, and answers that it holds, fails, or is unknown until a named voucher is here. Sponsorships are checked that way. The proto's header states the limit: a dishonest former Writer can date one inside the time her basis covers, and "stage 6 must settle this, with the order of placements and withdrawals, before placements are enabled."
- **The only record carrying a post is the test fixture's note.** Distribution reads the files to fetch from it. A thread's ID, `BLAKE3("osp-thread-v0" ‖ community ID ‖ post ID)`, is already in the proto.

### What the review changed

The maintainer's nine points of 2026-12-16, and where this version answers each.

| Point | Where |
| --- | --- |
| 1. Structure apart from content; the whole path above a reply is kept; no storage design built around one person's thousand replies, only reasonable safeguards | [6.0b](#60b-small-signed-records-and-content-that-can-be-taken-away), [6.0c](#60c-what-a-node-keeps) |
| 2. Thirty days, the split at half and the newcomers' part, for testing; unused room stays usable; opened files, changes in standing and members answering newcomers made clear; older discussion fetched a part at a time | [6.0c](#60c-what-a-node-keeps), [6.0d](#60d-room-discussion-and-files), [6.4](#64-reading) |
| 3. Decision 35 amended: emoji at once, text once enough verified work, by the existing mechanisms; writing earns no standing | [6.0e](#60e-limits-on-what-a-node-takes-in), [6.0i](#60i-work-and-standing), [6.2](#62-replies) |
| 4. Unkept history apart from out of date; no unnecessary epochs, with the tests named; a list's unsigned details can't hide a record for good | [6.0f](#60f-sync-for-discussion), [6.0h](#60h-what-the-owner-is-told), [Tests](#tests) |
| 5. Two witnesses; the existing minimum of four founding members; stale authority, late receipts and too few witnesses made clear; a receipt is what a witness saw, not the time | [6.1](#61-placements-and-receipts) |
| 6. Closing a thread gives every node the same answer, without a receipt for each reply | [6.3](#63-deletion-withdrawal-and-closing) |
| 7. No fixed end date that lets deleted text back; bounded protection with its limits said; any eligible node carries a post's own signed delete; the conversation survives | [6.0g](#60g-deletes), [6.3](#63-deletion-withdrawal-and-closing) |
| 8. No evidence of discussion becomes an essential obligation without bound; safe before stages 7.3 and 12; moderators' and founders' part kept; the fixture note kept | [6.0a](#60a-stage-6-adds-nothing-essential), [6.0c](#60c-what-a-node-keeps), [What stage 6 keeps](#what-stage-6-keeps-and-what-bounds-it) |
| 9. Proportionate; existing mechanisms reused; only what prevents building is raised | Throughout; [what was found](#found-while-revising) |

The six choices that revision left were decided the same day: [Choices decided](#choices-decided).

### Found while revising

Three things the first draft missed, each of which would have stopped the stage from being safe.

- **Free identities could have earned standing by writing.** Mallory's first identity writes a reply; her node, working for her second identity, serves it to Alice's node, which lacked it. Today that's a day's work. Three days of it is a voucher. [6.0i](#60i-work-and-standing) closes it.
- **One reply no node can check would have stopped a peer's whole list.** Today a cursor waits before a record whose evidence hasn't come. With evidence that may be gone from a peer for good, that wait would never end. [6.0f](#60f-sync-for-discussion) passes such a reply instead.
- **A sponsorship used by a placement would have kept its vouchers essential for as long as the thread lasts.** ADR 0048 says so today. [6.0a](#60a-stage-6-adds-nothing-essential) ends it at the placement's confirmation.

## Decision

### Words used below

- **Structure record:** a placement or a reply. It's small and signed, says where it sits in a thread, and commits to its content by a hash. The content isn't in it.
- **Content:** a placement's post, and a reply's text. It travels with its structure record and can be taken away without it.
- **Evidence:** a record another record is checked against. Kim's reply is checked against her declaration.
- **Context:** a record another record refers to so a reader can follow the conversation. A reply's parent is its context, and so is everything above the parent.
- **Kept with:** a record kept with another is counted in the same room, and goes when the last record naming it goes, unless another rule keeps it anyway.
- **Tip:** a reply that nothing the node holds answers.
- **Horizon:** on one node, for one community, the date from which the node means to hold replies. Before it, the node promises nothing.
- **Recognized member** and **standing:** as in [ADR 0048](0048-community-standing-and-sponsorship.md#words-used-below). A **newcomer** is a subscriber who isn't a recognized member, whether or not a member's node has vouched for theirs yet.
- **Basis:** as a voucher's issuer basis in ADR 0048: founding standing, or named vouchers.

### 6.0 Foundations

#### 6.0a Stage 6 adds nothing essential

Today any record a kept record depends on is essential. That stays for the kinds that exist. **For stage 6's kinds, a link never makes anything essential, and none of the kinds is essential itself.** `ESSENTIAL` stops reading links from them. So the essential records after stage 6 are the essential records before it, however much is said in a community and however many threads it has. Nothing in stage 6 can pause a community or take from the essential reserve, and that holds before stage 7.3's roster anchors and stage 12's retention exist.

A stage 6 record still has two kinds of link, and the node treats them differently when it checks the record.

- **Evidence** is checked. A reply's evidence is the founding record, its author's declaration, and the vouchers its basis names. Evidence that isn't here is waited for in the pending table and fetched from the sender, as now.
- **Context** says where the record sits. A reply's parent must be here, and in the same thread and community.

Both are **kept with** the record. A node serves a stage 6 record only together with what's kept with it, so whoever is offered a record can fetch what it's checked by from the same peer.

**What a reply keeps with it:** its text, its declaration, the vouchers it names (at most 8, the limit a basis has today), and its parent. So Mallory's chain of 10,000 replies, each answering the last, is 10,000 records in discussion's room. It can all be let go, last reply first. Nothing in it is essential and it can't pause a community.

**What a placement keeps with it:** its post, its receipts, and the vouchers the receipts name (6.1). Its own authority, a sponsorship or its author's bases, is read by the witnesses and by nodes that show it before it's confirmed. After that the receipts are its proof, which is what decision 33 made them for, and a node that meets it later never asks for its authority.

**What stage 6 doesn't keep: the chain behind a voucher.** A voucher is proved by its issuer's vouchers, and theirs, back to founding. Those are standing's, kept and trimmed by ADR 0048's rules, and a node that has checked a voucher keeps its verdict as it does now. Stage 6 asks nothing of that chain that stage 5 doesn't already ask for today's members. What that means for a node that joins late is a [stated limit](#stated-limits).

**The proof stays beside what it proves.** A reply or a receipt is checked at its own signed date, so a voucher that expires later takes nothing from a record signed while it was valid ([6.2](#62-replies)). For that to stay checkable, a voucher that a held reply or receipt names isn't removed when standing trims expired vouchers for room. From then on it's kept with the record that names it: counted where that record is counted, no longer essential, and gone with the last of them.

**ADR 0048's rules for keeping vouchers change in three places.** "A voucher is kept while anything in effect depends on it: a valid voucher, a live Writer recognition or a used sponsorship" loses the used sponsorship. "From stage 6 a placement that names it keeps it the same way" becomes: a placement needs its sponsorship until it's confirmed, and keeps nothing essential. And the trimming of expired vouchers passes over one that a held reply or receipt names, as above.

#### 6.0b Small signed records, and content that can be taken away

Accepted on review, and unchanged. A structure record carries no text. A reply commits to its text with `BLAKE3(salt ‖ text)`, and the text and its 16-byte salt travel beside it. A placement names its post by the post's ID, which is already the hash of the post's signed bytes, and the post travels beside it. A node checks the content against the commitment when it arrives.

This is what makes a deleted reply a real placeholder. When Kim deletes her reply, every node drops the text and the salt, and keeps the record: about 500 bytes that say who wrote it, when, in which thread and under which parent, with her signature. Jo, who subscribes a month later, is given that record and Kim's delete. His node checks both itself: the signature, that the delete is by the record's author, and where the record sits. It never had the text and never needs it. Nothing about a deleted reply is taken on a peer's word, and nothing of the text is left: the salt goes with it, so the hash that remains can't confirm a guess.

The same holds for a post its author deleted or withdrew from the community (6.3), and it's the shape stage 10 needs for hiding and removing: the content stops being served and the thread keeps its shape.

**Content is taken, counted and let go with its record,** except when a delete or withdrawal takes it away alone. A node never keeps text without its record, and never serves a record it holds live without its content.

#### 6.0c What a node keeps

Two rules, accepted on review, give every node a thread it can show whole without making any of it permanent.

- **A node holds a reply only together with its parent,** and so with everything above it up to the top of its thread. Every reply a node holds can be placed, and is checked against the parent it really names. A reply whose parent the node won't take isn't taken either.
- **A node lets a reply go only when it holds no reply to it.** Threads shrink from their tips. What's left is always a thread with its top on.

**Long chains get the ordinary safeguards and nothing more.** One person answering themselves a thousand times is rare, and nothing here is built around it. What applies to it is what applies to every reply: the day's limit per author (6.0e), so a member's chain of a thousand takes ten days and a newcomer's a hundred; its author's part of the room (6.0d); letting go tip first; and a path listed 100 entries a page, at most 10 pages for one community and peer in a pull, whatever number of replies they're for (6.0f). A reply whose path isn't walked inside its 20 minutes in the pending table is passed and offered again. Nothing else is built for long paths: no second store, index or summary of a thread's ancestry. No depth is invalid (decision 34). A reply's ID is the hash of bytes that contain its parent's ID, so a reply can't be its own ancestor and no check for cycles is needed.

**The horizon.** A node doesn't keep a community's whole discussion unless it has the room.

- When Jo subscribes, his node's horizon for the community is 30 days back (provisional, accepted for testing). It asks peers only for replies dated after the horizon. Older replies come only as the context of newer ones, or when Jo opens their thread.
- When discussion needs room (6.0d), the node lets tips go, oldest first, and the horizon moves forward to the date of the newest reply it let go. A reply let go this way isn't asked for again. *(Amended 2026-12-30: neither is a newcomer's that went past their tenth, while the room is as it was: [below](#amendment-a-newcomers-reply-that-gave-way-isnt-fetched-again-while-the-room-is-as-it-was-2026-12-30).)*
- When Jo gives the community more room, the horizon goes back to where the lack of room pushed it from, no further than 30 days before that day, and his node lists discussion from there again.
- Tips in threads the owner never opened go before tips in threads she opened or wrote in. Her own replies never go for room, as her own records never do (ADR 0047, 2026-12-11).

**Older discussion is fetched a page at a time** (6.4). Opening an older thread brings its first 100 records, and reading on brings the next 100, each page only if there's room for it. What comes this way counts as opened.

**A moderator's or founder's node keeps the whole discussion while it has room** (Doc 36, decision 36: "moderators prioritize complete discussion records"). It sets no horizon when it joins and lists discussion from the start, so it's where older threads can be fetched from. Its owner's budget still binds it, and so does the split with files at half (6.0d): when room runs short it follows the same rules as any node, its horizon moving forward as any node's does, and tells its owner that the community's whole discussion no longer fits. In stage 6 a moderator is a founder, as in stage 5.

**Placements are not behind the horizon.** A node lists every placement, as it lists every post's record now. So it knows every thread that exists, and distribution knows every file, exactly as today. Trimming them by age is stage 12's history retention.

#### 6.0d Room: discussion and files

ADR 0047's order of room (2026-12-11) gains one place and changes nothing above or below it.

1. Essential records. Unchanged, and stage 6 adds none.
2. The owner's own records. Unchanged; her placements and replies are among them.
3. The community's other records. Unchanged; placements join them, each with its post and its receipts, as the posts' records they are.
4. **Discussion:** replies, their texts, the declarations and vouchers they name, their deletes, and tombstones. New.
5. Files the owner opened. Unchanged.
6. Copies fetched automatically. Unchanged.

**Discussion and files share what's left after the records, split at half** (provisional, accepted for testing).

- A reply that doesn't fit lets copies the node fetched on its own go, as a record does now, only while discussion holds less than half. Past half it lets discussion's own oldest tips go.
- When a wanted file doesn't fit and discussion holds more than half, discussion's oldest tips go, down to half.

**Unused room is used.** Each side may hold more than half while the other doesn't want the room. A community that only talks may use its whole share for talk, a community of videos keeps at least half for them, and neither can crowd the other out. Every bound below works the same way: it decides who gives way when room is wanted, and stops nobody from using room that's free.

**Files the owner opened keep their protection.** ADR 0047's bound (2026-12-12) gives them half the room for media, and already says how a later stage fits: "Should a later stage set room aside ahead of media, it comes off first too." So the room for media is what's left after the records and after what discussion holds.

- A reply takes room only from copies the node fetched on its own. It never takes the room of a file the owner opened that's inside its half.
- Discussion can't push files below half of what's left after the records, so the files Kim opened keep at least a quarter of that protected, whatever is said in the community.
- When discussion grows, their half shrinks with the room for media, and the least lately opened lose their protected places first, as ADR 0047 has it when records grow. Nothing is deleted at that moment: such a file becomes an ordinary copy and goes only when room is needed.

**Newcomers' replies are sure of a tenth of discussion's half, and of no more** (provisional, accepted for testing). Past its tenth, a newcomer's reply is taken only into room nothing else is using. It never lets a copy or a member's reply go, and it's the first thing to go when anything else wants the room. Inside the tenth, a newcomer's new reply takes the place of the oldest tip of whichever newcomer holds the most there. That's the level cut the budget already uses between communities and between tags: one identity that floods loses its own replies first, and can't take another newcomer's place. *(Amended 2026-12-30: past the tenth, whatever wants the room, whoever holds the most gives first; and a newcomer's reply never takes the place of a newer one of its own author's: [below](#amendment-a-newcomers-reply-that-gave-way-isnt-fetched-again-while-the-room-is-as-it-was-2026-12-30). Amended 2026-12-31: nor anybody's place, if one of its author's that's as new or newer went and there was no room for it since: [each newcomer has a horizon](#amendment-each-newcomer-has-a-horizon-2026-12-31).)*

**Clarified by the maintainer (2026-12-28).** "Newcomers are guaranteed their tenth of discussion's half. Members may borrow unused space, and newcomers may reclaim that allocation. Beyond the tenth, newcomers must not displace members or files. Pending discussion records count against the appropriate newcomer allocation. The owner's own replies remain protected." What each sentence means for a node, and what was corrected to hold it, is under [Room, clarified](#room-clarified-and-what-a-flood-on-a-small-node-found-2026-12-28).

**A reply's part is fixed by what it names.** Its basis (6.2) shows what its author was at its signed date, and that decides its part for as long as it's held. Kim's replies from before she was a member stay in the newcomers' part after she becomes one. Bob's from when he was a member stay in the members' part after he lapses or leaves. Nothing moves when someone's standing changes, so nodes don't differ by when they heard of the change.

**A member's reply is a member's, wherever it sits.** It counts in the members' part and never gives way to a newcomer's. When a member answers a newcomer, the newcomers' replies above that answer, up to the top or to the next member's reply, count with the members' for as long as that answer is held: a node can't keep the member's answer without them (6.0c), and a member chose to answer them. *(Corrected 2026-12-30: as built they stayed there once the answer had gone. And what this node lacks above a member's answer has room as the answer does, stored with it or not at all: [below](#what-a-reply-needs-above-it).)* Replies under a member's reply count by their own authors. So welcoming a newcomer never puts a member's words at risk. Mallory can't move her own chain into the members' part by herself; a recognized member has to answer it, which is a [stated limit](#stated-limits).

**Older threads the owner opened take at most half of discussion's room** (provisional), the thread opened least lately going first. It's the same shape as the bound on opened files, for the same reason: what she read last month shouldn't leave no room for what's said today.

**The budget asks, discussion answers.** [Doc 43](../43-p12-community-distribution-as-built.md) asks for a review, before stage 6, of how the budget and standing call into each other, and suggests the direction: "the budget owns making room, and asks each domain what it can let go." Discussion is built that way from the start. It answers three questions: how many bytes it holds, in which part; what it would let go next; and let go of this many bytes. The budget alone decides when. Moving standing's upkeep of the voucher chain behind the same three questions is that review's work, done as its own change before 6.1.

#### 6.0e Limits on what a node takes in

Signing limits don't stop Mallory: her node isn't honest. So **every receiving node enforces the limits below on what it takes in.** They decide what a node **holds**, never whether a reply is **valid**. A reply not taken for a limit is not bad data: it costs its sender no standing, and the node doesn't call it invalid.

- **An emoji reply is at most 128 bytes** (provisional) of emoji and ordinary spacing, and nothing else ([6.2](#62-replies) says how that's checked). Anyone with a declaration may send one.
- **A text reply is at most 4,000 bytes,** as an ordinary reply's (ADR 0028). Text only (Doc 42). Its basis must show that a recognized member's node has vouched for its author's (6.2).
- **Per author, per community, per UTC day by the reply's signed date:** 100 replies in all, and of them at most 10 that don't stand on a recognized member's basis, emoji and text together (provisional). Each reply is counted by what it stands on itself, and becoming a member during the day starts neither count over ([decided on 2026-12-29](#a-days-two-counts-2026-12-29); as first written this was "100 from a recognized member, 10 from anyone else", which made what a node held depend on the order of arrival). Within the counts the first to arrive are taken. An honest node signs within the same limits, so for an honest author every node holds the same replies. Only a dishonest author's surplus differs from node to node, and replies to the surplus live only where it does.
- **A reply dated more than 10 minutes ahead of the node's clock isn't taken,** so nobody spends tomorrow's allowance today. A reply dated at or before the horizon isn't taken unless it's context or its thread was opened.
- **Which count a reply is in is read from the reply itself:** its basis, checked at its signed date. It's the same on every node that holds the same records.
- **Deletes aren't counted.** A delete is taken only with the record it deletes (6.0g), so there's never more of them than replies.

**The work discussion asks of a node is bounded on the whole node and in each community.** These are limits the code has today, applied to discussion's requests. All are provisional.

- **Serving.** `path` and `thread` (6.0f) are requests in the same connections as `ids` and `get`, under the same limits: 16 pulls served at once on the whole node, 256 requests in one connection, 20 seconds a request, and a `get` page of at most 100 records and 256 KiB.
- **Asking.** In one pull of one community from one peer: 10 pages of `ids`, as now, and 10 pages of `path`, whatever number of replies they're for.
- **Waiting.** The pending table's limits stay: 1,000 records on the node, 200 a community, 20 minutes.
- **Older history.** A node fetches it only when its owner opens a thread, a page of 100 at a time as she reads (6.4), and holds it inside half of discussion's room (6.0d). A moderator's or founder's node, which lists from the start, does that at a pull's ordinary pace.

What this leaves Mallory, with any number of free identities that no member's node has vouched for: emoji only, a tenth of discussion's half on each node, where she crowds other newcomers and nobody else.

#### 6.0f Sync for discussion

Sync stays pulls only, every 3 minutes, 10 pages a community and peer. Five things change.

1. **A sixth scope, `discussion`,** for replies and their deletes. It's pulled after content and before discovery. Placements, receipts and sponsorships stay in content, listed in full.
2. **`ids` for discussion takes `since`:** the peer lists only replies dated after it, deletes of such replies, and deletes that are themselves dated after it. Kim's node sends its horizon. Each entry gives the record's author and date as well as its ID and kind, and a delete's entry the record it deletes, so a node passes by what it won't take, over a limit, before its horizon, or a delete of a record it doesn't hold, without fetching it. *(Amended 2026-12-30: and a newcomer's reply its store wouldn't take: [below](#amendment-a-newcomers-reply-that-gave-way-isnt-fetched-again-while-the-room-is-as-it-was-2026-12-30).)* *(Amended 2026-12-25: the deletes dated after the horizon, and the record a delete's entry names. As first written, a delete of a reply older than the horizon was never listed, so it didn't reach a node that held that reply as the context of a newer one: [a delete of a record held as context](#a-delete-of-a-record-held-as-context).)* A flood then costs a node a line of a list for each record it passes by, not a fetch of up to 4,000 bytes.
3. **`get` answers carry content:** for each structure record the peer holds live, its text or post. For a deleted one, its delete instead.
4. **Two new requests.** `path { community, record }` lists the records from `record`'s parent up to the top of its thread, nearest first, at most 100 a page, each entry as `ids` gives it. Kim's node reads on until it meets a record it holds, then fetches the ones it lacks from that end down, so every record it stores has its parent already and only the one reply waits. *(Amended 2026-12-30: they're stored together with that reply or not at all: [below](#what-a-reply-needs-above-it).)* It replaces asking for a missing parent one level a round. `thread { community, thread, after }` lists one thread's records whatever their date, 100 a page, in the order the peer stored them, so each page can be shown as it comes.
5. **The cursor passes five things and waits for two.** It moves past a record that was stored, refused for good, not taken for a limit, outside the horizon, or still without its evidence when its 20 minutes in the pending table end. It stops before one still waiting or not yet fetched. None of the five marks the community behind.

**A reply nobody can check here is passed, not waited for.** Unknown isn't invalid, and it isn't a reason to stop either. A reply whose evidence a peer can't supply is passed in that peer's list, offered again by the next peer's, and asked for again when its thread is opened. Without this, one such reply would hold up everything after it in a peer's list for good.

**What a list says is a hint, never a fact.** The author and date in a list's entry aren't signed there; only the record is. Three rules keep a dishonest peer from hiding a legitimate record from Kim's node for good.

- **A hint only makes Kim's node pass a record by in that one peer's list.** Nothing is remembered about the record itself, so the next peer's list offers it afresh. A peer that lies in its list gains nothing over one that leaves the record out, which any peer can always do.
- **Counts are of records held and checked.** Bob's limit for the day is counted from Bob's replies on Kim's node, never from entries that say "Bob".
- **A record that comes and doesn't match its entry is bad data from that peer,** as bytes that don't match their hash are (ADR 0047).

What's left is the limit sync has always had: a node whose every peer lies learns nothing true.

**Removals make no new epoch.** All seven places that make one today are removals, and from reading the code none of them needs it:

| Where a new epoch is made today | From stage 6 |
| --- | --- |
| Ordinary records removed for room: `remove_ordinary_records`, and making room when a record is taken in (`db/community.rs`) | None |
| A community paused for room | None |
| A former subscription's remains removed, trimmed, or pushed out by a newer one | None |
| Expired vouchers trimmed (`db/community_walk.rs`) | None |
| The community tables first made, or rebuilt | Kept |

A record's place in a node's list comes from one counter for the whole node that only goes up (`next_seq`). A removal leaves a gap. A record a node lets go and later takes back gets a new, higher number, so a peer's cursor finds it again. A delete gets its own, later number. So after a removal a peer's cursor is still right, and a new epoch only makes every peer list every community of that node from the start. With discussion being let go all day, that would be most of what sync did.

This is read in the code, not shown. The change is its own PR, made only after the [tests](#tests) the maintainer named pass on it: removal and taking back, deletes, restarts, a budget under pressure, catching up when room increases, and several communities on one node. A node's own cursors still start over when it catches up after lacking room, as now. They don't when it lets discussion go on purpose: there's nothing to fetch back.

**Recent first** (Doc 42, 6.4) is met by the horizon, not by reversing the list: Jo's node lists the last 30 days and nothing older. Inside those days it still lists in the order the peer stored them, which brings parents before their replies. Listing newest first would need a second cursor running backward; it's left out unless the measured run shows joining a busy community takes too long.

#### 6.0g Deletes

**A delete takes the content and leaves the record** (6.0b). ADR 0045's rule that deletes win is kept.

- **A delete of a structure record is fetched together with that record.** The peer holds both, lists both, and sends both. Jo's node checks the delete against the record's author, or against its proof (below), there and then. It stores the record and the delete and never the content.
- **While a node holds the record, it holds the delete with it:** counted as discussion, let go with it, tips first. It isn't essential. Today every delete is; that stays true for every other kind.
- **When a node lets the record go, or never wanted it, it keeps a tombstone:** the record's ID and its author, in the table that exists (`community_tombstones`). If a peer that hasn't heard of the delete offers the record later, its content isn't taken.
- **A delete travels to nodes whose cursors have passed its record,** as now: it gets its own, later place in each node's list.

**A tombstone has no end date.** The first draft ended them after 30 days, which would have let a node that knew of a delete take the deleted text back from a peer that didn't. Instead they're bounded by room: **tombstones take at most a tenth of discussion's room** (provisional), newcomers' tombstones inside the newcomers' part, and past that the oldest go first. Made exact on review, 2026-12-27: the newcomers' tombstones have a tenth of the tombstones' room and no more, [whether or not the rest of it is free](#corrected-on-review-2026-12-27). Counted at 192 bytes as today, a tenth of 100 MB is about 50,000 of them.

This is accepted for development, with the limit it has. A node that lets a tombstone go for room no longer knows of that delete, and a peer that's out of date can then bring the deleted text back to it, until the delete arrives again. That's a [stated limit](#stated-limits), and closing it belongs to stage 12's history retention, before any public release.

**A post's own signed delete is carried by any node that has it.** Alice deletes a post with the ordinary delete (ADR 0019), which goes to her followers. The community `delete` gains one optional field, `proof`:

```text
delete {
    object,   // the record taken back
    proof,    // absent when the signer wrote that record; otherwise the post's own signed delete
}
```

- **Alice's node** writes a community delete of each placement of the post, signed by her, with no proof. That's the author's own, as today.
- **Any node in the community that holds her ordinary delete and a placement of that post,** and no delete of that placement yet, writes a community delete of the placement with her signed delete as the proof. It does so by itself. Whether its owner is a member, a newcomer, or has never written there makes no difference.
- **The proof decides, and nothing about the carrier is checked.** A node takes a carried delete when the proof is a valid delete of the placement's post, signed by the identity that signed the placement. The carrier deletes nothing: it delivers Alice's own decision. So a carried delete counts as Alice's wherever her own would. It takes the placement out of the live records, and its tombstone is under her identity.
- **A carrier signs with a key made for that one record,** not with its owner's identity, as a viewing endpoint uses a key of its own. Signed by Kim, the record would tell everyone that she subscribes and that her node had Alice's delete, and nothing reads the signer anyway.
- **A node keeps the first delete of a placement it takes** and passes any other by: they all say the same thing. Nodes may hold different ones, with the same effect on each.
- A node that holds Alice's ordinary delete stops showing and serving the post at once, whether or not a community delete has reached it.

**Keeping carriers to recognized members wouldn't make the safeguard for early deletes simpler,** so that limit isn't taken. The safeguard (next) is untouched, and a carried delete doesn't lean on it: an honest peer holds a placement's delete only with the placement, and sends both. Members only would have added a check instead. The store knows who is a member now, not who was one at a record's date, so every node would have had to check the carrier's standing by a named basis, as a receipt's witness is checked, for a record its proof already decides.

**Deletes that arrive before their records.** ADR 0045's rule stays for the founder and members: their early delete is kept, and when its record comes that record is never live. A delete from anyone else that's offered before its record, a newcomer's own or a carried one, waits for the record as a record waits for its evidence, within the pending table's limits. If the record doesn't come the delete is passed, not refused, and the next list that offers the record offers its delete with it. An ordinary delete of a post that a node holds when a placement of that post arrives: the post is never fetched or shown. A tombstone, then the record with its text from a peer that's out of date: the record is stored, the text never.

**One defect in today's code is closed by this, and needs a test either way.** A delete that arrives before its target from someone who is neither founder nor member is refused, and a refused record is passed for good: that peer's list never offers it again. With only members writing content it can't be refused wrongly today. With subscribers writing it would be, if their deletes were still checked without their targets. They no longer are. A node test will hold the case: Kim, a newcomer, deletes her reply; Jo's node is offered the delete before it has the reply; the text is never shown on Jo's node.

#### 6.0h What the owner is told

The catch-up states of ADR 0047 §4.5 keep their meanings. Discussion adds its own facts and never uses "behind": **history a node chose not to keep is not a community that's out of date.**

| What's true on Jo's node | What he's told | Is it a fault? |
| --- | --- | --- |
| It holds replies from its horizon on | "Keeps replies since 16 November" | No. It's what the node does |
| It let replies of a thread go for room, and remembers which | In the thread, how many: "12 replies that were kept here went to make room", with a way to look for them | No |
| A thread began at or before its horizon, or replies of it went for room and the node no longer remembers which | In the thread: "Earlier replies may not be here", with a way to look for more | No |
| A moderator's or founder's node can't hold the whole discussion | "This node keeps the community's discussion for others, and it no longer fits" | Not a fault; the owner may want to act |
| It hasn't yet read a peer's list to its end | "Catching up" | No, it passes |
| No peer answers | "Nobody answered just now; still trying" | Not the node's |
| A record the community is checked by found no room | "Out of date: it needs more room" | Yes: the owner has to act |

A node can't know of replies no peer listed to it, so it never says a thread is complete. It says what it holds and since when.

*Amended 2026-12-29: the second and third rows were one, "It let part of a thread go, or never listed its older part", told as "Earlier replies aren't kept on this node". What a node let go itself is now told apart from earlier history it never held, and reading one peer's list ends neither. [The amendment](#amendment-what-a-node-says-of-a-thread-it-holds-part-of-2026-12-29) is accepted, and [built](#as-built-2026-12-29).*

#### 6.0i Work and standing

ADR 0048's rules for work that was requested, needed and checked are kept. Two things are said so they stay true once subscribers write.

- **Writing earns no standing.** A reply, a reaction or a placement is a social contribution. None of them counts toward a voucher, as a record's own author earns nothing for serving it today.
- **Carrying a record that no recognized member's standing is behind is never a day's work:** a newcomer's reply or its delete, a declaration, a carried delete. *(Amended 2026-12-31: ADR 0048 now says for [every kind](0048-community-standing-and-sponsorship.md#which-records-are-work) what shows a member's standing behind it, and when.)* Carrying a recognized member's reply is, as carrying any member's record is now, and so is carrying a placement, which a Writer or a sponsor answers for. Which a reply is, is read from its own basis, never from the part of the room it's counted in. A need that free identities can make for nothing isn't a need the community has, and activity made up for the purpose must not make a working relationship. Without this rule Mallory earns standing by serving her own identities' replies to members' nodes ([found while revising](#found-while-revising)).

So what Kim's node does to open text for her is what earns standing today: it serves members' nodes records and files they lacked, including members' replies.

### 6.1 Placements and receipts

Two new kinds, in the content scope.

```text
placement {
    post,        // the original signed post's object ID
    media,       // the files the post uses: hash and size of each
    authority,   // writer { writer_basis, member_basis }, or sponsorship { sponsorship }
    after,       // its author's last record in this thread, if any: a withdrawal, or a placement that wasn't confirmed
}

receipt {
    placement,     // the placement's ID
    member_basis,  // why the witness was a recognized member then
}
```

**A placement** is signed by the post's author. Its content is the post itself: an original post, not a reply and not a reshare. A node that takes a placement with its post checks that the ID is the post's, that one identity signed both, and that `media` lists the post's files. Distribution reads the files from `media`, as it reads them from a fixture note today, so nothing in how files are fetched changes. The thread's ID is ADR 0045's: one thread per post and community (decision 31), whatever placements of that post come and go.

**Authority** is named, as a sponsorship names its own (ADR 0048 §5.5). A Writer, Moderator or Founder names why they are one and why they were a recognized member at the placement's date. Anyone else names a sponsorship: it must count by what it names, be for this post and author, and be dated at most 14 days before the placement.

**A receipt says what one member's node saw.** That node held the placement and its post, found the placement's authority standing by its own records, and its clock gave the receipt's date. It doesn't say what the true time was, or that nobody anywhere had withdrawn anything. A recognized member's node signs one by itself, the first time it takes a placement, when all of this is true by its own clock:

- the placement is dated at most 24 hours back and at most 10 minutes ahead;
- its post is here and checks;
- the author, or the sponsor, could still do it now, as this node's records show: a Writer with standing, or a sponsor who could still sponsor and whose sponsorship this node holds no withdrawal of;
- this node has read a peer's list to its end, in the last hour (provisional), in each scope authority is read from: administration, moderation, membership, and content, where sponsorships and their withdrawals are. A node that's catching up, out of date or unanswered signs nothing;
- the witness is neither the author nor the sponsor, the node holds fewer than two receipts for the placement already, and it signs for one of the people it serves, never for two.

**A placement counts** when two receipts are held for it, by different members whose basis shows them recognized at their receipt's date, neither of them its author or sponsor, each dated from 10 minutes before the placement's date to 24 hours after it. Then it counts on every node and for good. This is the rule ADR 0048 left to stage 6:

- Alice sponsors Kim's post and withdraws. Kim places it. Bob's node saw the placement first and signs. Jimmy's saw the withdrawal first and doesn't. Whether the thread stands is whether two members' nodes saw the placement first, and every node reaches the same answer from the same receipts. Neither Kim's date nor Alice's decides it.
- Alice resigned as Writer last month and now signs a sponsorship dated two months back. Her basis covers that date. No honest witness signs: by its own records she can't sponsor now.
- Everything a sponsor or author does after the receipts (withdrawing, leaving, resigning, lapsing, and discipline from stage 10) stops later placements and never this one.

**A witness with old news.** Inside the hour above, a witness can still lack a withdrawal that exists. That isn't an error to detect. It's the race in the first example, and it's why one receipt is never enough.

**Receipts that come late.** Whether a receipt counts is read from signed dates alone. When it reaches a node changes when that node learns the answer, never the answer.

**Meanwhile.** A node that took a placement within 24 hours of its date, and found its authority good by its own records, shows and serves it at once: otherwise no witness could see it. If two receipts haven't come 72 hours after its date, the node stops showing and serving it until they do. A node that meets a placement later goes by the receipts alone.

**Too few witnesses.** A placement with fewer than two receipts never counts. Its author's node tells its owner "not yet confirmed", and after 24 hours without two receipts may sign a new placement of the same post, naming the first in `after`, at most once a day. It's the same thread. If late receipts then confirm the first as well, nothing changes: the post is shown either way.

**The existing minimum of four founding members is enough, and stage 6 adds no minimum of its own.** With four, a founder's own placement has three possible witnesses, and a sponsored one two or three. A community that has shrunk to fewer than three recognized members can't confirm a placement: a [stated limit](#stated-limits), and stage 12's lifecycle to handle.

**Receipts are kept with their placement.** A node keeps at most four for one placement, the lowest IDs, with the vouchers each names. They're ordinary records, as the placement is. *Amended 2026-12-26:* one for each witness, and those the node has checked before those it can't check yet ([as built](#corrected-on-review-receipts-a-node-cant-check-yet)).

**When it's signed** (added 2026-12-26). The author's node signs a placement once some node has read its list of the community's posts to the end in the last 24 hours, with that moment's date. Until then it holds what its owner asked for, unsigned ([as built](#decided-when-a-placement-is-signed)).

### 6.2 Replies

One new kind, in the discussion scope.

```text
reply {
    thread,       // the thread's ID
    parent,       // the reply it answers; absent when it answers the post itself
    declaration,  // its author's participation declaration
    basis,        // absent, or as a voucher's issuer basis: founding, or the author's counted vouchers
    text,         // BLAKE3(salt ‖ text)
    profile,      // true if its author lets their profile go with it here; absent otherwise (added 2027-01-01)
}
```

**Decision 35, as the maintainer amended it on 2026-12-16.** A new subscriber takes part at once, through reactions and emoji-only replies at any depth: the standard emoji and their combinations, not a short list of buttons. Text replies open by themselves once the subscriber has enough verified working relationships, without Reader membership, a moderator's approval, a waiting period or a number of posts. What they write earns no technical standing (6.0i).

**How that's built from what exists.** The only public, checkable statement of verified work is the voucher: a member's node signs one when Kim's node has served it something it needed, on three days in thirty (ADR 0048 §5.2). A recognized member has two, from different issuers. So the one level below membership that the records can already show is **one valid voucher**, and that's what opens text ([choice 1](#choices-decided); the number is provisional). A reply says what its author had by naming it, as a voucher names its issuer's basis and a sponsorship its sponsor's:

| The reply's basis shows, at its signed date | It may carry | A day's limit | Its part of the room |
| --- | --- | --- | --- |
| Nothing: no basis | Emoji | 10 | Newcomers' |
| One valid voucher for its author | Text | 10 | Newcomers' |
| A recognized member: two issuers, or founding standing | Text | 100 | Members' |

- **It's the existing check.** `basis_check` reads the named vouchers at the reply's date and is asked for one issuer or two. A named voucher that isn't here yet leaves the reply waiting, not refused. A basis that fails with everything known is refused.
- **It isn't a standing.** Nothing is derived or stored about Kim, no roster lists her, and it gives her no right but this one. It's a fact about each reply, read from the reply.
- **It's automatic.** Kim's node names her vouchers when she has them. Until then the app says text opens when a member's node has vouched for hers.
- **What opens text lasts with the voucher.** A voucher is valid for 30 days and renewed while the work goes on. If Kim's node stops serving, her new replies go back to emoji.

**A reply is judged at its own signed date, and stays judged.** `basis_check` reads each voucher a reply names at the reply's date, not at today's. So a voucher's expiry, and its author lapsing, leaving or losing standing later, change nothing for a reply signed while the voucher was valid. The vouchers a reply names are kept with it past their 30 days (6.0a), and a node keeps the verdict it reached. The check has three answers, and the third is not the second:

- **It holds:** the reply is taken, for good.
- **It fails with everything known:** the reply is refused.
- **Proof is missing:** the reply is unknown on that node. It isn't shown there, isn't refused, isn't bad data, and costs nobody standing. It's passed in that peer's list (6.0f) and taken when the proof comes.

**Emoji only, checked by a fixed table.** `osp-proto` holds a table of characters: Unicode's pictographs (78 ranges in its Emoji 15.1 data, which include the places Unicode has reserved for future emoji and no letter or digit), skin tones, flag letters, the two joining characters that build compound emoji, and ordinary spacing, which is the space and the line break. A reply with no basis is taken only when every character of its text is in the table and at least one of them is something to see, not spacing or a joiner. Fifteen sequences that need other characters are allowed only whole: the twelve keycaps (a digit, `#` or `*` in a box) and the three flags Unicode builds from tag characters (England, Scotland and Wales). So compound emoji pass as they're typed: families, professions, skin tones, flags.

Checked with a script against Unicode's own test list for Emoji 15.1: all 5,034 entries pass and the longest is 35 bytes, while letters, digits, other kinds of space and loose tag characters don't pass. There's no list of approved emoji and no new dependency. Every node must use the same table, so it changes only with the protocol. No substantial technical hurdle was found. The check stays this size: it bounds what a newcomer can send, and doesn't judge what a row of symbols means ([stated limits](#stated-limits)).

**A reaction is an emoji reply.** The app shows a single emoji that nothing answers as a reaction on what it answers. That's how it's drawn, not another record: there's no separate emoji protocol. Taking a reaction back is deleting that reply. Ordinary likes ([ADR 0038](0038-likes-and-activity.md)) are unchanged: a like still goes only to the post's author's node, is never published, and is no part of a community's discussion.

**Who may reply** is anyone who subscribed: the reply names its author's declaration, which must be by the same identity, in the same community, and dated at or before the reply. Members name theirs too.

**Declarations open as evidence only.** A node serves Kim's declaration by its ID to a node asking for it, when it holds a reply of hers that names it. It never lists declarations, so there is no list of a community's subscribers to read, only the authors of replies, who are public by replying (decision 35). A declaration is kept while a reply naming it is, and goes with the last. Other people's withdrawals of their declarations stay closed: leaving doesn't undo what someone said (Doc 25).

**The checks,** in the one checking path: the signature; the kind's fields and size; the evidence is here; the basis holds, and the content fits it (emoji with none); the parent is here, in the same thread and community, and not dated after the reply; the thread has a placement that counts or is shown meanwhile, whether or not it was withdrawn or deleted since; the thread wasn't closed to a reply of this date (6.3); the limits of 6.0e; room. A reply whose evidence or parent isn't here yet waits in the pending table, as records do now. One that fails a check is refused. One stopped by a limit or by room is only not held. A node dates a reply no earlier than the reply it answers.

**Whether the author's profile may go with it** (added 2027-01-01, decided by the maintainer). `profile` is true only if the author was told what a profile holds and agreed, for this community. A reply without it means no, and a node never fills it in by itself. It's read from the newest live reply of theirs that a node holds ([ADR 0047's amendment](0047-community-subscriptions-and-hosting.md#amendment-2027-01-01-a-profile-goes-with-a-reply-only-if-its-author-said-so)). Nothing else about a reply depends on it: not whether it's taken, nor its room, nor its order.

**Order.** Replies to the same parent are shown oldest first by signed date, then by ID (Doc 42). The app's ranking, if any, is local.

### 6.3 Deletion, withdrawal and closing

**The conversation survives all of these.** A reply to the post names the thread, not a placement, so what happens to placements never moves or loses a reply. Replies stay, and new ones are taken, under a deleted post and under a withdrawn one (decisions 38 and 40), unless the thread is closed.

- **Kim deletes her reply:** 6.0g. Her text goes; the record stays and shows "[Deleted]"; what answered it stays under it.
- **Alice deletes her post:** 6.0g. Every node that learns of it stops showing and serving the post and lets go of the placement's holds on its files. Files another placement or a follower relationship still holds are untouched, as now. The top of the thread shows "Original post deleted by author", and the discussion goes on. Nothing brings the post back: once a placement of it is deleted, no placement in that thread shows it (decision 40).
- **Alice withdraws a placement** with `placement_withdrawal { placement }`: this community only, and the same effect there, shown as "Original post withdrawn". She puts it back with a new placement naming the withdrawal in `after`: the same thread, fresh authority, fresh receipts (decision 40). Her placements and withdrawals in a thread are a chain, read as ADR 0048 reads leaving and rejoining: each link checked against the one it names, and a fork settled by the lowest ID. The post is shown when the chain ends in a placement, and that placement, or one before it back to the last withdrawal, counts. A chain holds at most 16 links (provisional); past that it stays as it is.
- **A moderator closes a thread** with `thread_closure { thread, after }` and reopens it with `thread_reopening { closure }`, in the moderation scope, which opens for these two kinds. `after` names the reopening a later closure follows. In stage 6 a moderator is a founder, as in stage 5; stage 10 brings the full rules, and hiding and removing.

**A closed thread takes the replies dated before the closure, and no others.** The closure's own signed date is the cut. A reply dated before it is in, on every node, whenever it arrives: what was said before the closure survives a slow delivery (decision 39). A reply dated at or after it is out, on every node: a node that took one before it heard of the closure lets it go when the closure comes. After a reopening, replies dated from the reopening on are in again.

**The history of closing and reopening is read from the records alone,** the way ADR 0048 reads leaving and rejoining. The reader exists (`chain` in `osp-proto/src/standing.rs`) and is made to serve a thread's links, by any moderator, as it serves one identity's.

- A closure that names nothing starts the chain. Each link after it names the one before, is of the other kind, and is dated later.
- Where two links name the same one, or two closures name nothing, the lowest ID counts. The other counts for nothing, and so does whatever names it.
- **A reply is out when the last link dated at or before it is a closure.** That's the whole rule. It reads the reply's signed date and the links' signed dates, and nothing else.
- A reply under one that's out isn't held either, as no reply is held without its parent (6.0c).

So nodes that hold the same records hold the same thread, whatever order the records came in and whenever each arrived. A node reads the chain again when a link arrives. What it holds that's now out, it lets go. When a link lets in replies that were out, it lists the community's discussion again from its horizon, so those it passed by are offered again.

*Amended 2026-12-29: after a reopening it lists each peer's discussion again only from the reopening's date, less what a clock may run ahead ([below](#amendment-after-a-reopening-a-node-asks-for-what-the-reopening-lets-in-2026-12-29)). Built on 2026-12-30.*

The first draft cut by when a node had held the closure for 72 hours, which made nodes disagree for good by when the closure reached them. The cost of the new rule is that the cut trusts signed dates, which can be set back: see [stated limits](#stated-limits). It's accepted as the first implementation ([choice 4](#choices-decided)), and acting on deliberate abuse is stage 10's.

### 6.4 Reading

- **Joining.** Jo's node reads administration, moderation and membership as now, then every placement, then replies since its horizon. He sees the community's threads and the last month of talk without listing its history.
- **Opening an older thread** brings it a page at a time: the node asks a peer for `thread`, then `get`, takes the first 100 records if there's room, and asks for the next page as Jo reads on. It asks through the viewing endpoint, as it does for a file the owner opens (ADR 0047), not from the endpoint its automatic work uses. Moderators' and founders' nodes are where the whole of an old thread is likeliest to be.
- **Visitors** read through the private viewing endpoint (ADR 0024, decision 37). It answers `ids`, `get`, `path` and `thread` for the content and discussion scopes of the communities the node carries, and nothing else. It takes nothing in. What a visitor's node reads goes to its private cache, not to a community store, and is never served on.
- **No pushes.** A reply spreads by pulls, 3 minutes a hop. If the measured delay is too long, pushing one's own new reply to partners is the next step, as its own decision.

### 6.5 The measured run

Report: [`docs/testing/p12-threads.md`](../testing/p12-threads.md), which holds the validation plan the maintainer accepted with amendments on 2026-12-27, and [the results of the formal round](../testing/p12-threads.md#the-round-on-build-ed0217c-all-eleven-worlds-2027-01-01-and-02). Its marks were written after exploratory worlds had sized the provisional numbers here, and before the formal run, as [Doc 25 G](../25-p12-5-thread-admission-and-nested-replies.md#p125g--simulation-and-validation) asks. The tiers are the usual ones: node tests, small worlds of 20 to 50, scaling worlds of 100 to 250, and one formal run. The simulator and the tests keep the fixture note, and read files from it until placements exist. Each aim above gets at least one part:

| Aim | Part |
| --- | --- |
| 1 | Newcomers react and reply with the author's and every moderator's node off; a newcomer's text is taken from the day one member's node vouches for hers, and not before |
| 2 | Replies delivered out of order, twice, and across restarts; a closure that reaches nodes at different times; a closure, a reopening and a second closure in every order; every node derives the same tree |
| 3 | Deletes that arrive late, first, and from a peer that's out of date; a post's own delete carried in by a newcomer's node with its author's off; a deleted, a withdrawn and a returned root keep their replies |
| 4 | One identity flooding; a thousand free identities flooding; chains thousands deep and replies thousands wide; what honest members' discussion and files lose (the aim is: nothing); free identities serving each other's replies earn no day's work |
| 5 | A small budget in a busy community: the horizon moves, nothing is shown as behind; a newcomer's time to read the last 30 days; an older thread fetched in pages |
| 6 | A placement and a withdrawal racing; a backdated sponsorship; a witness with old news; receipts that come days late; too few witnesses; two colluding witnesses, recorded as the stated limit it is |
| 7 | The stage 4.6 distribution marks and ADR 0028's reply tests, unchanged |
| 8 | A visitor's reads leave no public identity on any node's records |

Measured alongside: bytes a new reply and a reaction cost each node, how long a reply takes to reach 95% of subscribers, the pending table under missing parents, essential bytes before and after (the aim is: the same), and how many days a newcomer's node takes to earn its first voucher, in a busy community and in a quiet one where members' nodes lack little. A first figure is carried in from stage 4.6 (the maintainer, 2026-12-17). In its last run at 1,000 subscribers, a busy community over 6 days, 13 of the 997 subscribers besides the founding members held a valid voucher at the end ([the report](../testing/p12-hosting.md#4-valid-vouchers)). Who may get a voucher doesn't change.

### 6.6 The app

Its requirements get their own document with 6.6, as Doc 44 did for 4.7: [Doc 46](../46-p12-6-6-app-requirements.md), accepted by the maintainer on 2027-01-01. From this record it needs: the facts of 6.0h in the node's answers, "not yet confirmed" for a placement's author, the three placeholders, fetching a thread's earlier replies a page at a time, reactions drawn from emoji replies, and, for a newcomer, that text opens when a member's node has vouched for theirs.

**For a visitor (carried from 6.4, the maintainer, 2026-12-27):** a clear explanation, where he reads, of what is and isn't verified. That he's reading the community as one node holds it, and which. What his node checked: who signed each post and reply, that the words are theirs, and who the founding members are. What it didn't: whether an author is a member, whether a placement was confirmed, whether the thread is closed. What "standing not checked" on a reply means, and that subscribing is how he gets the checked view. And when his node's room for visits is used up, that it read no further and how to make room.

**Decided for 6.6** (the maintainer, 2027-01-01, after the external review of Doc 46):

- **The New view waits for stage 9.** Until communities can be found, it would repeat Joined.
- **A replier's profile is passed on only with their explicit yes** ([6.2](#62-replies)).
- **A post in a community is also on its author's profile,** as built, and the composer says so.
- **A sponsor is asked privately,** and only an open request places a post by itself ([ADR 0048, 5.5](0048-community-standing-and-sponsorship.md#55-sponsorship)).
- **Replies aren't queued** while the home node can't be reached. The phone keeps a draft.
- **Founders get *Close* and *Reopen* in the app now,** ahead of stage 10's tools.
- **The project's hide list covers posts and replies in communities** ([ADR 0042, 6](0042-content-rules-reports-and-the-project-hide-list.md#6-the-projects-hide-list)).

### Rights

Added to ADR 0045's table.

| Kind | Scope | Evidence | Context | Who may write | Who may read from a node |
| --- | --- | --- | --- | --- | --- |
| `placement` | content | the founding record; to count, two receipts; to be shown before that, its authority's records | the record in `after` | the post's author, with authority | anyone |
| `receipt` | content | the founding record; its `member_basis` | its placement | a recognized member, not the author or sponsor | anyone |
| `placement_withdrawal` | content | the founding record | its placement | the placement's author | anyone |
| `reply` | discussion | the founding record; its declaration; the vouchers its basis names | its parent | anyone with a declaration: emoji; with one valid voucher or more: text | anyone |
| `participation` | membership | the founding record | none | the subscriber | by ID, as evidence of a held reply; never listed |
| `thread_closure`, `thread_reopening` | moderation | the founding record; the moderator's office; the link it names | none | a moderator | anyone |

`delete` is allowed for a reply, by its author; for a placement, by its author, or by anyone with the post's own signed delete as proof. It's refused for a receipt, a placement withdrawal, a closure and a reopening.

## What stage 6 keeps, and what bounds it

Everything stage 6 adds to a node's store, in one place.

| What | Counted as | What bounds it | When it goes |
| --- | --- | --- | --- |
| **Essential records** | | **None added** | |
| A placement, its post, its chain of withdrawals and returns | Ordinary record | One thread a post and community; 16 links; only a Writer or a sponsored author writes one | As ordinary records go today; by age from stage 12 |
| Its receipts, and the vouchers they name | Ordinary, with the placement | 4 receipts, 8 vouchers each | With the placement |
| Its authority: a sponsorship, its author's bases | As today | Needed until the placement is confirmed, or 72 hours | By stage 5's own rules |
| A closure or reopening | Ordinary, with its thread | Only a moderator writes one | With the thread's placement |
| A delete of a placement, its author's own or carried | Ordinary, with its placement | One kept a placement | With the placement, leaving a tombstone |
| A reply and its text | Discussion | The limits of 6.0e; the parts of 6.0d | Tips first |
| A declaration, and the vouchers a reply names, past their expiry too | Discussion, counted once | One declaration an author; 8 vouchers a reply, shared by every reply that names them | With the last reply here that names them |
| A reply's delete | Discussion, with its record | One a reply | With the record, leaving a tombstone |
| A tombstone | Discussion | A tenth of discussion's room | Oldest first |

A voucher is about 1.7 KB as stored (measured in ADR 0047's part 8), and receipts will be about the same. So a thread's placement, two to four receipts and their vouchers are some 5 to 20 KB of ordinary records, an estimate and not a measurement, with the vouchers shared between every placement the same members witnessed that month. Ordinary records already grow until stage 12 trims them by age (ADR 0047); a node they outgrow says it's out of date and needs more room, and is never paused for them.

## What changes in the code that exists

Every change to sync, to what's let in, and to storage that stage 6 needs from code already on main. Each is its own change with node tests, made after stage 4.6 is accepted and the cleanup and the tag-index correction are merged.

| # | Change | Where | Why |
| --- | --- | --- | --- |
| 1 | Links from stage 6's kinds make nothing essential; what such a record names is kept with it; trimming expired vouchers passes over one a held reply or receipt names, which is then not essential | `ESSENTIAL`; `community_deps`; `trim_voucher_chain` | 6.0a |
| 2 | `participation` is essential only when it's the owner's own; a delete of a reply or a placement isn't essential | `ESSENTIAL`, `REMAINS` | 6.0a, 6.0g |
| 3 | Removals make no new epoch; letting discussion go doesn't reset the node's own cursors | `next_epoch`'s seven callers; `reset_cursors` | 6.0f |
| 4 | The budget asks each domain what it can let go; standing's voucher upkeep moves behind the same questions | `community_budget.rs`, `db/community_budget.rs`, standing's trimming | 6.0d; Doc 43's review |
| 5 | `ids` takes `since` and lists author and date as hints; `get` carries content; `path` and `thread`, under the limits requests have now | `osp/community/0`; `community_ids` | 6.0e, 6.0f |
| 6 | The cursor passes records not taken for a limit, the horizon, or evidence that didn't come, without marking behind; a delete is fetched with its record, and one from anyone but the founder or a member that comes first waits for it | `Pull::run`, `fetch_lacking`, `cursor_after`; `eligible` | 6.0f, 6.0g |
| 7 | A structure record that was deleted is still served, without its content | `SERVABLE` | 6.0b |
| 8 | Declarations are served by ID as evidence | `OWN_ONLY`, `SERVABLE` | 6.2 |
| 9 | Limits on intake by author and day; the parts of discussion's room; the split with files; opened files' half counted after discussion | the checking path; the budget | 6.0d, 6.0e |
| 10 | Tombstones for discussion: when each was made and in which part; bounded by room, with no end date | `community_tombstones` | 6.0g |
| 11 | The moderation scope opens for two kinds; the viewing endpoint answers community reads | `SERVABLE`; the viewing endpoint | 6.3, 6.4 |
| 12 | A newcomer's reply or its delete, a declaration and a carried delete credit no day's work | where a served record is credited: `note_work`'s callers in `community.rs` | 6.0i |
| 13 | A basis can be asked for one issuer as well as two, and may name one voucher | `basis_check`, `check_basis` in `osp-proto/src/standing.rs` | 6.2 |
| 14 | `delete` gains `proof`; any node may carry the post's own signed delete of a placement, and it counts as its author's; the first delete of a placement is kept | `CommunityDelete`; `eligible`, `update_views` in `db/community.rs` | 6.0g |
| 15 | The table of emoji characters and its check | new, in `osp-proto` | 6.2 |
| 16 | The chain reader serves a thread's closures and reopenings as well as an identity's leaving and rejoining | `chain`, `follows` in `osp-proto/src/standing.rs` | 6.3 |

**What doesn't change:** how files are found, fetched, announced, held and let go among themselves; who is asked for a file and in what order; partners, referrals and introductions; how vouchers are earned, issued, checked and kept; follower sync; ordinary replies and likes. The fixture note stays for the tests and the simulator.

## Order of building

1. **Before 6.1,** each its own PR: change 3 (epochs) with its tests; change 1 (links); change 4 (the budget's questions, with the Doc 43 review); changes 5 to 7 (sync), which nothing uses until 6.2.
2. **6.1** placements and receipts, with change 11's content half and `placed` beside `Sponsored`.
3. **6.2** replies, with changes 2, 8, 9, 10, 12, 13 and 15 **in the same PR as the kind itself.** Declarations never open without the limits, replies are never taken without both, and no reply is ever taken while carrying one could earn standing.
4. **6.3** with changes 14 and 16, then **6.4,** then exploratory worlds, the marks, **6.5,** and **6.6.**

## Tests

- **6.0a:** a chain of replies is never essential; letting it go takes it tip first; a community full of them isn't paused; essential bytes are the same with and without a busy discussion; a sponsorship's vouchers are no longer kept for a confirmed placement; an expired voucher that a held reply names survives the trimming of expired vouchers and isn't essential.
- **6.0b:** a reply's text that doesn't match its commitment is refused; a deleted reply's record and delete, with no text, give a newcomer the same tree; no text or salt is left in the database after a delete.
- **6.0c:** a reply isn't held without its parent; a thread shrinks from its tips; the horizon moves forward under pressure and back when room is given; the owner's own replies never go; a founder's node lists from the start.
- **6.0d:** discussion stops taking copies' room at half and uses more when files don't want it; a wanted file takes discussion's room down to half; a reply never takes the room of an opened file inside its half; a member's reply never gives way to a newcomer's; a member's answer brings the newcomers' replies above it into the members' part; a reply keeps its part when its author's standing changes; one flooding newcomer loses its own replies first.
- **6.0e:** the 101st and the 11th reply of a day aren't held and aren't refused as bad data; a reply dated ahead isn't taken; a reply over a limit costs its sender nothing.
- **6.0f, epochs** (the maintainer's list): Bob removes a record and takes it back, and Kim's cursor finds it with no new epoch; a delete reaches a node whose cursor passed its record; the same across Bob's and Kim's restarts; with Bob's budget under pressure, removing all day; Kim catches up after room is given; Bob carrying three communities and removing in one.
- **6.0f, the rest:** `since` lists nothing older; a flood is passed by without one `get`; a path of 250 comes in three pages, and each record is stored with its parent already there; a pull reads no more than 10 pages of path for one community and peer; a peer whose list gives a false author or date hides nothing from a node with one honest peer, and is noted for bad data when the record comes; a reply whose evidence no peer has doesn't stop the list; none of this marks a community behind.
- **6.0g:** each case of a delete before its record; Kim the newcomer's delete offered first; a tombstone still refuses the text after 60 days; tombstones past their room go oldest first; Jo's node passes a delete by in Bob's list and later takes the record from a peer that hasn't heard of the delete, and a list's entry alone keeps no record's content out ([recorded for change 10](#for-change-10-a-delete-passed-by-and-its-record-from-another-peer)); a newcomer's node carries Alice's signed delete, signed with a key of its own, and every node drops the post; a second carried delete of the same placement is passed by; one whose proof another identity signed is refused; one offered before its placement waits and is taken with it.
- **6.0i:** a newcomer's reply served to a node that lacked it credits nobody, nor does its delete, a declaration, a carried delete, or a newcomer's reply that a member's answer brought into the members' part; a member's reply does.
- **6.1:** a placement counts with two receipts and not with one, or with two from one member, or with the author's or sponsor's; the race with a withdrawal comes out the same on every node; a backdated sponsorship gets no honest receipt; a node that's catching up signs nothing; a receipt that arrives a week late counts; a placement not confirmed in 72 hours stops being shown, and its author's second placement is the same thread.
- **6.2 and 6.3:** an emoji reply with a letter in it is refused; every emoji in Unicode's test list is taken, with spaces and line breaks between them; spacing alone isn't, and tag characters outside the three flags aren't; a reply signed while its voucher was valid is taken after the voucher has expired; one whose voucher can't be proved here is unknown, not refused, and is taken when the proof comes; a closure, a reopening and a second closure give the same thread in every order of arrival; of two closures made at once the lowest ID counts; replies passed by while a thread was closed are taken after the reopening; a text reply with no voucher is refused, with one is taken, and waits while its voucher isn't here; a reply across threads is refused; a reply dated after a closure is let go by a node that took it first, and one dated before is taken a week later; a deleted, a withdrawn and a returned root keep their replies; a placement put back is the same thread.
- **Regression:** ADR 0028's replies, follower sync and the distribution node tests pass unchanged.

## Choices decided

The first draft's nine choices were answered by the review of that draft. Content beside the record, the whole path kept, the horizon, the split and the newcomers' part, and two witnesses stood; closing, tombstones and how a post's delete arrives were sent back and revised. The six choices the revision left were decided by the maintainer on 2026-12-16.

1. **Text opens at one valid voucher.** Accepted. The existing voucher and `basis_check` are reused, and no standing class is added. How long a newcomer's node takes to earn its first voucher is measured, in quiet communities above all (6.5).
2. **A reaction is an ordinary emoji reply.** Accepted. Ordinary likes stay as they are.
3. **Emoji are checked by a fixed table of characters, within 128 bytes (provisional).** Accepted, with ordinary spacing and common compound emoji let through. That symbols can spell a short word is accepted as a limit of talking in symbols. The check isn't to grow into a project of its own.
4. **A closure cuts by signed date.** Accepted as the first implementation, with its limit recorded: dates can be set back. The history of closing and reopening is read from the same records on every node (6.3). Deliberate abuse is stage 10's.
5. **A post's own signed delete is carried by any node that has it.** The maintainer's preference, over the draft's members only: the carrier exercises no authority to delete. Members only was allowed as a temporary limit if it made the early-delete safeguards much simpler. Read against the code it doesn't (6.0g), so the limit isn't taken.
6. **A moderator's or founder's node starts with no horizon,** within its owner's budget and the same split with files. Accepted.

Decided with them:

- **Newcomers' replies and declarations are no qualifying work** (6.0i). Activity made up for the purpose must not make a working relationship.
- **Tombstones are bounded by room and never end by date,** for development. That deleted text can come back once its tombstone is let go stays a stated limit, to be closed with history retention before a public release.
- **A reply's evidence stays good after its voucher expires,** where enough proof is still there. Missing proof is unknown, not invalid (6.2).
- **Work stays bounded on the whole node and in each community,** fetching older history and long paths included, with no second design for ancestry (6.0c, 6.0e).

**Settled while finalizing, by the developer, and not reviewed one by one.** Each follows from a decision above; each is small.

- A carrier signs a carried delete with a key made for it, since signing as its owner would publish that she subscribes (6.0g).
- A node keeps the first delete of a placement it takes. The draft kept the lowest ID, which, with anyone able to carry, would have let someone make every node swap records by making IDs to order (6.0g).
- `path` is a list read until a record the node holds, and its 10 pages are for a community and peer in a pull, not for each reply (6.0f).
- An emoji reply must hold something to see. The draft asked for a pictograph, which would have refused a reply of one flag or one keycap (6.2).
- A voucher that a held reply or receipt names is passed over when expired vouchers are trimmed, and is then not essential (6.0a).
- Whether carrying a reply is work is read from the reply's own basis, and a carried delete never is (6.0i).
- When a reopening lets replies in, a node lists the community's discussion again (6.3; since the amendment of 2026-12-29, only from the reopening's date).

One thing offered and not taken up: with receipts, a sponsorship withdrawal can't matter more than 15 days after its sponsorship's date, since no honest witness signs for a placement later than that. It could stop being essential then, which would end the growth ADR 0048 states as a limit of its own. It's worth a look after 5.6 has measured that limit, not before.

## As built

What is built of this record, in the [order of building](#order-of-building), with what was found on the way. The sections above stay as accepted; where the code differs, it's said here.

**Accepted by the maintainer on 2026-12-25:** changes 3, 1 and 4 as built, with the new place a voucher gets when it's found valid (change 3) and the evidence kept beyond 60 days (change 1); and changes 5 to 7 with [the correction for a delete of a record held as context](#a-delete-of-a-record-held-as-context), which amends 6.0f. The readings listed under changes 5 to 7 are accepted provisionally.

### Change 3: removals make no new epoch (2026-12-25)

None of the seven places picks a new epoch now. The node's epoch changes only if its community tables are rebuilt. A node's own cursors for a community still start over when it removes that community's records, as before. The second half of change 3, that letting discussion go on purpose doesn't reset them, has nothing to act on until discussion exists: it comes with the part of the budget that lets discussion go.

**Found while checking the reading against the code: one record could become listable behind a peer's cursor.** 6.0f's argument holds for removals. It rests on a rule the code didn't keep everywhere: whatever a node starts to serve gets a place after every cursor. A membership voucher is stored at once and served only when its walk finds it valid, and it kept the place it was stored at. If Kim's node read Bob's list past that place meanwhile, Bob's node never offered her the voucher again. Removals don't cause this, but every new epoch hid it, by starting Kim's list over. So the same change gives a voucher a new place when it's found valid, as a delete already gets one when its target comes. Nothing else a node serves changes from unserved to served at an old place: a community that is catching up serves only its founding record, which has the lowest place of its records, and everything it takes in meanwhile is placed after it.

This was read in the code and is held by a test. It wasn't seen to fail in a run.

The tests, in `osp-node`:

| The maintainer's case | Test |
| --- | --- |
| Bob removes a record and takes it back, and Kim's cursor finds it with no new epoch | `a_record_bob_removed_and_took_back_reaches_kim_with_no_new_epoch` |
| A delete reaches a node whose cursor passed its record | `a_delete_reaches_kim_after_her_cursor_passed_its_record` |
| The same across Bob's and Kim's restarts | `removing_and_taking_back_across_restarts_of_bob_and_kim` |
| Bob's budget under pressure, removing all day | `bob_removing_all_day_costs_kim_one_line_for_each_new_record` |
| Kim catches up after room is given | `kim_catches_up_after_room_is_given_and_jo_finds_what_she_took_in` |
| Bob carrying three communities and removing in one | `removing_in_one_of_three_communities_lists_nothing_in_any` |

They're in `tests/community_no_new_epoch.rs`, on the simulated network with real nodes. Each counts the lines Kim's pulls read from Bob's list, so a list begun again from the start would fail it, whatever the cause. The voucher's new place is held by `a_voucher_found_valid_is_listed_after_the_cursors_that_passed_it` (`db/community_walk.rs`). The tests of removal that were there (`tests/community_budget.rs`, `db/community.rs`) now check that the epoch stays: for ordinary records, a pause for room, former subscriptions' remains and trimmed vouchers.

**A limit this leaves as it was.** A delete travels the way its target did (ADR 0045): a node that removed a record for room and is then offered that record's delete can't place it, and doesn't serve it. A peer that pulls only from that node, and still holds the record, doesn't learn of the delete from it. That was so before this change and is so after it. For discussion, 6.0g answers it: a delete is fetched with its record, and a node that let the record go keeps a tombstone.

### Change 1: links that make nothing essential (2026-12-25)

A record can now name another in two ways, and the node keeps them apart.

- **It depends on it** (`community_deps`, as before). What a held record depends on is essential. Every kind that exists has only these links, and nothing about them changes.
- **It's kept with it** (`community_kept_with`, new). What a held record is kept with stays while that record does, and is never essential for it. These are the links of stage 6's kinds. `ESSENTIAL` doesn't read the table, so no number of them adds an essential byte.

`CommunityRecord::kept_with` in `osp-proto` says what a record is kept with, beside `dependencies`. It's empty for every kind there is today, and the store writes a row for each ID it gives. So nothing in a node writes such a link until placements (6.1) and replies (6.2) fill the function in for their kinds. Until then the tests write the rows themselves, on fixture notes that stand in for replies.

**Letting go from the tip.** When room is wanted from a community's ordinary records, a record that a held one is kept with is passed over, and goes once the one that names it has gone. Of a chain of replies, each kept with its parent, the last goes first, whatever their dates.

**A voucher a held record is kept with, once standing lets it go.** Standing lets a voucher go in two places: 60 days after its date, if no voucher's basis names it, and before that when the community's essential records don't fit and its expired vouchers are trimmed, oldest first. In both, a voucher that a held record is kept with now stays, marked as handed over (`community_walk.handed_over`). From then:

- it isn't essential, whatever its walk found and even if another voucher's basis names it, since standing would have removed it all the same;
- its verdict stays, so a record signed while it was valid is still checked by it;
- the node is a partial history carrier from its date, exactly as if it had gone;
- it goes when no held record is kept with it any more: as the next ordinary record if room is still wanted, and otherwise at the next sweep.

**An addition to the accepted text: the 60 days.** 6.0a names only the trimming for room. The same is needed at 60 days, and is built. Without it a reply would either lose the voucher it names after 60 days, or keep a valid voucher past them as an essential record, and then "the essential records after stage 6 are the essential records before it" wouldn't hold. With it, a voucher leaves the essential records on the day it would have without stage 6.

The byte totals a node keeps for each community are kept by triggers that say in SQL what `ESSENTIAL` says, so the migration that adds the table and the mark makes those triggers again. `the_kept_totals_are_the_sums_after_any_changes_in_any_order` compares the totals with the rows after each of 4,000 random changes to 5 databases, the mark and the new links among them.

| 6.0a's test | Held now by |
| --- | --- |
| A chain of replies is never essential; letting it go takes it tip first | `records_kept_with_one_another_are_never_essential_and_go_from_the_tip` (`db/community.rs`), on notes |
| Essential bytes are the same with and without a busy discussion | the same test: the bytes before and after the links are made |
| An expired voucher that a held reply names survives the trimming and isn't essential | `the_trimming_passes_over_a_voucher_a_held_record_is_kept_with` (`db/community_walk.rs`) |
| The same at 60 days (added) | `a_voucher_past_its_60_days_stays_for_the_record_kept_with_it_and_goes_after_it` |
| A community full of them isn't paused | not yet: it needs replies taken in through the node's budget, and comes with 6.2 |
| A sponsorship's vouchers are no longer kept for a confirmed placement | not yet: it's the placement's own rule, and comes with 6.1 |

**Left for the kinds, on purpose:**

- What a record waits for when it arrives. A reply's evidence waits in the pending table, and its parent must be here (6.0a). `kept_with` only says what's kept once the record is stored.
- Serving a record only together with what it's kept with (6.0f; change 5's `get`).
- **Letting in the voucher a waiting reply names.** A node takes in a voucher older than 60 days only if a held record depends on it or a walk waits for it, and none dated at or before the date it's a partial history carrier from. A reply that names such a voucher can't be checked on that node until this is settled, and 6.2 must settle it: the reply stays unknown there, as 6.2 already has it for evidence that can't be had, or the voucher is let in as handed over from the start.
- Discussion's own room and its order of letting go (6.0c, 6.0d; change 9). Until then a record kept with others is an ordinary record of its community. The removal of ordinary records finds the tips by reading the community's ordinary records again for every 256 it removes, which is one read for each record of a chain. That's fine for the records a node holds today, which have no such links, and it isn't how a chain of 10,000 replies should be let go: discussion answers "what would you let go next" itself.

### Change 4: the budget asks, each part answers (2026-12-25)

Doc 43's review is done and written up there: [The budget asks, each part answers](../43-p12-community-distribution-as-built.md#the-budget-asks-each-part-answers-reviewed-2026-12-25). It lists each place where the budget and standing met, what was found, and what became of it.

**What's built.** One interface, `GivesRoom` (`db/community_budget.rs`), for a part of a community's records that gives room back. The budget decides that room is wanted and how much, and asks; the part picks what goes. Two parts answer today:

- `OrdinaryRecords`: the community's ordinary records, in the order they've always gone.
- `ExpiredVouchers` (`db/community_walk.rs`): standing's expired vouchers, oldest first, with the handing over of change 1.

The round's fit and a checked record that needs room both go through it (`Db::ask_for_room`, and the part's `give` inside the record's own transaction). The rule that standing's vouchers go only if they free all of what's over, and that the community is paused otherwise, was inside standing's removal. It's the budget's now, said in the asking. What a node does is unchanged, and the tests that were there hold it; `standing_and_the_ordinary_records_answer_before_anything_goes` holds the questions themselves.

**Three readings made in the review, each open to correction:**

- **Only letting go for room is behind the questions.** Standing's other removals stay standing's own: a voucher its walk refused, one that lost its period to a lower ID, and one that no voucher names 60 days after its date. They aren't for room, and making the budget decide when they happen would change ADR 0048.
- **The first question is the kept totals, not a call to each part.** 6.0d has a part say how many bytes it holds, and in which part. For records, the store already keeps that for every community as its records change, and a round may not add records up to learn it again ([ADR 0052](0052-rounds-dont-read-history.md)). So a part is asked the second and third questions, and the totals answer the first. Discussion will have parts of its own (members', newcomers', opened threads; 6.0d) and keeps its totals the same way when it's built.
- **"What would you let go next" is answered in bytes.** The budget needs it to decide between asking a part and pausing a community. Nothing yet needs to know which records.

**The second half of change 3** needs nothing more until discussion exists: whether a node's own cursors start again when a part lets go is that part's to say. The ordinary records do, standing doesn't, and discussion won't.

### Changes 5 to 7: sync for discussion (2026-12-25)

The protocol, the store and the pull have what 6.0f and 6.0g ask of them. **Nothing uses any of it yet:** no kind of record sits in the new scope before replies (6.2), so between nodes built from this the protocol carries what it carried before.

**A stand-in for the reply.** The tests need a record that sits under another in a thread, and replies don't exist. So the `community-fixtures` feature gains a kind, `fixture_remark`: a structure record with a thread, a parent, up to 8 records it names as evidence, and no text. Anyone may write one. It's in the tests' builds only, like the fixture note. `CommunityRecord::place` says where a record sits and `kept_with` (change 1) names a remark's parent and evidence; stage 6.2 fills both in for the reply and the tests move to it.

**What's added to `osp/community/0`,** each part optional, so a node that doesn't know it reads what it read before:

| Part | As built |
| --- | --- |
| Scope `discussion` | Sixth in the order of a pull: after content, before discovery |
| `ids` with `since_ms` | Read for discussion only. The peer lists records dated after it, deletes of such records, and deletes that are themselves dated after it ([below](#a-delete-of-a-record-held-as-context)). Other scopes are listed as before |
| Hints | Each entry of a discussion list, a path or a thread gives `author` and `published_ms`, and a delete's entry gives `target`, the record it deletes. Entries of the other scopes don't |
| `get` with `beside` | A list beside the records, one entry for each record that comes with something. Today that's one thing: a deleted structure record's delete by its author. The text (6.2) and the post (6.1) will be further fields of the same entry |
| `path { community, record }` | The records from `record`'s parent up to its thread's top, nearest first, 100 a page; the asker gives the last one it was listed to read on. Found a step a record by each record's own place (`community_places`), so nothing is stored about ancestry |
| `thread { community, thread, after }` | One thread's records in the order the peer stored them, 100 a page, whatever their date |

**A deleted structure record is still served** (change 7), by ID and in lists, when its own author's delete is here. A `get` sends that delete beside it. The asking node runs the delete through the checking path first and the record after it, so the record is never shown there. Every other kind is served only while live, as before.

**What the cursor passes** (change 6). A node's cursor for a peer moves past a listed record it didn't fetch in four cases, and none of them marks the community behind:

- **Outside the horizon:** a discussion entry dated at or before the date this node keeps discussion from. Never a delete.
- **No room:** a discussion entry while the community has no room for another ordinary record. In the other scopes that still marks the community behind, as before; for discussion there's nothing to catch up on (6.0c).
- **A delete of a record it doesn't hold:** a discussion delete whose entry names a record this node neither holds nor is fetching ([below](#a-delete-of-a-record-held-as-context)).
- **Waited out:** a record that waited its 20 minutes in the pending table for something that peer didn't bring. This holds for discussion records and for deletes, in any scope. It's remembered for that peer and that record for an hour (`community_passed`), which is long enough for the cursor to move, and nothing is kept about the record itself: another peer's list offers it afresh.

**A delete from anyone but the founder or a member that comes before its record waits for it,** in the pending table, in place of being refused for good. When the record comes the delete is checked against its author: taken if it's theirs, refused if not. A founder's or member's early delete is kept at once, as before.

**The path.** When a listed record of discussion waits for the record it's under, the node reads the path above it, a page at a time, until it meets a record it holds or the path's end. Then it fetches the ones it lacks from that end down, so each is stored with its parent already there. A pull reads at most 10 pages of path for a community and peer, whatever number of records they're for. A path longer than that isn't fetched in part: the record waits and is tried again next round.

**Hints are held against the record when it comes.** An entry that gives any one of the three, an author, a date or the record a delete deletes, is checked: leaving the others out escapes nothing. The kind and the author must be the record's, and a delete must delete the record its entry named. The date may be earlier than the one the record signs, never later: a node dates a record it stores no later than its arrival, so an honest peer can list an earlier date. A record that doesn't match isn't taken from that peer, the answer it came in credits nothing, and the pull counts it (`Pulled::false_hints`). The cursor moves past it as past any record refused, and another peer's list offers it.

**The tests.** A remark stands in for a reply in each.

| 6.0f's and 6.0g's test | Held by |
| --- | --- |
| `since` lists nothing older | `since_lists_nothing_older` (`db/community.rs`) |
| A delete reaches a node that holds its record as context older than its horizon, and a delete of a record it doesn't hold costs it a line (added) | `a_delete_reaches_a_node_that_holds_its_record_as_context` (`tests/community_discussion_sync.rs`); `a_delete_is_as_listed_only_if_it_deletes_what_its_entry_named` (`community.rs`) |
| A flood is passed by without one `get` | `a_flood_is_passed_by_without_one_get` (`tests/community_discussion_sync.rs`): 300 old remarks, a peer that ignores `since` |
| A path of 250 comes in three pages, each record stored with its parent already there | `a_path_of_250_comes_in_three_pages_each_record_under_its_parent`, and at the store `a_path_of_250_comes_in_three_pages_and_a_thread_in_stored_order` |
| A pull reads no more than 10 pages of path | `a_pull_reads_no_more_than_10_pages_of_path` |
| A false author or date is noted for bad data when the record comes | `a_false_author_in_a_list_is_bad_data_when_the_record_comes`, `a_later_date_in_a_list_is_bad_data_when_the_record_comes` |
| A false record named for a delete is bad data, with no author or date beside it (added) | `a_false_record_named_for_a_delete_is_bad_data_with_nothing_else_said`; `an_entry_with_any_one_hint_is_checked` (`community.rs`) |
| A false date hides nothing from a node with one honest peer | `a_false_date_hides_nothing_from_a_node_with_one_honest_peer` (`tests/community_discussion_two_peers.rs`) |
| A reply whose evidence no peer has doesn't stop the list | `a_remark_whose_evidence_never_comes_is_passed_after_its_20_minutes` (`tests/community_discussion_waits.rs`), and at the store `what_waited_out_is_passed_in_its_senders_list_alone` |
| None of this marks a community behind | each of the above checks it |
| Kim the newcomer's delete offered first | `a_newcomers_delete_that_comes_first_waits_and_its_record_is_never_shown` (`db/community.rs`) |
| Each case of a delete before its record | `a_delete_that_comes_first_wins_but_only_its_authors`, amended: a stranger's early delete now waits |
| A deleted record comes with its delete and never shows (6.0b, the record half) | in the test of the path of 250: the 101st was taken back |
| A peer built before this change (added) | `a_peer_built_before_stage_6_is_pulled_as_it_was` |

**Readings made while building,** accepted provisionally by the maintainer on 2026-12-25:

- **The horizon is a place in memory that only tests set.** 6.0c's rule for where a node's horizon lies, 30 days and forward under pressure, belongs to discussion's room (change 9, with 6.2). Until then a node has none and asks for discussion in full, which is nothing.
- **The day's limits aren't here.** 6.0f lets a hint pass a record by "over a limit" as well. The limits are counted from replies a node holds (6.0e; change 9), so the check joins where the horizon's is when they exist.
- **Evidence that doesn't come passes discussion records and deletes only.** Any other kind that waits out its 20 minutes is fetched again, as before: the kinds that exist wait for records every honest peer holds, and passing them would only hide a slow peer's gap.
- **An hour for what was waited out.** 6.0f doesn't say how long a peer's list passes such a record. An hour is three times the wait, and after it that peer's list offers the record again if its cursor hasn't moved.
- **An early date in a list isn't bad data,** for the reason given above. It can only make a node pass a record by in that one peer's list, which leaving the record out does as well.
- **A peer that has never answered for discussion ends the pull there without a failure.** A node built before this can't read the request and ends the connection. Without this, every pull from such a peer would count as failed after it had served everything it has, and the peer would be set aside for an hour each time. Once a peer has answered for discussion, an error there is a failure like any other. **A consequence, to resolve before the discovery scope gains records:** discovery comes after discussion in a pull, so it isn't read from such a peer. No kind sits in discovery today. It's recorded in [Doc 43](../43-p12-community-distribution-as-built.md#discovery-isnt-read-from-a-node-built-before-discussion-2026-12-25-to-resolve-before-the-discovery-scope-gains-records).
- **Between its delete and itself, a newcomer's deleted record is live for a moment.** The delete waits for the record, the record is stored, and the delete is woken in the next step of the same receipt, not the same database transaction. A structure record carries no content, so there's nothing to show in between. When replies bring text (6.2) the text must not be attached in that gap; the place to hold that is the test of 6.0b.
- **`thread` sorts one thread's records for each page.** It reads the thread's places and each record by its key, so the work is the thread's size, not the community's. A thread of 10,000 replies read to its end in 100 pages sorts 10,000 rows 100 times. If the measured run (6.5) shows that it matters, the place gets its record's order as a column.

#### A delete of a record held as context

**Found by a test the maintainer asked for on 2026-12-25, and corrected. The maintainer accepted the correction the same day, with the amendment it makes to [6.0f](#60f-sync-for-discussion)'s second item.**

**The case.** Jo's node keeps the last 30 days. Jimmy's reply of today sits under Kim's of 40 days ago, so Jo's node fetched Kim's too, as context. Then Kim deletes hers. Jo's node must hear of it in an ordinary pull, without anyone opening the thread.

**What 6.0f said, and what it left out.** A peer asked with a horizon listed "only replies dated after it, and deletes of such replies". Kim's reply is older than the horizon, so her delete of it was never listed, and Jo's node went on showing it. The test showed it before the correction: after Kim's delete, Jo's pull was listed nothing, and the delete didn't come (CI run 51848199729, commit e50a755).

**The correction, in three parts.**

1. **A peer also lists the deletes that are themselves dated after the horizon,** whatever the date of the record they delete. Kim signs her delete today, so it's listed.
2. **A delete's entry names the record it deletes** (`target`, one more hint).
3. **A node takes a listed delete of discussion only for a record it holds, waits for, or is fetching from the same page.** Any other it passes by without fetching.

**Why the third part.** Without it the first would bring old history in. A delete that comes before its record waits for it, and the node asks its peer for that record, and then for the records above it. Every delete of an old reply would pull that reply's ancestry onto a node that never wanted it.

**The bound.** A node is listed one line for each delete signed since its horizon in the discussion its peer holds, once for each peer. It fetches only those of records it holds. Nothing dated before the horizon is listed that wasn't before, and no record is fetched that wasn't before.

**What keeps the delete's guarantee for a record fetched later.** A node that passed a delete by, and later fetches the record (a path, or an opened thread), gets the delete beside it (6.0g; change 7).

**What it leaves.**

- **A delete its author dates before the horizon,** of a record older than the horizon, isn't listed. An honest node signs a delete with the time it's made. An author who backdates one fails only to delete their own record on some nodes.
- **A node keeps nothing of a delete it passed by.** 6.0g has a node keep a tombstone for a record it "never wanted". That's change 10, with 6.2, and [the case below](#for-change-10-a-delete-passed-by-and-its-record-from-another-peer) is recorded for it.
- **A false `target` is bad data when the delete comes,** like a false author. Naming a record the node doesn't hold only makes it pass the delete by in that peer's list.

**The record an entry names is checked when nothing else is said** (corrected 2026-12-25, found by the maintainer reading the code). What a list said of a record was held against it only when the entry gave an author or a date. So a peer could list a delete of a record Jo's node doesn't hold as the delete of one it does, leave the author and date out, and have it taken unchecked: Jo's node then asked for the record it really deletes, which is what the third part exists to prevent. An entry that names a record is now checked like any other. The test showed it before the correction: the delete was taken, nothing was noted as bad data, and the remark it really deletes was fetched and stored (CI run 51855103117, commit ba41d69).

#### For change 10: a delete passed by, and its record from another peer

**Recorded on 2026-12-25 for stage 6.2's tombstones, before any of it was built.** Stage 6.2 builds it, and what this section leaves open is decided there: [Decided 1](#decided-1-a-delete-of-a-reply-the-node-doesnt-hold).

**The case.** Kim takes back a reply of 40 days ago. Jo's node doesn't hold it, so it passes the delete by in Bob's list, and Bob's list doesn't offer that delete again. Later Jo's node takes the reply from Alice's node, as the context of a new reply or because Jo opens the thread. Alice's node hasn't heard of the delete, so nothing comes beside the reply. Jo's node now shows text its author took back. It stops when the delete reaches it another way: Alice's node hears of it and lists it, or Jo's node fetches the thread from Bob's.

**What 6.0g answers it with** is the tombstone a node keeps for a record it never wanted. That is change 10.

**The rule it must keep** (the maintainer, 2026-12-25): **an unsigned hint alone must never keep legitimate content out.** A list's entry isn't signed, and a peer can write any entry. A tombstone made from an entry alone would let one peer hide any record from Jo's node by listing a delete that doesn't exist. So:

- What a node remembers from an entry it passed by may make it ask for the signed delete. It may do nothing more.
- Only a delete the node has fetched and checked, its signature and that its signer is the record's author or its proof holds (6.0g), keeps a record's content out.
- A tombstone for a record the node doesn't hold is under the identity that signed the delete. If the record that comes later is another identity's, that tombstone doesn't apply to it.

**Left for change 10 to decide:** whether a node fetches such a delete when it's listed, or remembers the entry and fetches the delete when the record comes; and how either stays inside the tenth of discussion's room that tombstones have. An earlier version of this section said the entry gives a node what a tombstone needs. That was wrong, for the reason above.

**Tests it owes:** the case above, with the text never shown on Jo's node; and a peer that lists a delete that doesn't exist for a record, which Jo's node shows when it comes.

**Not built here, and where it comes:** `get` carrying text or a post, and serving a record only with what it's kept with (6.1, 6.2); the day's limits and the horizon's rule (change 9); tombstones for discussion (change 10); the proof in a delete and carried deletes (change 14); that a delete of a reply isn't essential (change 2); the viewing endpoint answering `thread` for a reader (change 11, 6.4).

### 6.1: placements and receipts (2026-12-26)

**Accepted for the prototype** (the maintainer, 2026-12-26; #633), after two reviews that day. Accepted: the three departures and the readings below, [when a placement is signed](#decided-when-a-placement-is-signed) as built, the [correction for receipts a node can't check yet](#corrected-on-review-receipts-a-node-cant-check-yet) and the limit it leaves, for the prototype. The second review's one finding, that a request could be taken back and signed all the same ("Signed or taken back, never both", [below](#decided-when-a-placement-is-signed)), was reproduced and corrected. Placements stay out of the app until 6.3 builds their deletion.

**What a node does now.** Alice, a Writer, places a post of hers (`osp community place`). Her node signs a `placement` that names the post, lists its files, and names why she may start a thread. It signs once some node has read its list of the community's posts in the last 24 hours; until then it holds what she asked for, unsigned, and tells her why. Kim's node pulls it, with the post beside it, checks both, and shows the thread. In the same round it signs Kim's `receipt`. When two members' receipts are held, the placement counts on that node for good. `osp community placements` tells Alice where hers stands: confirmed, not confirmed yet and shown meanwhile, or neither.

**Where it is.** The two kinds and every rule read from the records alone: `osp-proto/src/placement.rs`. What a node keeps and decides: `osp-node/src/db/community_placements.rs`, and the one checking path in `db/community.rs`. The owner's side and the round's work: `osp-node/src/community_placements.rs`. The requests `CommunityPlace` (answered with `Placed`, beside `Sponsored`, or with `PlacementWaits`), `CommunityPlaceCancel` and `CommunityPlacements`.

#### Three departures from 6.1 as written

Accepted on review (2026-12-26).

1. **A sponsored placement names its sponsor as well as the sponsorship:** `sponsorship { sponsorship, sponsor }`. 6.1 names the sponsorship alone, and says a receipt by the sponsor never counts. Jo's node, which joins a year later, goes by the receipts alone. If the sponsorship is gone by then, it couldn't tell that one of the two receipts is the sponsor's, and would count a placement that a node holding the sponsorship doesn't. With the sponsor named in the placement, every node reads the same answer from the placement and its receipts. A node that holds the sponsorship takes the placement on its authority only if the name is right. A placement that names someone else as sponsor is never good by authority, so no honest witness signs for it.
2. **A node keeps one receipt for each witness, within the four:** the lowest ID of that witness's, then the four lowest. 6.1 says the four lowest IDs. As written, one member could sign four receipts for a placement, fill the four places on every node, and keep the second witness's receipt out for good, so the placement would never count. Amended on review: within the four, receipts the node has checked come before those it can't check yet ([below](#corrected-on-review-receipts-a-node-cant-check-yet)).
3. **A placement or a receipt can't be deleted yet.** The rights table allows an author's delete of a placement; the delete, its proof and the carried delete are change 14, which the order of building puts in 6.3. So until 6.3 nothing takes a placed post out of a community: when Alice deletes the post from her profile, the copy beside the placement stays on every node that took it. **Placements shouldn't be offered to people before 6.3's delete is built.** A receipt's delete stays refused, as the rights table says.

#### Readings, where 6.1 left the how to the code

- **"Goes by the receipts alone."** A placement a node gets more than 24 hours after its date, or whose authority it can't find good, isn't stored and isn't refused. It waits in the pending table, its receipts wait there for it, and it's stored once two of them count. If they don't come in 20 minutes it's dropped, and passed in that peer's list from then on, like a reply nobody can check (6.0f), so it never holds up the list. So a node stores nothing for a placement that no two members' standing is behind, and a flood of them costs it places in the pending table for 20 minutes, as any record whose evidence never comes does.
- **Never refused for its authority.** A node that finds the authority bad still takes the placement if two receipts count. That's what makes the race with a withdrawal come out the same everywhere.
- **Kept beside the records, what only this node knows:** that it took a placement in its first day and found its authority good (`shown`), and that two receipts counted (`confirmed`). The second is never undone. These can't be read from the records again, so they aren't views.
- **The post is counted with its placement.** Its bytes are added to the placement's, in the room the gate gives and in the node's totals, and it comes and goes with the placement.
- **Files are wanted only while a placement is shown or confirmed.** At 72 hours unconfirmed, the node lets them go with the showing.
- **Confirmed while it isn't shown, a placement gets a new place in the node's list** (change 3's rule), so a peer whose cursor passed it while it wasn't served finds it.
- **A receipt is served once the node has found that it counts,** whether or not its placement is shown, so a receipt that comes late still travels. A node passes on only what it has checked, as with vouchers.
- **A witness signs in the round, not at the moment the placement arrives.** 6.1 says "the first time it takes a placement". But a witness must have read a peer's lists to their end in each of four scopes, and the placement arrives in the middle of reading the fourth. The node signs after the round's pulls for that community, for each placement of the last 24 hours it holds that still needs one.
- **A basis whose vouchers aren't walked yet:** the receipt is kept, and counts for nothing and isn't served until they're found valid. Then the round counts it and gives it a new place in the node's list. One found not to count is removed.
- **Placing again is the owner's act.** 6.1 says the author's node "may sign a new placement" after 24 hours. The node doesn't do it by itself: Alice asks again, the node refuses in the first 24 hours and once a placement of the post is confirmed, and the new one names the last in `after`. Left to the node, an unconfirmed post would use a link of its thread's chain every day, towards 6.3's 16.
- **The earlier placement is taken with the later one, and served with it.** The second is kept with the first (the rights table's context), so a node that takes the second needs the first. A node that never saw the first can't prove it. It takes it anyway when a later placement that it does take names it: held, not shown, counted for nothing. And a node serves the first, though it stopped showing it, while it holds a placement that names it. This is "served only together with what it's kept with", for placements.
- **Change 11's content half needed no new code on the serving side.** A node already answers `ids` and `get` for any asker, and every pull already comes from a viewing endpoint. What 6.1 adds is that `get` sends the post beside the placement, which a node test shows for an asker the node has never seen. A visitor's private cache, and `thread`, are 6.4's.

#### Corrected on review: receipts a node can't check yet

**The finding.** A node keeps a receipt whose basis names vouchers it hasn't walked yet, so that it counts once they are. Such a receipt was treated as a receipt in two places where only a checked one should be: the count that tells a witness a placement already has its two (`placements_to_witness`), and the choice of which four to keep (`keeping`), which went by ID alone.

**Anyone can make one.** Mallory, nobody in Gardeners, signs two vouchers for herself with keys of her own, each naming vouchers that don't exist. A node stores them, and their walk waits for good. So her receipt naming them is neither counted nor refused. Honest nodes never pass such a receipt on, since a node serves only what it has checked. She has to hand hers to each node herself, as a peer it pulls from.

**Reproduced in the store, before the code was changed:**

- **Two suppressed witnessing.** With two of hers held for Bob's fresh placement, Kim's node found nothing to witness. On every node she reached no member would have signed, and the placement would have stopped being shown at 72 hours.
- **Four displaced checked receipts.** Kim's node held the placement, confirmed by Kim's and Jo's receipts. Four of hers with lower IDs took all four places, and both checked receipts were removed. The node still called the placement confirmed, with nothing left to prove it. A node that subscribed two weeks later couldn't take the placement from it. On a node hers reached first, Kim's and Jo's receipts were turned away and the placement never counted.

**Corrected, narrowly.** Four are kept, and one a witness, as before. Among them **those the node has checked come first, then the lowest IDs**. A receipt it can't check never takes a checked one's place, and gives its own up to one. And when a witness asks whether a placement has its two, it counts only receipts that count.

**What's left: a limit, accepted for the prototype** (the second review, 2026-12-26). Among receipts a node can't check *yet*, the lowest IDs still hold the places. A member's receipt is in that state on a node that got her vouchers in the same round, until that round's walk. If four of Mallory's are there already, that receipt is turned away, and that peer's list doesn't offer it to the node again. **Nothing promises the node another chance at it.** It gets one only if some other peer it pulls from holds the receipt and lists it; then it comes checked, and takes one of Mallory's places. A node with one peer, or whose other peers never took that receipt, goes without it. If it needed that receipt to make two, the placement isn't confirmed there, and stops being shown at 72 hours, though it counts elsewhere. Mallory has to reach each such node herself, before the receipt does. Closing this would mean holding the peer's list back for the receipt, and a peer could use that to stall a node's reading of its list.

#### What isn't built

- Deleting or withdrawing a placement, a thread's chain and its 16 links (6.3). A node doesn't yet check that another author's placements of one post are a day apart; only the author's own node holds to that.
- Anything of replies (6.2): no reply names a thread yet.
- The app (6.6). The node's answers are there for it.

#### Decided: when a placement is signed

**Decided on review (2026-12-26), and built:** the author's node holds a placement unsigned until some other node has read its list of the community's posts to the end in the last 24 hours. Then it signs, with that moment's date.

**The question** ([Doc 43](../43-p12-community-distribution-as-built.md#a-first-post-could-wait-a-day-where-nothing-was-published-yet-2026-12-25-corrected-2026-12-26)): a receipt must be dated within 24 hours of the placement. If no member's node pulls from the author's in that time, the placement can never count, whatever happens later. Investigated on 2026-12-26, read from the code and the node tests, with no simulation.

| Case | Signed at once, as 6.1 was written | As built |
| --- | --- | --- |
| A founder places the first post in a community with no other node yet | No witness exists. The 24 hours run out. She places it again, a day at a time, until two members' nodes are there. | She asks once. It waits, and is signed in her node's round after the first other node has read her list. |
| Kim subscribes and places at once (with a sponsorship) | Her node introduced itself in its first round (corrected 2026-12-26), so a peer usually pulls within the hour. It works unless she's one of the next case. | Signed as she asks if a node has pulled from hers; otherwise in the round after one does. |
| More than eight join through one node in a day | The four put off in `community_first_day` are heard after 33 to 36 hours. A placement of theirs in the first day gets no receipt in time. | It waits those hours instead of failing in them. |
| A member's node that nobody has on its list of peers | The same: nobody pulls, nobody signs. Under today's rules 110 of 250 subscribers couldn't be heard after eight days ([the run](../testing/p12-hosting.md#todays-rules-at-250-for-eight-days-variant-a-2026-12-25)). | It waits, and the owner is told why. |

**What the code allows.**

- **The window is the signed date's.** `in_time` reads the placement's and the receipt's dates and nothing else, which is what makes every node agree. So the only way to start the window later is to sign later. Nothing can be signed now and "begin" later without a second record.
- **The post can exist first.** It's an ordinary post in Alice's profile, with its own date. A placement's date isn't tied to its post's, and a sponsorship names the post, not a placement. So Alice writes and publishes the post, followers see it, and the placement can be signed any time after, with that moment's date. Making the post discoverable *in the community* before its placement would need a new record kind there. I don't recommend it: it would be a thread that isn't one yet.
- **"A peer took my introduction" is the wrong signal.** An accepted introduction makes the node a lead that the peer may try, up to three times, a day apart. The answers are kept in memory only, and the code says of them: "No answer is read as a sign that anyone pulls from this node". A node with four usable peers stops introducing itself at all.
- **Waiting for witnesses would be circular; waiting to be heard isn't.** "Sign when two members' nodes will witness" can't be known without them seeing it. "Sign when some node has pulled this community's posts from mine" can: it's a fact about the past that the author's node sees itself. It doesn't promise a witness. It only says the placement won't sit unseen.

**As built.**

- **What's kept of a read:** one time for each community (`community_list_served`). It's written when the node answers a request for its list of posts that reaches the list's end, at most every 10 minutes. Nothing of who asked: pulls come from viewing endpoints, which name nobody, and the asker isn't passed to the store. Until now a pull left nothing at all in a node's store, and a node test held it to that (`community_asker_endpoints`: 100 pulls, every table's row count unchanged). That test now allows this one row, and only it. Since stage 6.6 (2027-01-01) a node also keeps how far anyone was given its list of replies (`community_talk_read`: one place in the list for each community, with no time): the app says under a reply of hers that it's waiting until some node was given it.
- **The request** (`community_placing`): the community, the post and when she asked. It's kept across restarts. Asked again, it's the same request, from that moment on. `CommunityPlaceCancel` (`osp community unplace`) takes it back, and unsubscribing forgets it.
- **Checked when she asks,** so she's told at once why not: the post is hers, held, not deleted and an original post; the community is active here; she's a Writer with standing, or holds a sponsorship that stands; no placement of the post is confirmed, or less than 24 hours old.
- **Checked again immediately before signing,** in the call that signs, by the node's records at that moment: all of the above. A deleted post's request is dropped. One that fails otherwise goes on waiting, and `CommunityPlacements` says why: the sponsorship was withdrawn, she's no longer a Writer, the subscription is paused. It's signed if that changes, or she takes it back. Since stage 6.6 (2027-01-01) another sponsorship changes it only if she asked for one, or says again that the post should go there ([ADR 0048](0048-community-standing-and-sponsorship.md#asking-for-a-sponsor-2027-01-01)).
- **When:** as she asks, if a node has read the list in the last 24 hours; otherwise in the node's round after one does. The read itself signs nothing.
- **Signed or taken back, never both** (corrected on the second review). A round read the waiting requests and then signed them, and the owner's cancel comes from another task. A cancel that landed between the two returned success, and the placement was signed all the same: shown by a node test that runs the cancel at that moment. Now asking, signing and taking back each hold one turn (`Core::placing`) from start to end. A cancel that succeeds means the node never signs that request. One that comes while its request is being signed waits for the round, and is told it's too late, as is one that comes after.
- **A new subscription waits, rather than being refused** (a reading). Every member action is refused on a newly subscribed node until it has read a peer's membership list (ADR 0048, "Rejoining"). A node that subscribes where no other node is yet has no peer to read one from: a founder who moves to a second node, or the test worlds, where a community is founded by a key and then subscribed to. A placement asked for there is taken and waits for that as well, since it would wait for a reader anyway. Whether its author may place is checked once the list is read. The node that makes a community itself is settled from the start, and only waits for a reader.

**What it doesn't do.** It doesn't promise a witness: the reader may be a visitor's node, or a member's that's behind. It only says the placement won't sit unseen. It doesn't shorten the 33 to 36 hours of the third case, and nothing in stage 6 should: that's the door's limit, [stage 9's](0047-community-subscriptions-and-hosting.md#decided-a-popular-door-goes-to-stage-9).

**Not chosen:** a longer window (it's the bound on a backdated sponsorship), or counting a receipt by when it was received (nodes would disagree for good).

#### Tests

In the store (`db/community_placements.rs`), each of 6.1's list:

- a placement counts with two members' receipts: not with one, with two of one member's, with its author's, with a stranger's, or with one dated outside the day; and it's taken only with its own post, never a reply;
- a sponsored placement: the sponsor's receipt never counts; a wrong sponsor or a false claim to be a Writer waits and is dropped, never refused;
- the race with a withdrawal: the placement first, the withdrawal first, and both receipts before the placement give the same answer; with one receipt it stands on neither;
- a backdated sponsorship: no receipt on a node that holds the resignation, one on a node that doesn't;
- whose receipt a node would sign, and that its lists must be an hour old at most in all four scopes;
- unconfirmed for 72 hours it stops being shown and served and its file isn't wanted; a receipt a week late counts, and brings all three back;
- a second placement is the same thread; the node refuses one inside 24 hours, one that names another post's placement, and one of a confirmed post;
- a node that meets a placement a week later goes by the receipts, in either order of arrival, and takes an unconfirmed first placement with the second;
- four receipts are kept, the lowest IDs, in either order of arrival;
- two receipts a node can't check don't stand in for witnesses; four with lower IDs don't take a checked receipt's place, on a node that had the checked ones first or last, and a node that joins later still takes the placement from what the first serves (both failed before the correction);
- what a node keeps of its list being read is the community and a time, at most every 10 minutes, and it goes with the subscription, as a waiting request does;
- a receipt counts once its vouchers are walked, and essential bytes are the same with and without the placement and its receipts (6.0a).

On a node (`community_placements.rs`): a node that hasn't read its peers' lists, or is catching up, signs nothing, and signs once when it has; an asker it has never seen is listed the placement and sent it with its post. A founder's placement waits unsigned through her node's rounds, a read 25 hours old, a read of another list and a restart, and is signed in the round after a node reads her list of posts, dated then. Of five that wait, the one taken back and the one whose post was deleted are never signed, the one whose sponsorship was withdrawn waits and says why, and is signed with a later one once she says so, and two are signed under the sponsorships they hold; leaving the community forgets what waits. A request taken back before the round is never signed; a cancel started from another thread as the round is about to sign gets no answer while the round holds its turn, and then is told it's too late (it returned success before the correction, and the test fails without the cancel's turn).

On the simulated network (`tests/community_placements.rs`): Alice places the community's first post before any other node has subscribed, takes it back and asks again, and her node signs it in the round after Kim's and Jimmy's have read her lists; their nodes pull it with the post and each signs by itself, and it's confirmed on all three; a Reader can't place, and nobody places another's post; Jo's node, subscribing eight days later, takes it on the receipts and signs nothing; a post unseen for three days stops being shown, is placed again once a node has read her list again, and both placements reach the others as one thread.

### 6.2: replies (2026-12-27)

**Accepted for the prototype** (the maintainer, 2026-12-27) and merged (#634, `f746612`). The `reply` kind with changes 2, 8, 9, 10, 12, 13 and 15, in one PR as the [order of building](#order-of-building) has it. It brought two decisions to the maintainer: [what a node does with a delete of a reply it doesn't hold](#decided-1-a-delete-of-a-reply-the-node-doesnt-hold), and [what it does with a reply that names a voucher past its 60 days](#decided-2-a-reply-that-names-a-voucher-past-its-60-days). The external review accepted both as recommended and built, and the implementation readings reported with them (the maintainer, 2026-12-27). It made two findings, both [corrected here](#corrected-on-review-2026-12-27).

**What a node does now.** Kim answers Alice's post in Gardeners, or a reply under it (`osp community reply`). Her node signs a `reply`, a record of a few hundred bytes: the thread, what it answers, her declaration, what lets it carry text, and a hash of the text with a fresh salt. The text and the salt travel beside the record. Jo's node pulls it, puts it through the one checking path and keeps both. `osp community thread` reads a thread as the node holds it. `osp community unreply` takes a reply back: an ordinary delete, signed by its author. On every node that hears of it the text and the salt go and the record stays, so whatever was said under it keeps its place.

What a reply may carry is read from the basis it names, at its own signed date: emoji with none, text with one valid voucher, and text in the members' part with what shows a recognized member. Kim doesn't choose that. Her node names what the records it holds show for her, and tells her "your reply can be emoji for now" when they show nothing.

**Where it is.** The kind, the table of emoji and what a basis shows: `osp-proto/src/reply.rs`, `emoji.rs` and `standing.rs` (`basis_shows`). What a node checks and keeps: `osp-node/src/db/community_replies.rs`, in the one checking path of `db/community.rs`. Discussion's room, its two parts, the horizon and tombstones: `db/community_discussion.rs`. The owner's side: `osp-node/src/community_replies.rs`, with the requests `CommunityReply` (answered with `Replied`), `CommunityReplyDelete` and `CommunityThread`. The three commands are in builds with fixtures only, as `place` is: replies aren't offered to people before 6.3 and the app.

#### Decided 1: a delete of a reply the node doesn't hold

[Recorded for change 10](#for-change-10-a-delete-passed-by-and-its-record-from-another-peer) left one thing open: whether a node fetches such a delete when it's listed, or remembers the list's entry and fetches the delete when the record comes.

**Decided (2026-12-27), as recommended and built: it fetches the signed delete when it's listed, and checks it before it keeps a tombstone.** Bob's list names Kim's delete and the reply it deletes. Jo's node doesn't hold that reply. It asks Bob's node for the delete alone: not the reply, nor anything above it. It checks that the delete is of the record the entry named and that its signature holds, and keeps a tombstone: the reply's ID and the identity that signed. The delete itself isn't kept, since there's no record to keep it with. It keeps the tombstone [whether or not something here waits for that reply](#corrected-on-review-2026-12-27).

- **The entry alone makes nothing.** If the delete doesn't come, or isn't of the record the entry named, or its signature fails, nothing is kept, and the last two count as bad data from that peer.
- **A tombstone applies only to a record by the identity that signed the delete.** Jo's node can't check that the signer wrote the reply, because it doesn't hold the reply. So Mallory's delete of Kim's reply makes a tombstone that matches nothing: Kim's reply isn't Mallory's.
- **When the reply comes under a tombstone,** from a peer that hasn't heard, the node keeps the record and never the text. It doesn't serve the record until the signed delete is held with it; then the tombstone goes. Until then a node asking Jo's for that reply gets nothing, as from a node that doesn't hold it.

**Why not remember the entry instead.** It keeps something for every entry a peer writes, before anything is checked, so its bound would be set by what peers list and not by what authors signed. And when the record comes, the node would have to find the delete again: from the peer that listed it, which may be gone, while the text sits there meanwhile, or is held back on an unsigned word, which is the thing the rule forbids. Fetching at once costs one `get` for each listed delete of a record the node doesn't hold, a few hundred bytes, once for each peer's list.

**What it costs and what bounds it.** A tombstone counts 192 bytes. They're kept inside a tenth of discussion's half, the oldest going first. Those signed by someone who isn't a recognized member are kept inside a tenth of that, and that limit stands by itself: they don't use room the members' tombstones leave free. So Mallory, signing deletes with free identities for replies nobody holds, fills a hundredth of discussion's half with tombstones that match nothing, and pushes out only other non-members' tombstones. Both limits are applied once a round, so a pull's tombstones can stand over them until the next round counts. The [stated limit](#stated-limits) stays: a tombstone that went for room no longer keeps its text out.

**Demonstrated** on the simulated network, with real nodes (`community_reply_tombstones.rs`): Mallory's list names a delete for Kim's first reply that is really of her second; Jo's node fetches it, counts bad data, keeps nothing, and later shows the first reply with its text. From Bob's honest list it keeps one tombstone. From Alice's node, which hasn't heard, come both replies with their texts: the second is held without text. When Alice's node has heard, the delete comes and the tombstone goes. With the tombstone check switched off, the same test shows the text that was taken back.

#### Decided 2: a reply that names a voucher past its 60 days

A reply is judged at its own date by the vouchers it names. A node that held those vouchers when the reply came keeps them with the reply past their 30 days ([change 1](#change-1-links-that-make-nothing-essential-2026-12-25)). The question is a node that didn't: Jo's node subscribes on day 70, and takes Jimmy's reply of day 5 as the context of a new one. The voucher it names is past 60 days, where a node no longer takes a voucher in: standing has no use for it, and the vouchers behind it are kept nowhere.

**Decided (2026-12-27), as recommended: the reply stays unknown there, as the ADR already has it** ([stated limits](#stated-limits), the second). It needs no code. The reply waits its 20 minutes, is passed in that peer's list, and isn't refused or counted against anyone. What's under it waits with it.

**Who it touches.** Not ordinary listing: a node lists the last 30 days, and a reply inside them names a voucher under 60 days old, which is taken and walked as today. It touches old replies fetched as context, threads the owner opens (6.4), and a founder's or moderator's node that subscribes late and lists from the start. Replies by founding members and by anyone a node already knew are unaffected.

**The alternative, and why not now.** A node could take such a voucher on the reply's word, as one handed over to it. But a voucher is only as good as its issuer's standing at its date, and that is proved by the issuer's own vouchers, which nobody keeps once the first is handed over. So the node could check the voucher's signature and nothing behind it, except where the issuer stood on founding standing, which lasts 30 to 44 days from the founding. Text would open on a signature from any key. Stage 7.3's roster anchors are what close this honestly: a signed statement of who was a member on a date.

**Demonstrated** in the store (`a_reply_naming_a_voucher_past_its_60_days_is_unknown_where_the_voucher_isnt_held`): the node that held the voucher keeps taking reactions under the old reply; the node that subscribes on day 70 is told the voucher isn't needed, the reply and the reaction under it wait and are passed, not refused, and a reaction on the post itself is taken. That 6.1's receipts follow the same rule is read from the code that decides which vouchers a node wants. It wasn't run.

#### Corrected on review (2026-12-27)

Two findings of the external review. Each was looked at in the code and the tests before anything changed, and each is corrected narrowly. Nothing a node fetches or tells anyone changes. Of what it keeps, the newcomers' tombstones now hold to the limit that was already written, and a tombstone is kept in one case where none was.

**1. Newcomers' tombstones used room the members' left free.** This section said they're kept inside a tenth of the tombstones' room. The code only looked once all tombstones together were past the whole room, and let the newcomers' go first then. Until then they could fill all of it: ten times what was written, with tombstones that match nothing. Its own test said so ("room for 20: nothing goes", with three newcomers' tombstones).

- **Is there a decision that says otherwise?** 6.0d has "unused room is used", and that every bound in it "decides who gives way when room is wanted, and stops nobody from using room that's free". That is written of replies and files. 6.0g, which bounds tombstones, says "newcomers' tombstones inside the newcomers' part", and doesn't say they may go past it. So nothing accepted expressly gives them the free room, and the limit is enforced by itself, as the review asked. It also fits what each is worth: a newcomer's reply in free room is something to read, and a tombstone for a reply nobody holds isn't.
- **Now:** past a tenth of the tombstones' room the oldest of the newcomers' go, whatever else is free. Then, past the whole room, the oldest of any.
- **Shown** in the store (`newcomers_tombstones_keep_to_their_tenth_with_room_free`): three newcomers' tombstones and three members' in room for 20, so for two of newcomers'. The oldest of the newcomers' goes, with 14 places free, and no member's does. The older test's last lines are changed to match.

**2. A delete listed on the same page as a newer reply under what it deletes left no tombstone.** Kim's reply is older than Jo's node's horizon. She takes it back. Bob's node holds her delete, and Alice's answer under her reply. One page of Bob's list names both to Jo's node.

- Jo's node holds neither, so the delete is one "of a record it doesn't hold", set aside for a tombstone.
- It fetches Alice's answer, which now waits for Kim's reply.
- It fetches Kim's signed delete. The store declined the tombstone, because a record waited for the reply it deletes. That test was meant for a delete of that reply already waiting, which the checking path handles. It was true of any record waiting for it, and a reply under it is one.
- With Bob's node reachable nothing shows: Jo's node reads the path above Alice's answer from it in the same pull, and Kim's reply comes with her delete beside it. But if the connection is lost before that, Jo's node reads the path from another peer. The same follows when the pull's ten pages of paths are used up, which is read from the code and wasn't run. From Alice's node, which hasn't heard, Kim's reply came with its text and was shown.

**Reproduced before the code changed** (`community_reply_tombstone_under.rs`, real nodes): on the unchanged code Jo's node showed "Mine all died, honestly", and held no tombstone after the pull from Bob's node. With the correction made and only that one line put back, the same test showed the text again, and the store's test stopped where the tombstone was declined.

- **Now:** the tombstone is declined only when the reply itself is here, stored or waiting. A record that waits for it changes nothing.
- **The same test now shows** one tombstone after the pull that lost its peer; Kim's reply from Alice's node held without its text, with Alice's answer under it; and the tombstone gone once Alice's node has heard and its list brings the delete. Lee's node is its control: the same list from Bob's node with nothing lost ends with the same thread and no tombstone, the delete held with the reply. In the store, `a_tombstone_is_kept_while_a_reply_waits_for_what_it_deletes`.
- **It also covers** a reply that has waited since an earlier pull when the delete is first listed. The store's test has that order. No test with real nodes does.

#### Corrected in the foundations: a voucher handed over kept what was behind it

Found while writing the test above, reproduced before the code changed, and corrected in this PR. Change 1 hands a voucher over to the reply that names it once standing has no use for it: it stops being essential and is kept as an ordinary record. But its rows naming the vouchers behind it stayed, and a record that a kept record depends on is essential. So every voucher behind a handed-over one stayed essential for as long as the reply was held: the growth change 1 exists to prevent. `hand_over` now removes those rows. `a_voucher_handed_over_keeps_nothing_behind_it` failed on the unchanged code.

#### Readings, where 6.2 left the how to the code

- **Unknown is an answer the node reaches the same way every time.** A reply whose named voucher isn't walked yet waits in the pending table. Each round looks at the waiting replies again, so one is taken as soon as the walk has decided, and passed after 20 minutes if it hasn't.
- **A reply to a thread the node doesn't show waits,** as for evidence, and is passed after 20 minutes. A placement that arrives meanwhile lets it in at the next round.
- **A reply with no text beside it, and no delete of it known, is refused** before it can wait: nothing would ever complete it.
- **Deleted replies still count toward their author's day.** A reply and its delete took one of the day's places; otherwise ten a day is as many as someone cares to delete.
- **The owner's node holds her to the limits it enforces on others:** the day's two counts by what it holds ([amended 2026-12-29](#a-days-two-counts-2026-12-29)), dated no earlier than the reply she answers, in a thread the node shows.
- **A list's entry passes a reply by when its author's day is full here,** by the replies the node holds, never by what lists say: a hundred if the author is a recognized member here now or a held reply of that day stood on a member's basis, ten otherwise. A lying entry gets what leaving the reply out would. ([Amended 2026-12-29](#a-days-two-counts-2026-12-29): by the day's two counts.)
- **A reply let in from waiting is nobody's work,** as any record is that had to wait: only a record stored as it comes is credited to the node that served it. That rule is ADR 0048's and isn't changed. So the first reply a node takes from a member, which waits a moment for her declaration, credits nobody, and her next one does. Read from the code and seen in the node test.
- **Declarations.** A peer's declaration is stored only when a waiting reply names it, is served by its ID only while a held reply names it, and goes 20 minutes after it came if none does. The owner's own stays as it was.
- **What isn't essential** (change 2's half for replies): a delete of a reply, by scope. A delete of a placement is 6.3's.
- **Vouchers handed over to a reply are counted with the community's ordinary records,** not with discussion: they're standing's records still, and the ordinary records' question is what removes them, after the reply.
- **Discussion's room is reckoned from what the community may grow to,** its ceiling, as its other records' room is. A community's share in a round is no more than it holds and would fetch.
- **Records come before discussion on arrival too.** A placement, a post or an essential record that doesn't fit takes discussion's room, newcomers' past their tenth first, then the oldest tips. An ordinary record takes only discussion's room for it, never another ordinary record's, as before.
- **Discussion is passed by in a list only when it has no room and none of its own to give:** it holds less than its half and newcomers no more than their tenth. Otherwise it's fetched, and makes its room by 6.0d's rules.
- **Discussion is fetched oldest first by the dates its list gives.** With room short, each reply that comes takes the place of an older one, never a newer.
- **The oldest reply of an author the node holds nothing from is fetched first, with its declaration.** Otherwise a pull's replies by a new author would all wait at once for a declaration that comes after them.
- **What waits is a newcomer's.** A reply left waiting takes room as a newcomer's reply would, whatever basis it names, and so does a declaration that comes for it. Nothing has shown yet whose they are, and a claim mustn't move a member's reply out. Once checked, the reply is stored in that room, in the part its basis put it in.
- **The horizon** is kept in the store: 30 days before the node first lists a community's discussion, none on a founder's node. It moves forward to the newest reply let go for age, not for a newcomer's flood, so a flood can't move it to today. It goes back to where it was when a tenth of the community's room is free again.
- **Threads the owner wrote in go last, and her own replies never.** "Older threads the owner opened take at most half" has nothing to act on until 6.4 opens a thread.
- **A delete needs room only for what it adds** past the text it frees, so taking a reply back is never refused for room.
- **Tombstones for records never held** are in the members' part if the signer is a recognized member on that node now. There's no reply to read a part from.
- **Residue.** After a delete no row holds the text or the salt, which is what the test checks. The database file's freed pages aren't scrubbed. SQLite's `secure_delete` would do it, for every table; it isn't turned on.

#### What the node tests corrected

The store's tests passed with each of these wrong. The first three tests with real nodes on the simulated network found them, and each is corrected in this PR.

- **An owner's reply found no room on an empty node.** Discussion's half was reckoned from the round's share, which was 5,098 bytes for a community holding 5,098.
- **A community full of talk would have been behind.** Records took discussion's room only in the round's fit. A placement arriving at a full node was passed over, and discussion itself was passed by whenever no ordinary record fitted.
- **Context from authors a node hadn't heard waited out its 20 minutes.** A path's records were fetched and what they wait for wasn't: their authors' declarations.
- **Ninety replies by three new authors all waited at once,** in room the node didn't have, for three declarations that then found none. Two readings above answer it: the first reply of a new author comes first, and what waits takes room as a newcomer's.
- **The node's count of the budget left lost bytes** whenever a record took room the budget lacked, by that much each time, until the next round counted again. A busy thread showed it: 4,632 bytes over on a node with 200,000. The same line counts for ordinary and essential records, and did before this stage. That is read from the code; no test ran it for them.

#### What isn't built

- Deleting or withdrawing a placement, the proof in a delete, carried deletes, closing (6.3; changes 14 and 16). A reply's author takes it back; nobody else can yet.
- Opening a thread and its half of discussion's room, `thread` for a reader, a visitor's cache (6.4).
- The app (6.6): what it needs is in the node's answers.
- The measured run (6.5). No simulation was run for this PR.

#### Limits it leaves

- **A reply under a tombstone isn't passed on until its delete comes.** Jo's node took it from a peer that hadn't heard. A node asking Jo's for it, or for a reply under it, doesn't get it from Jo's until some peer's list brings Jo's node the delete. The peer that listed the delete first won't list it again. Rare: it needs a delete of a reply the node never held, then that reply fetched as context from a node that hasn't heard.
- **A node short of room fetches a peer's whole discussion since its horizon once, to keep the newest.** After that the horizon keeps the rest from being asked for again.
- **Waiting replies that never complete take newcomers' room for 20 minutes.** Mallory, as a peer a node pulls from, can fill the newcomers' tenth with replies that name vouchers nobody holds. On a node with no free room that keeps real newcomers' replies, and a first reply from an author it hasn't heard, from waiting there meanwhile. Members' replies it holds lose nothing. It's the same shape as filling the pending table, which has its own limit of 200 a community.
- **A node with no free room hears few new authors in one pull.** Each new author's first reply waits a moment for the declaration, in the newcomers' tenth. Those that don't fit there together are passed by in that peer's list, and come from another peer's or not at all. It matters only where a tenth of discussion's half is a few replies: a community's room under about a megabyte.
- **The wanted-file rule is tested in the store only:** that a file which doesn't fit takes discussion's room down to half. No node test has a file want that room. *2026-12-27:* one does now, and it found that on a node the file never came: [below](#found-by-stage-65s-tests-a-wanted-file-never-got-talks-room-2026-12-27).

#### Tests

In `osp-proto`: what a basis shows and that missing proof is never the lesser answer; what a reply carries by what it stands on; Unicode's whole test list of emoji, and letters, spacing alone, loose keycaps and tag characters refused.

In the store (`db/community_replies.rs`, `db/community_discussion.rs`): a reply taken with its text and its author's declaration; text that doesn't match its hash refused; a reply signed while its voucher was valid taken after it expired; the voucher past 60 days; a deleted reply keeps its record and no row of its text; the 11th and the 101st of a day not held and not bad data, a reply dated ahead not taken; a reply needs its parent, in the same thread, dated no later; carrying a record no member stands behind is no work; a thread shrinks from its tips and the owner's replies never go; discussion takes copies' room to half and never an opened file's place; newcomers' tenth, the flooder losing its own first, a member's answer bringing newcomers' replies up, a reply keeping its part when its author's standing changes; the horizon forward and back; a tombstone only under the identity that signed, still there after 60 days, the newcomers' kept to their tenth with room free, the oldest going first past the whole room; a tombstone kept while a reply waits for what it deletes; a voucher handed over keeps nothing behind it.

With real nodes on the simulated network, everything asked through the app's requests:

| What | Where |
| --- | --- |
| A thread answered by a member in words and a newcomer in emoji reads the same on four nodes; text refused to the newcomer; a reply taken back loses its text everywhere and keeps its place; only its author takes it back; ten a day; a member's reply is work for whoever served it and a newcomer's isn't; an eleventh reply a lying peer lists is passed by without a `get` | `community_replies.rs` |
| A delete of a reply never held: a list's word hides nothing, the signed delete makes a tombstone, the text never shows, the delete replaces the tombstone | `community_reply_tombstones.rs` |
| The same delete listed on one page with a newer reply under what it deletes, and the connection lost before the path is read: the tombstone is kept, and the reply from a peer that hasn't heard is held without its text | `community_reply_tombstone_under.rs` |
| Ninety long replies on a node with room for a third: the newest kept inside the budget, nothing paused or behind, the horizon forward, nothing asked again, the owner's reply finds room, a new placement takes discussion's room, the essential records the same with and without the talk, and the whole thread back when room is given | `community_reply_room.rs` |

### 6.3: deletion, withdrawal and closing (2026-12-27)

**Accepted for the prototype** (the maintainer, 2026-12-27; #635), after an external review. The kinds `placement_withdrawal`, `thread_closure` and `thread_reopening`, with changes 14 and 16, change 2's half for placements, change 11's half for the moderation scope, and change 12's line for a carried delete. Four decisions were [brought to the maintainer](#decisions-brought-to-the-maintainer) and all four are accepted, with two notes: the limit on what a node remembers of a deletion stays assigned to stage 12.2, before any public release, and who may close is looked at again when a founder can be replaced. The review made two findings. The first was reproduced and is [corrected here](#corrected-on-review-a-fresh-placement-without-its-post). The second, about two closures made against each other, is recorded under [limits](#limits-63-leaves) for the governance and moderation stages and wasn't investigated (the maintainer). No simulation was run.

**What a node does now.**

- **Alice takes her post out of Gardeners** (`osp community withdraw`). Her node signs a `placement_withdrawal` that names her last placement of it. Every node that hears stops keeping the post beside that placement and stops wanting its files. The placement, its receipts, the thread and every reply stay, and new replies are taken.
- **She puts it back** by placing it again. The new placement names the withdrawal, comes with the post beside it, and needs two receipts of its own. It's the same thread, with the same replies under it.
- **She deletes the post,** from her profile as always (ADR 0019). Her own node drops it from every community at once, and in its next round signs a community delete of each placement. A node that follows Alice and holds her signed delete does the same for her: it drops the post at once and writes a delete of the placement that carries hers as its `proof`, signed with a key made for that one record. Every node that takes either one marks the post deleted in that thread for good. The placement and the thread stay, and the discussion goes on.
- **Alice, a founder, closes a thread** (`osp community close`) and reopens it (`reopen`). Every node keeps the replies dated before the closure and from the reopening on, and no others.

`osp community placements` says where a post stands on a node: shown, not shown yet, withdrawn or deleted, and whether its thread is closed now.

**Where it is.** The kinds and every rule read from the records alone: `osp-proto/src/placement.rs` (withdrawals, the proof, the chain of an author's placements and withdrawals) and `osp-proto/src/closing.rs`. The chain reader both use, and ADR 0048's leaving and rejoining with them: `chain_of` in `osp-proto/src/standing.rs` (change 16). What a node keeps and decides: `osp-node/src/db/community_threads.rs`, in the one checking path of `db/community.rs`. The owner's side and the round's work: `osp-node/src/community_placements.rs`. The requests `CommunityWithdraw`, `CommunityThreadClose` and `CommunityThreadReopen`, and `post` and `closed` in the answer to `CommunityPlacements`. The three commands are in builds with fixtures only, as `place` and `reply` are.

#### What the maintainer asked to be looked at

The assignment (2026-12-27) named five things and one requirement. Each rule below is read from the records a node holds, never from the order they came in.

| Asked | What a node does | Shown by |
| --- | --- | --- |
| A placement withdrawn | The post and its files' holds go; the placement, receipts, thread and replies stay; no witness signs for it. A node that joins later is sent the placement without a post, with the withdrawal beside it | `a_post_taken_out_leaves_its_thread_and_is_put_back_by_a_new_placement`; `community_post_withdrawn.rs` |
| The original post deleted | Every placement of it by its author in that thread is marked, at once and for good, whichever of them the delete names. The post goes; the records stay and are still served, with the delete beside the placement | `a_deleted_post_is_never_put_back_by_a_later_placement`; `the_posts_own_delete_takes_the_post_out_of_its_communities_at_once` |
| The same post placed again | After a withdrawal: the post is back, beside the new placement only. After a delete: the new placement is stored, marked, without the post, whether it comes with the post, with receipts, or from the author's own node. The author's node refuses to sign one | the same two tests; `community_post_deleted.rs` |
| Discussion history kept | A reply names its thread, never a placement. Nothing in 6.3 touches a reply except a closure. Replies stay, and new ones are taken, under a withdrawn, a deleted and a returned post | every test above; `community_post_withdrawn.rs` holds the same thread on four nodes at the end |
| Different orders of arrival | The chain is read again from all held links whenever one comes. Seven records (a placement, its two receipts, a withdrawal, a second placement, its two receipts), then the same with a carried delete, reach a late node in 24 orders each: the same thread every time. Three closing links and four replies in 12 orders: the same replies | `nodes_given_the_same_records_in_any_order_hold_the_same_thread`; `closures_and_replies_in_any_order_leave_the_same_replies`; in `osp-proto`, every order of four thread links and of three closing links |
| A late node never restores a post it has checked was deleted | See next | `a_node_that_joins_late_never_restores_a_post_it_checked_was_deleted`; `community_post_deleted.rs` |

**What "checked" means, and what holds from then on.** A node has checked a deletion when it holds a signed delete and the placement it's about: the author's own community delete, a carried one whose proof is the author's signed delete of that post, or the author's ordinary delete of the post. From that moment:

- **While it holds any placement of the post by that author,** the mark is on it. Nothing takes the mark off, and a placement stored later in that thread by that author is stored marked.
- **When it can't take the placement yet,** it keeps a tombstone for the thread under that author at once. This is the late node's case: Jo's node is offered the placement without its post and the delete beside it, a week after the fact, and can't confirm the placement until its receipts come. Both wait 20 minutes and go. Without the tombstone, a peer that hasn't heard could bring the placement with its post and receipts the next day, and Jo's node would show a post it had already checked was deleted. The store test does exactly that, and a second node that was never offered the delete shows the post: the control.
- **When a marked placement is removed,** by any path, a trigger leaves the same tombstone.

**What it doesn't cover,** all three stated in the record before 6.3:

- **A node that has heard nothing shows the post a peer brings it,** until any peer brings the delete: Bob's node in `community_post_deleted.rs`, for one pull. No node can refuse what it has no reason to refuse.
- **A node paused for room forgets,** as it forgets every tombstone: a pause leaves only essential records (6.0a). When it resumes it fetches again, and honest peers send the delete beside the placement.
- **Tombstones are bounded by room** (6.0g). A deleted post's goes after every reply's. [Limits 6.3 leaves](#limits-63-leaves) has the one case this opens.

#### Decisions brought to the maintainer

Each was built as recommended, and all four are accepted for the prototype (the maintainer, 2026-12-27).

1. **A deletion is remembered against the post in its thread and under its author, not against one placement.** ADR 0049 says "once a placement of it is deleted, no placement in that thread shows it". A placement that comes without its post can't be held against the post: the node can't tell whose post the ID is. So what a node keeps is keyed by community, thread and author. Alice's delete of any of her placements marks all of hers there. A placement of the same post ID signed by someone else is a chain of its own and touches nothing of hers. With the post beside it that placement is refused, as in 6.1, since nobody places someone else's post. *Alternative:* key by thread alone, which lets anyone who can sign a placement and its delete mark Alice's post deleted.
2. **A placement that comes without its post is taken only when the node can tell why, and is otherwise passed by, not refused.** 6.1 refused it as bad data. Now an honest peer holds placements without posts: withdrawn ones, deleted ones, and one whose author placed the post again. The node takes one when the post is deleted by what it has checked, or when a withdrawal of it or a later placement naming it waits here. Anything else is passed by with nothing held against the peer, whose reason may not have reached it. A placement without its post is never taken on its authority alone: it needs two receipts, or to be named by a link that is taken. *Consequence:* a thread withdrawn or deleted before it was ever confirmed isn't carried to nodes that join later. *Alternative:* keep 6.1's refusal and have peers stop serving placements without posts, which loses the thread's top, and with it the deletion, for every late node.
3. **Deleted posts' tombstones go at a pause, with all the others.** 6.0a says stage 6 adds nothing that outlasts a pause, and [stated limits](#stated-limits) accepts that deleted text can come back on a node that let its tombstone go, for development only, to be closed by stage 12. Built that way. *Alternative:* keep posts' tombstones through a pause, 192 bytes each, counted as essential. It would close the second gap above. It is the first thing stage 6 would make essential, and a paused community would hold records about threads it holds nothing else of. Recommended against for now, and accepted so. The limit stays assigned to stage 12.2, to be closed before any public release ([Doc 42](../42-p12-build-plan.md)).
4. **Who may close.** A founder, by the founding record, at any date. The rights table says "the moderator's office", and stage 6 has no office but founder. A closure isn't checked against who was a founder at its date, and a later change of founders (stage 7) will need that. Left for stage 10 with the rest of moderation, and to be looked at again when a founder can be replaced (the maintainer).

#### Corrected on review: a fresh placement without its post

The external review read `taking_at` and asked for a test: a withdrawn placement and a deleted one that arrive within 24 hours, without their posts, receipts or a later placement. Decision 2 says such a placement is never taken on its authority alone. **It was.** A placement dated in the last 24 hours whose authority was good was taken and shown, whether or not its post came with it, as long as the node could tell why the post was missing. Reproduced in the store before anything was changed.

**What it allowed.** Without the post a node can't tell whose post a placement names. Alice, a Writer, could sign a placement naming the ID of Bob's post and withdraw it a minute later. A node offered both took the placement on her authority and showed a thread there: the thread of Bob's post, opened by someone who can't place it, which would then take replies. One of this PR's own tests did exactly that and passed. Nothing of Bob's was changed or shown by it, and no witness signed for it.

**The correction.** A placement is taken on its authority only when its post came beside it and was held against it. One that came without needs two receipts, whose witnesses held the post, or a later link that is itself taken, and a waiting later placement counts on its authority only if its own post waits with it. Until then it waits its 20 minutes and goes, and what a node has checked of a deletion is kept by the tombstone, as above. `a_fresh_placement_without_its_post_is_not_taken_on_its_authority` has the withdrawn case, the author's own delete and a carried one, with the same placement taken on a node that gets its post as the control. The test of another author's placement now shows that it only waits, and opens no thread.

#### Departures from 6.3 as written

1. **6.1's refusal of a placement without its post is gone** (decision 2 above). The 6.1 store test that expected the refusal now expects the placement to be passed by.
2. **Only a placement's delete stored with its placement is not essential** (change 2). A founder's or member's delete that comes before its record is still stored at once, as the safeguard of 6.0g has it, and stays essential when the placement then comes: a stored record's part in the totals is fixed. An honest peer sends a placement's delete beside the placement, so this is the order a lying or unlucky list gives. Bounded by one delete for each placement.

#### Readings, where 6.3 left the how to the code

- **Four answers for a post:** shown; not shown yet (placed, not confirmed, past its 72 hours); withdrawn; deleted. Read from the author's chain: the placements after her last withdrawal are the ones that can show it.
- **The post is kept beside the placements the chain ends in, and beside no other.** After a return it's beside the second placement. A record's size in the community's totals is fixed when it's stored, so a placement whose post has gone still counts the post's length. The room is the node's again, and the totals overstate by that much until the record goes.
- **A `get` sends a withdrawal beside its placement,** and the delete that counts beside a deleted one. The asking node takes what's beside first, so the placement has its reason when it comes.
- **A witness signs for nothing withdrawn, deleted, or held without its post.**
- **Forks.** Two placements that name nothing, or two links that name the same one: the lowest ID counts, and the other counts for nothing with whatever names it. Only the author can make one. Where a fork's later link changes which placement the chain ends in, nodes that took the links in different orders may keep the post beside different placements of the same chain. They give the same answer for the post.
- **A chain holds 16 links.** Past that it stays as it is.
- **The owner's side.** A withdrawal is signed at once: nothing waits for a witness to take something out. Placing again after a withdrawal has no 24 hours to wait. "Already placed" is said only for a confirmed placement since the last withdrawal. A deleted post is refused: "nothing puts a deleted post back".
- **A node writes the community's deletes by itself, each round,** for every placement whose post it knows was deleted and that has no delete here. Its owner's own placements: signed by the owner, no proof. Anyone else's: carried, with the author's ordinary delete as proof, or with the proof from a carried delete it holds for another placement of the same post.
- **An ordinary delete is kept by a node that holds a placement of the post,** whether or not it follows the author. That's what lets it carry.
- **The first delete of a placement is kept.** A second, the author's own or carried, is passed by as not needed.
- **Her delete takes the post out of her communities even where the node keeps someone else's tombstone under that post's ID.** ADR 0019 keeps one tombstone for an ID, and a node that syncs a dishonest identity's outbox may hold that identity's delete of a post it never held as a post. Placements are read by post and author, so Alice's own delete still marks hers. That node has no proof of hers to carry; her own node and her other followers' do. Reproduced in the store before it was corrected.
- **Carrying a carried delete is nobody's work** (change 12). Carrying the author's own delete of her placement is, as carrying the placement is.
- **A delete that came before its placement and waited out its 20 minutes was never checked.** The node can't tell what a carried delete's proof is about until it holds the placement.
- **Closures and reopenings of a thread are one chain, whoever signed each.** A reply let go for a closure goes with what's under it. A closure isn't removed when the thread's placements are.
- **A reopening starts the node's lists of the community's discussion again,** from every peer. *([Amended 2026-12-29](#amendment-after-a-reopening-a-node-asks-for-what-the-reopening-lets-in-2026-12-29): a node keeps its place in every list, and asks only for what the reopening lets in. Built on 2026-12-30.)* Where a closure reaches a node before its reopening does, the node lets go of what was said after the closure and fetches it again after the reopening. Nodes hold the same replies once they've listed.
- **The owner is told "that thread is closed"** before her node signs a reply every node would let go.
- **A deleted post's tombstone is a member's or a newcomer's by its author's standing on that node then,** as a reply's is, and is counted in that part.

#### What isn't built

- Reading a thread through the viewing endpoint, opening a thread, a visitor's cache (6.4).
- The app (6.6). What it needs is in the node's answers: where a post stands and whether its thread is closed.
- Moderators other than founders; hiding and removing (stage 10).
- The measured run (6.5). No simulation was run for this PR.

#### Limits 6.3 leaves

- **A newcomer author's deleted post can come back on a node that never held its placement,** where Mallory spends free identities to do it. The tombstone a late node keeps (above) is in the newcomers' tenth of the tombstones' room when the post's author was no recognized member there. Replies' tombstones can't push it out: they go first. Other posts' tombstones can. Mallory signs a placement and a delete of it under a free identity; a node that can't take the placement keeps a tombstone for it, as it does for an honest one; enough of them, and the oldest in the newcomers' tenth go. A peer that hasn't heard, or Mallory herself, can then bring the first post with its receipts, and it stays until a peer brings its delete again. It needs a post by a sponsored newcomer, a node that couldn't take the placement, and someone who kept the post and its receipts. A member's post isn't exposed to free identities: its tombstone isn't in their tenth. A node that holds the placement isn't exposed at all: the mark is on the record.
- **Files.** That a withdrawn or deleted post's files are no longer wanted is tested in the store, by the rows that hold them. No node test fetches a file and sees it let go.
- **A closure can be dated back, and a reply dated into a closed thread** ([stated limits](#stated-limits), unchanged).
- **A member's delete that comes before its placement stays essential** (departure 2).
- **Two closures made against each other: reported on review, not investigated** (the maintainer, 2026-12-27; for the governance and moderation stages). The review's reading: where two closures start a thread's chain, the lower ID counts. If that one is dated later than the other and reaches a node second, replies dated between the two were let go for the first closure and are in again by the second. A node starts its lists of discussion again only for a reopening, so it wouldn't fetch them back until something else made it list again, and nodes that took the two closures in different orders would hold different replies meanwhile. Read from the code, which agrees as far as it was read; no test was written. It takes two closures by moderators, and in stage 6 a moderator is a founder.

#### Tests

In `osp-proto`: an author's chain of placements, withdrawals and returns in every order of four links; the lowest ID at a fork; 16 links; a carried delete counts by its proof alone, whoever signs the record; closures and reopenings in every order of three links, the lowest ID where two closures start a chain, and what follows what.

In the store (`db/community_threads.rs`): the tests named in the table above, and these: a carried delete with another identity's proof, a proof for another post and a proof with a broken signature each refused, a second delete passed by, one that comes before its placement taken with it, and no work for carrying one; a placement without its post taken when what waits says why; another author's placement of the same post only waits without the post, opens no thread, and touches nothing of the author's even with two receipts; a fresh placement without its post isn't taken on its authority, withdrawn, deleted or with a carried delete; a closed thread takes replies dated before the closure a week later and lets go of one taken after it, with its answer; only a founder closes; a placement's delete isn't essential, and a post's tombstone outlasts replies' under the bound; a stranger's placement and her delete of it leave a tombstone in the newcomers' part (the limit below).

With real nodes on the simulated network, everything asked through the app's requests:

| What | Where |
| --- | --- |
| Alice deletes her post from her profile and her node goes off. Sam's node, a newcomer's, carries her delete in under a key of its own, written once. Kim's and Jimmy's nodes drop the post and keep the thread; a reply under it is taken. Jo's node joins two days later, takes the placement with the delete and never the post, and is then offered the post by Lee's node, which hasn't heard: nothing comes back. Bob's node hears only Lee's and shows the post, until one pull from Kim's | `community_post_deleted.rs` |
| Alice takes her post out; three nodes drop it and keep the thread; Jo's node joins a day later and takes the placement with its withdrawal. She puts it back: two placements, one thread, the same replies on four nodes. She closes the thread; Kim, a member, can't; Kim's reply taken before her node heard goes when it hears, and Alice's node never takes it. She reopens it, and Kim's next reply is on all four | `community_post_withdrawn.rs` |

### 6.4: reading (2026-12-27)

**Accepted for the prototype** (the maintainer, 2026-12-27, after an external review of #636): the architecture as built, with [what a visitor's node checks](#decided-what-a-visitors-node-checks) and all five [departures](#departures-from-64-as-written). Two findings of that review were [corrected before it merged](#corrected-on-review-one-nodes-view-and-the-caches-room). **Closed** the same day: the maintainer accepted every implementation choice in those corrections. It holds: opening an older thread a page at a time, the half of discussion's room that older threads keep to, what the owner is told about what her node keeps (6.0h), and a visitor's reading with its private cache. No simulation was run.

**What a node does now.**

- **Jo is told what his node keeps.** His subscription says "keeps replies since 27 November". A thread that began before that date, or one his node let a reply of go for room, says "Earlier replies aren't kept on this node", with the way to fetch them. Nothing says a thread is complete, and nothing here says "behind".
- **Jo opens an older thread** (`osp community open`). His node asks a peer for the thread's list, whatever the replies' dates, and fetches the first page of it: at most 100 records, each checked as any reply is and taken only if there's room for it. Asking again brings the next page. The questions go from the viewing endpoint his node uses for what he opens from that peer, not from the one its automatic pulls use.
- **What he opened keeps to its half.** Replies older than his node's horizon, in threads he opened, hold at most half of discussion's side of the room once room is wanted. Past that, the thread he opened least lately loses its oldest tips first.
- **A founder's node whose discussion no longer fits says so:** "This node keeps the community's discussion for others, and it no longer fits".
- **Lee, who isn't subscribed, reads Gardeners** (`osp community visit --from <a node that carries it>`). His node reads the founding record, the list of posts, and the replies of a thread he asks for, 100 at a time, from the node he named. It asks from a viewing endpoint made for that visit. What it reads goes to a cache of its own, apart from every community's store. It subscribes to nothing, tells that node nothing about itself, and serves none of what it read to anyone. He's shown Gardeners as that one node holds it. If he names another node, his node reads it from the start again, and shows nothing the first node gave. `osp community unvisit` forgets it; a day does too, whether he visits again or not.

**Where it is.** What a node keeps about a thread its owner opened, and the room rule: `osp-node/src/db/community_reading.rs`, with the changes it needed in `db/community_discussion.rs` (making room, and which tips go first). Asking for a page: `osp-node/src/community_reading.rs`, over `Pull::thread_page` in `community.rs`. The visitor: `osp-node/src/community_visit.rs` and its cache in `db/visits.rs`. The requests `CommunityThreadOpen`, `CommunityVisit`, `CommunityVisitThread` and `CommunityVisitForget`; `reading` in the answer to `CommunityThread`; `discussion` in a subscription's answer. The commands are in builds with fixtures only, as `place` and `reply` are.

#### Decided: what a visitor's node checks

6.4 says a visitor reads the content and discussion scopes "and nothing else". Whether a placement or a reply counts in a community is decided from the other three: administration, moderation and membership. A visitor's node that reads only content and discussion can't decide it.

**Built, and accepted for the prototype** (the maintainer, 2026-12-27: "including limited visitor verification"): Lee's node checks everything a record shows by itself, and says plainly that it didn't check standing.

- Checked: the founding record is the one the community's ID names. Every record's signature, and that it's of this community. A placement's post is the post it names, signed by the placement's author. A reply sits under a reply his node read, in the same thread, dated no earlier than the one it answers. A reply's text is the text its record commits to. A reply that names no standing carries emoji only. A reply that claims a founder's standing is by one of the founding record's members. A post or reply is taken out only by its author's signed delete or withdrawal, or by the post's own signed delete carried in.
- Not checked: whether a placement's author had the right to place, and whether it was confirmed by two receipts. Whether the vouchers a reply names hold. Whether the thread was closed. The day's limits. For these Lee's node has the word of the node he named, and an honest node lists only what it took itself.
- What Lee is shown: each reply as "emoji", "founding member" or "standing not checked", and one line above the posts: "as one node holds it. Your node checked who signed each post, and not their standing there."

**What a lying node can do to a visitor.** Show him signed posts and replies the community's nodes never took, for example a reply by an identity Mallory made, with vouchers that prove nothing. Leave records out. Keep showing a post after its author deleted it, as a node that hasn't heard does. It can't put words in anyone's mouth, change a text, or pass a reply off as a founder's. It costs Mallory a node that Lee chooses to read from, and what she gains is that one visitor sees what she wrote under her own keys.

**The alternative, not built:** Lee's node also reads administration, moderation and membership into a private second store and checks standing as a subscriber's node does. Then a visitor is shown only what the community would show. It reads three scopes 6.4 says a visitor doesn't read. It is larger: the checking path writes to the community's tables, and a second copy of it for a cache is a second place for every later rule. It also costs a first visit the whole of the community's membership history, where today it costs one record and a page.

**Decided:** what's built stays. The maintainer: "Do not build a second membership-checking store." A visitor looks before subscribing, and subscribing is how he gets the checked view.

**Carried to 6.6:** the app has to tell a visitor, in plain words and where he reads, what his node checked and what it didn't ([6.6](#66-the-app)). The command line's one line above the posts is a developer's stand-in for that, not the wording.

#### Corrected on review: one node's view, and the caches' room

The external review of #636 found two defects. Each was reproduced with real nodes on the code as it stood, then corrected, on 2026-12-27.

**1. What one node gave was shown as another's.** The cache was kept by community, not by the node it was read from. Lee read Gardeners from Mallory's node, which listed a reply of her own in Alice's thread, one that names vouchers his node can't read. It was shown as "standing not checked", which is the stated limit. He then read the same thread from Alice's node, which never took that reply: it was still shown, under "as one node holds it".

- **Now:** a community's cache is one node's view, the node it's being read from. A record is shown only if that node listed it. When Lee names another node, what the first one gave goes from the cache and the lists are read from their start. A thread is read from the node the community was read from; asked to read it from another, his node says to read the community from that one first.
- **What stays:** a post or reply his node saw taken out, by a signed delete or withdrawal it checked, keeps its place in the cache without its text, not shown. If the next node lists it, as one that hasn't heard does, it's shown as taken out and its text isn't fetched again. So the protection against putting back what was deleted or withdrawn is as it was, for the day the cache lasts.
- **A reply is taken only under one this node listed,** not under one that's in the cache only because it was taken out.

**2. The caches could pass 32 MiB, and one past its day stayed until another visit.** The room was looked at after a page of the list of posts had been kept, and only for the community being read. A request that found the cache over its room still read one more page. And a cache was dropped after its day only when its community, or another, was visited again. Reproduced with the room set to 6,340 bytes and a list served one record to a page: 6,347 bytes after the first request, 8,458 after the third, 10,569 after the fifth.

- **Now the room is checked as each record is kept,** for all the caches together: 32 MiB (provisional), and never more. If a record doesn't fit, the caches of other communities go for it, the one read longest ago first, never the one being read. If it still doesn't fit, it isn't kept, his node reads no further, and Lee is told: the room is used up, and forgetting a visit makes room. The page is read again from its start once there's room.
- **What counts:** each record as signed, the post or text beside it, 512 bytes for its row, and each community's founding record. The lists' places aren't counted: one small row for each thread he opened.
- **A cache goes a day after it was begun, by itself.** The node drops those past their day when it starts and every ten minutes, and before each visit. Nothing is shown past the day, and nothing is on the node more than ten minutes past it.

Both corrections are in `db/visits.rs` and `community_visit.rs`. The requests are as they were; the two answers gained `full`.

#### Departures from 6.4 as written

1. **A visitor's node asks for one record outside the two scopes: the founding record,** by `get`. Without it the node can't tell that the community's ID names anything, or who its founders are. It lists nothing of the administration scope.
2. **A visitor's node doesn't ask `path`.** It takes a reply only under one it has read, and a thread's list gives parents before their replies.
3. **Nothing was added on the serving side.** 6.4 says the viewing endpoint "answers `ids`, `get`, `path` and `thread` for the content and discussion scopes … and nothing else". A serving node can't tell a visitor from a subscriber: both ask from viewing endpoints, as [6.1 found](#readings-where-61-left-the-how-to-the-code). It answers what it answers any asker and keeps nothing of who asked. "Nothing else" is what the visitor's node asks, not what the other node would refuse.
4. **A page is of the list, not of what's taken.** 6.4 says the node "takes the first 100 records if there's room". The node reads the peer's list of the thread to the first page that names a record it lacks, and fetches that page. Each record is taken if there's room for it, and the owner is told how many weren't.
5. **No preference for a founder's node** when choosing whom to ask. The node asks the peer whose list it is reading, then those that answered it most lately, three at most.

#### Readings, where 6.4 left the how to the code

- **What "counts as opened".** A reply dated at or before the node's horizon, in a thread the owner has opened, decided as it's stored. It's there only because she asked, by the page or as the context of a newer reply. The mark stays while the reply is held. A reply taken before she opened the thread isn't marked afterwards, and a founder's node, which has no horizon, marks none.
- **Their half is half of discussion's half.** While room is free they may hold more, as every part may. When any other record wants room, what's past their half goes first: the thread opened least lately, its oldest tips, never the owner's own replies.
- **One more opened reply that doesn't fit inside their half takes only the place of another opened thread's reply.** It never lets go of talk since the horizon, or of a copy of a file. If no other opened thread has a tip to give, it isn't taken, and the owner is told it wasn't kept.
- **Which tips go first, otherwise:** those in threads the owner neither opened nor wrote in, then the rest. 6.2 built "wrote in"; this adds "opened".
- **"Earlier replies aren't kept on this node" is said** when the thread's first placement is dated at or before the horizon, or the node let a reply of it go for room. It stops being said when the node has read one peer's list of the thread from its start to its end and holds everything that list named, and starts again if a reply of the thread goes for room. That isn't "complete": it's that the node knows of nothing it lacks. *Stage 6.5's exploratory round showed that it can know: it let those replies go itself. [The amendment of 2026-12-29](#amendment-what-a-node-says-of-a-thread-it-holds-part-of-2026-12-29) replaces this reading and the next one's choice of peers, and is [built](#as-built-2026-12-29): the line about earlier replies now stays while the horizon is where it is, whatever list was read.*
- **One request of the owner's is one page.** At most three peers are asked, ten pages of a list are read past records the node holds, and the whole takes at most 60 seconds (provisional). The node fetches nothing of an older thread on its own account.
- **An opened page skips two of a pull's rules:** the horizon, and not asking again for a record that waited out its time. The day's limits and every check stay.
- **A thread can be opened only where the node holds a placement of the post,** and only while its subscription is active.
- **A visitor names the node to read from,** by its media endpoint, as a subscriber's first contact is given. The node finds nobody for him.
- **The cache** keeps a community for 24 hours from the first read, read since or not, and all the caches hold 32 MiB together (both provisional). The room is checked as each record is kept, and the community read longest ago goes first ([corrected on review](#corrected-on-review-one-nodes-view-and-the-caches-room)). Where one community fills it, nothing more of that community is read until a visit is forgotten or its day ends. Its tables aren't the community's: nothing that serves, counts work or checks standing reads them.
- **A community's cache is one node's view.** Reading it from another node begins again.
- **A record a visitor saw taken out stays out** while the cache lasts, whatever node he reads from next.
- **Files aren't fetched for a visitor.** He's told how many a post has.
- **A node that subscribes to a community doesn't visit it:** "this node subscribes to that community".
- **Joining order and no pushes** needed nothing new: the order is `Scope::SYNC_ORDER` since 6.0f, and a reply spreads by pulls.

#### What isn't built

- The app (6.6). What it needs is in the node's answers.
- Checking standing for a visitor (the decision above).
- A visitor's files, and finding a node to visit without being given one.
- The measured run (6.5). No simulation was run for this PR.

#### Limits 6.4 leaves

- **A visitor sees a community as one node holds it,** with standing unchecked (the decision above).
- **A viewing endpoint isn't anonymity.** The relay sees the node's IP address and which node it asks. A peer that Jo's node also pulls from can link the endpoint that opens a thread to the one that pulls by when they ask.
- **A visitor's node that has used up its room learns nothing more of that community,** a later delete or withdrawal included, until he forgets a visit or the day ends.
- **Reading from another node fetches again what both nodes hold.** His node keeps nothing of the first one's to compare.
- **A reply deleted after a visitor read it stays in his cache until the cache goes,** a day at most. His node reads a thread's list on from where it got to and doesn't list the discussion scope, where a later delete is. A post is different: a delete or withdrawal of a placement is in the list of posts, and his node fetches and checks it at the next read. The cache is private and served to nobody.
- **A reply that came as context before its thread was opened isn't counted as opened,** though it's older than the horizon. It goes as any tip does.
- **Where no peer holds the older part of a thread, opening it brings nothing,** and the thread goes on saying that earlier replies aren't kept here. A founder's node that's out of room is that case.

#### Tests

In the store (`db/community_reading.rs`): an older reply counts as opened only in a thread the owner opened, and a founder's node marks none; opened replies keep to their half, and the thread opened least lately gives first, never today's talk; part of a thread is unkept until a peer's list of it is read whole, and again after a reply goes for room; a reply counts as opened from the horizon back once the thread is opened. In `db/visits.rs`: a visitor's cache is kept apart from the community's tables, and what was taken out stays out; the caches keep to their room together as each record is kept, the one read longest ago goes first, and none goes for a record the community being read has no room for by itself; another source begins again, and what was taken out stays out, unlisted until the new source lists it; caches past their day go by themselves, and a reading under way leaves nothing behind.

With real nodes on the simulated network, everything asked through the app's requests:

| What | Where |
| --- | --- |
| Alice's thread holds 120 replies older than Jo's node keeps. Jo is told since when his node keeps replies and that earlier ones aren't kept, and never "behind". He opens the thread: 100 come, and he's told there are more. He reads on: 20 come, and the line about earlier replies goes. The pages were asked from an endpoint that is neither one of his node's own nor the one its pulls use. Alice's node kept nothing of it. Opening again brings nothing. A post with no placement is refused | `community_thread_opened.rs` |
| Lee visits Gardeners through a node that records every request it's sent. He sees Alice's post and the four replies under it, a deleted one without its text. That node was asked `get`, `ids` and `thread` only, from endpoints that aren't Lee's own. Alice's node's tables and Lee's community tables are as they were; Lee has no subscription and answers `ids` and `get` for Gardeners with nothing. A lying node adds a reply that claims a founder's standing, a text reply with no standing, and a text that isn't the one committed to: none is shown. It adds a text reply that names vouchers: shown as "standing not checked". After Alice withdraws the post, Lee doesn't see it again, even from Kim's node, which hasn't heard. A subscriber is refused a visit. After forgetting, a thread can't be read before the list | `community_visitor.rs` |
| Lee reads a thread from Mallory's node, which lists a reply of her own that names vouchers: shown, standing not checked. Asked for the thread from Alice's node while the view is Mallory's, his node refuses. He reads the community and the thread from Alice's node, which never took that reply: it isn't shown. He reads from Jimmy's node, which still holds with its text a reply Kim took back: shown without its text, as his node saw it taken back. Back at Mallory's node, her reply is shown again (finding 1) | `community_visitor_source.rs` |
| Six posts and six replies, and the room set below what they take. The list is served one record to a page: his node keeps what fits, says its room is used up, and holds the same, to the byte, after five more requests. The same for a thread's replies. A day after the visit began, the node's own sweep drops it, and not a minute before (finding 2) | `community_visitor_room.rs` |
| An endpoint Iris's node never saw asks it 100 times for what a visitor's node asks, a thread and a path among them: it lists nobody and keeps nothing of the asker (mark 8) | `community_asker_endpoints.rs` |

### Amendment: what a node says of a thread it holds part of (2026-12-29)

**Accepted by the maintainer on 2026-12-29, after the external review of #648, and built the same day** ([as built](#as-built-2026-12-29), and [corrected](#corrected-on-review-a-look-on-a-full-node) after the external review of the code). It replaces one row of [6.0h](#60h-what-the-owner-is-told)'s table, amended there, and two of [6.4's readings](#readings-where-64-left-the-how-to-the-code): when "Earlier replies aren't kept on this node" stops being said, and whom a node asks for an older thread. The protocol doesn't change: no request and no field is added, and no peer is asked to say anything about its own copy.

#### Why

Stage 6.5's exploratory round found it (finding 6 of its report, #647). As built, a node stops saying that part of a thread isn't kept once it has read one peer's list of that thread to its end and holds everything the list named.

In the round's little-room copy every node let most of its older replies go on one day. Jan's node had held all 48 replies of a thread and let 31 go. Jan opened the thread. Her node read the list of a peer that held 17 itself, reached the list's end, and stopped saying anything was missing. Owners opened threads 31 times in those five days. After 24 of them the node said nothing, and in 23 of those it held fewer replies than were written.

The first remedy proposed was that the peer say whether its own copy is whole. The maintainer's example ends that:

- Alice's node holds 48 replies of a thread.
- Bob's node has only ever received 17, and has never let one go.
- Jo's node asks Bob's for the thread.

Bob's node can honestly say it never let a reply go. It can't establish that it received everything Alice's holds. And a dishonest node could simply say its list was whole. 6.0h has had the limit from the start: "A node can't know of replies no peer listed to it, so it never says a thread is complete."

The rule as built treats two things alike that a node knows very differently.

- **What it let go itself.** Jan's node needed no peer to know that 31 replies it had held were gone. It keeps only a date for the thread today, not which replies went.
- **What it never held.** Jo's node and Bob's know nothing of the other 31, and nothing either of them can check would tell them.

#### Decided by the maintainer (2026-12-29)

**The direction,** before the amendment was written:

> Track discarded reply IDs, their authors and thread associations within a bounded storage allocation. A missing entry is resolved by recovering the reply or establishing its valid deletion by its author. A tombstone from an unrelated signer cannot resolve it.
>
> When tracking reaches its allocation, fall back to a conservative thread-level warning. Measure the physical storage cost and propose the allocation.
>
> Distinguish known missing replies from uncertain earlier history. Never claim completeness. Keep Look for more available, continue unfinished pagination first, and prefer previously unasked peers afterwards within bounded tracking.
>
> Avoid exposing peer counts and network terminology in the ordinary reading interface. Report what was recovered in plain language.

**The acceptance,** after the external review. The amendment brought six points for decision:

> Accept decisions 1, 2, 3, 4 and 6 as proposed. No founders-first preference.
>
> Modify decision 5. A closure excludes an inadmissible reply from the displayed missing count without permanently deleting its tracking entry. If subsequent moderation evidence makes it admissible again, it counts again. Recovery and established deletion by its author remain the two normal resolution conditions.
>
> Fallback must be independent for newcomers' and members' entries. A newcomer flood must never erase members' tracking or disable future member tracking in the same thread. Account for peer-history storage. Migrate existing uncertain thread histories conservatively.

| Point | As proposed | Decided |
| --- | --- | --- |
| 1 | The bound: a tenth of discussion's half, an entry counted at 160 bytes | Accepted |
| 2 | Newcomers' entries inside a tenth of that, with a fallback of their own | Accepted, and made independent both ways: [point 3 below](#what-a-node-does) |
| 3 | Which threads fall back first: never opened or written in, then written in, then opened | Accepted |
| 4 | What fell back stays fallen back | Accepted |
| 5 | A closure ends an entry | **Modified:** a closure hides an entry and doesn't end it |
| 6 | The wording, as the stand-in for 6.6 | Accepted |
| | Asking a founder's node first | [Not adopted](#asking-a-founders-node-first-investigated-not-adopted) |
| | The peers a thread remembers | Their storage is counted and bounded |
| | Rows a node already has | Carried over conservatively |

#### What a node does

Built as written here; where the code had to choose, [as built](#as-built-2026-12-29) says how.

**1. It remembers each reply it lets go for room.** In the transaction that lets the reply go, it keeps an entry: the reply's ID, its author, its thread, its signed date, and whether it was counted as a member's or a newcomer's (6.0d). The node held and checked that reply, so every part of the entry is something it verified, not something a peer said.

No entry is kept for:

- a reply its author had already taken back: the node keeps the tombstone it keeps today (6.0g), and there's nothing to get back;
- a reply that goes because its thread was closed at its date (6.3): it's out on every node;
- a reply the node never held. One a peer's list named and the node passed by is a hint, and nothing is remembered about it (6.0f);
- the owner's own replies, which never go for room.

**2. An entry ends in one of two ways.**

- **The reply is held again.** It may come as a page of the opened thread, as the context of a newer reply, or in an ordinary pull after the owner gave the community more room and the horizon went back. It's checked as any reply is. The entry goes in the transaction that stores it.
- **Its author's delete is established.** The node takes a signed delete that names the reply's ID, checks its signature, and finds it signed by the entry's author. It fetches such a delete when a list names it, as it does today for any reply it doesn't hold ([6.2, decided 1](#decided-1-a-delete-of-a-reply-the-node-doesnt-hold)). The entry goes when the tombstone is made, and stays gone if that tombstone later goes for room.

Nothing else ends one.

- **A delete signed by anyone else ends nothing.** Mallory's delete of Kim's reply makes the tombstone it makes today, under Mallory's identity, which matches no reply of Kim's. Kim's entry stays.
- **A list's line ends nothing.** It isn't signed (6.0f).
- **Reading a peer's list to its end ends nothing,** whatever that list held. This is the rule that goes.
- **A closure hides an entry and doesn't end it.** While the thread's chain of closures and reopenings puts the reply's signed date out (6.3), no node may hold that reply, so it isn't counted among the missing. Its entry stays, inside the bound. If moderation records that arrive later change the chain so that the date is in again, it counts again from then. The node reads this each time the thread is shown, from the entry's date and the chain as it holds it. It can only arise where a closure arrives after the node let the reply go.

**3. Entries keep to a bound, and past it a thread falls back to a plain warning, for members' and newcomers' replies apart.**

- Entries are counted inside discussion's room, at 160 bytes each, as tombstones are counted at 192. **They take at most a tenth of discussion's half** (provisional; [measured below](#what-it-costs-measured)).
- **That tenth is two allocations, each kept by itself: nine tenths of it for members' entries and a tenth for newcomers'.** Neither uses what the other leaves free. Identities are free, so Mallory's reactions, let go by the thousand, must have no way to take the place of what the node knows of members' replies.
- Each allocation is kept as each entry is written, in the same transaction. A day on which thousands go at once can't stand over it until the next round.
- **Past an allocation, threads fall back for that part, one at a time, until the new entry fits.** The thread loses its entries of that part, and its row is marked for that part: replies of it went for room, and the node no longer knows which. Threads the owner neither opened nor wrote in fall back first, then those she wrote in, then those she opened, the one opened least lately first. Inside each, the thread whose last reply of that part went longest ago. It follows the order tips go in (6.0c), with opened threads last of all.
- **The two parts of one thread are independent.** A thread whose newcomers' entries fell back keeps every member's entry it has, and goes on taking an entry for each member's reply that goes later. The other way round holds as well. So a flood can make threads say that newcomers' reactions may be missing, and can do nothing to what the node knows or will know of members' replies.
- **A part that fell back in a thread stays so** while the node carries the community. No entry is kept for replies of that part that go later, and nothing a peer lists clears the mark: the node can't know what it would be checking the list against.
- Entries and marks go with the community's records when they're removed: a pause for room, or the end of a subscription. Stage 6 keeps nothing that outlasts a pause (6.0a).

**4. What the owner is told keeps the two apart.**

| What's true on Jo's node, for one thread | What he's told | When it stops |
| --- | --- | --- |
| It holds entries for replies of the thread that could be held | **Known missing.** How many: "12 replies that were kept here went to make room", with Look for more | When the last entry ends: each reply is back, or its author took it back. An entry a closure hides isn't counted while it's hidden |
| The thread's first placement is dated at or before the horizon | **Uncertain earlier history.** "This thread began before 16 November. Earlier replies may not be here", with Look for more | It doesn't, while the horizon is where it is. Once he has looked, it says what came: "120 earlier replies found so far. There may be more" |
| Members' replies of the thread fell back | **Uncertain.** "Some replies that were kept here went to make room, and may still be missing", with Look for more | It doesn't |
| Newcomers' replies of the thread fell back | **Uncertain.** "Some reactions and replies from newcomers went to make room, and may still be missing", with Look for more | It doesn't |
| None of these | Nothing | |

- **Nothing says a thread is complete, and saying nothing doesn't mean it is.** 6.0h's sentence stays as written. "All 12 are back" is about the 12 the node let go, and nothing else.
- **Look for more is always offered** where any of these holds. It stays offered after a look that found everything the node knew of.
- **After a look, Jo is told what came, in plain words:** "Found 9 of the 12. 3 still aren't here." "All 12 are back." "Found 14 earlier replies." "Nothing more was found this time." "5 were found and not kept: this community's room is full." "Couldn't look just now."
- **No count of peers, and no word of how the node asked,** is in what an ordinary reader is shown: no "peer", "list", "page" or "node asked". The node's answer carries counts of replies only. The wording above is the developer's stand-in, as 6.4's was; the final words are [6.6](#66-the-app)'s.

**5. Look for more asks in this order.**

1. **The unfinished list first.** If a peer's list of the thread was left partway, the node reads on in it from the place it reached. As built.
2. **Then peers it hasn't read this thread from,** those that answered it most lately first.
3. **Then the ones it has,** the one read longest ago first: a list may have grown.

- **What it remembers for this is bounded and counted.** A thread the owner opened remembers the last 16 peers whose list of it the node read to its end: 32 bytes each, 512 at most. Those bytes are counted in discussion's room. **A community's remembered peers take at most a hundredth of discussion's half** (provisional), and past that the thread opened least lately forgets its peers first. A thread nobody opened remembers none.
- **A peer takes its 32 bytes the way an older reply of the thread takes its own** ([corrected on review](#corrected-on-review-a-look-on-a-full-node)). Free room is used first. With none, while discussion holds less than its half a file's copy goes, and past it an older reply does, by the rules of older replies an owner opened. **No reply of the thread she's looking in goes for it.** Where nothing else may go, the peer read longest ago gives its place, and a thread that remembers none goes on remembering none.
- A peer the thread no longer remembers counts as not yet asked.
- Today the node asks the peers that answered it most lately, and sets aside only the one it read last. So a second and a third look mostly ask the same peers again.
- **No preference for a founder's or a moderator's node** ([investigated](#asking-a-founders-node-first-investigated-not-adopted)). 6.4's departure 5 stays.
- **Everything else stays as 6.4 has it.** One request is one page: at most three peers asked, ten pages of a list read past records the node holds, 60 seconds. A request stops at the first peer that brings a reply or whose list goes on. The questions go from the viewing endpoint. Each reply is checked and takes room by the rules of older replies an owner opened. The node fetches nothing of an older thread on its own account.

**6. What a node already keeps about its threads is carried over conservatively.** A node built before this holds, for a thread, when a reply of it last went for room and when a peer's list of it was last read whole. It never kept which replies went, or whose.

- **A thread of which a reply went for room is carried over as fallen back, for members' and newcomers' replies both,** whatever the row says of a list read whole since. Such a thread warns again where the old rule had gone quiet. No later reply of it is tracked: the mark stays, as any does.
- **A list read whole clears nothing.** That date isn't carried over. A thread that began at or before the horizon says earlier replies may not be here, as the horizon alone decides.
- **What the owner did is kept:** when she last opened the thread, and the place reached in an unfinished list, which the next look reads on from.
- **Nothing is made up.** No entry is created, no peer is remembered, and nothing is counted as found before the first look after the change.

#### What it costs, measured

From the little-room copy of the exploratory round, which is the only one of its six worlds where a reply went for room. The figures are from one run of one seed.

- **A Film node let 6,254 to 8,241 different replies go for room in five days** (23 nodes), in 216 to 329 threads, and got back at most 659 of them. A Philosophy node let go about 455. Of those still missing at the end, 173 to 214 on a Film node had been taken back by their authors.
- **So a Film node would have held about 7,000 entries at the end** (the median; 7,964 at most), and a Philosophy node about 440. Newcomers' were few: 58 on a Film node at the median.

One node's 8,241 entries were written into a SQLite file as a node writes them, a few rows to a transaction, with 4,096-byte pages as the node's database has:

| How an entry is kept | On disk, an entry | All 8,241 |
| --- | --- | --- |
| IDs as text, as today's tables keep them: key (community, reply), index (community, thread) | 584 bytes | 4.8 MB |
| IDs as their 32 bytes: key (reply), index (thread) | 224 bytes | 1.8 MB |
| The same, the thread named by its row's number | 146 bytes | 1.2 MB |
| The same, thread and author by number | 109 bytes | 0.9 MB |

- **Accepted: the third.** The thread already has a row (`community_threads_read`), which gets a number. Naming authors by number needs a table of its own with its own upkeep, for 37 bytes. An entry is then counted at 160 bytes.
- **A reply on those nodes took about 2,300 bytes on average,** record and text, and the smallest reply's record is about 500. So remembering a reply costs about a fifteenth of keeping it, and letting one go always frees more than its entry takes.
- **Remembering everything isn't affordable on a node that short of room.** At 160 bytes, a Film node's entries would have come to 17% of discussion's half at the median (19% at most), and a Philosophy node's to 36%.

**What a bound would have kept,** replaying each node's replies in the order they went, with the two allocations and the order of point 3:

| Bound, of discussion's half | Film: room for entries | Film: threads with nothing fallen back, of 262 with a reply gone | Philosophy: room for entries | Philosophy: threads, of 64 | Threads owners later opened that had fallen back |
| --- | --- | --- | --- | --- | --- |
| A twentieth | 2,108 | 88 | 60 | 10 | 17 of 30 |
| **A tenth (accepted)** | 4,217 | 141 | 121 | 19 | 13 of 30 |
| A fifth | 8,435 | all | 243 | 34 | 5 of 30 |

Medians over 23 nodes of each community. Discussion's half was 6.7 MB on a Film node and 0.19 MB on a Philosophy node.

- **This copy is the hard case by design:** two thirds of a node's talk cut in one step. A node that loses room slowly reaches the bound later, and the bound is the same share of whatever room it has: about 62,000 entries in a half of 100 MB.
- **At a tenth, a node remembers more replies than its half holds.** With tombstones at their tenth and remembered peers at their hundredth, at most about a fifth of the half goes to what the node knows about replies it doesn't hold, and only when all three are full.
- **The last column is why the warning matters as much as the count.** In this copy most threads fell back on the day of the cut, before their owners opened them. Those threads will say "may still be missing" where today they say nothing. The harness's owners open older threads at random; what people open isn't known.
- **Remembered peers,** at a hundredth of the half: 67 KB on a Film node, which is 131 opened threads with 16 peers each, and 1.9 KB on a Philosophy node, which is three such threads or sixty peers over more of them. The copy's owners opened 30 threads between them.

#### Asking a founder's node first: investigated, not adopted

**Decided (2026-12-29): no founders-first preference.** What the investigation found is kept here.

**Is it practical with what a node holds?** Yes.

- A node knows who the founders are from the founding record, and holds each one's office in its standing table. In stage 6 a moderator is a founder.
- It knows whose node a peer is whenever that peer has served it a record it lacked: it then asks the peer whose work that is, and keeps the signed answer for 30 days (ADR 0048 §5.1). Nothing new is asked.
- **In the saved runs every subscriber's node could name every founder's node among its peers** from those two tables: 44 of 44 nodes in world A, 42 of 42 in the little-room copy, 17 of 17 in world C's control, three founders each, none named wrongly. Those communities are small enough that every node lists every other.
- **At 250 nodes** (the peer-retention comparison of 2026-12-24 and 25, six founders, lists of up to 64), every one of 245 subscribers' nodes had a founder's node on its list under the rule main has now, 219 of them three or more. Under the rule before it, 228 of 245 did. Whether each node could name them wasn't recorded there. Nothing larger was looked at.

**What load would it add?**

- Today a look goes to the peers that answered the asking node most lately, so looks spread over every node. With founders first, each look from a node that lists a founder goes to one of a few nodes: about 40 nodes' looks to each founder's node at 250 with six founders, and about 250 at 1,000 with four.
- One look is bounded: ten pages of a list and one page of at most 100 records and 256 KiB, on a connection of its own. At 1,000 subscribers looking twice a day, each of four founders' nodes would serve about 500 looks a day, one every three minutes, and about 130 MB a day at the very most.
- The bytes are modest. What it takes is places: a node serves 16 pulls at once, and `thread` is served under that same limit (6.0e). So looks would compete with ordinary sync on the nodes every newcomer's joining already leans on. How often people look isn't known; the harness's owners did 31 times in five days over 48 nodes.

**Would it have helped where the fault showed?** No. In the little-room copy the founders' nodes had no more room than anyone's: Film's three held 3,097, 4,183 and 5,036 replies at the end, where the median node held about 4,100. It helps only where a founder's node has room that others lack, which 6.0c intends and nothing promises.

The new order already reaches each peer once before any twice. The formal round can report what would reopen the question: how many looks came back with nothing while some online node held more of the thread. **Reported (2027-01-01):** 5 of 33, [on nodes with little room](../testing/p12-threads.md#what-else-it-measured).

#### What changes in the code, when it's built

- **A new table of entries** in `db/community_reading.rs`. Written by `let_go_for_room` (`db/community_discussion.rs`), ended where a reply is stored and where a tombstone is made, bounded in the same transaction.
- **`community_threads_read`** gains a number for entries to name, a fallen-back mark for each part, the peers last read, and how many replies the owner's looks have brought. `whole_ms` and `clean` go.
- **Storage accounting.** Discussion's holdings count the entries, members' and newcomers' apart, at 160 bytes each, and the remembered peers at 32 bytes each, beside the tombstones. The budget's count and the rows agree after every change, as they do for tombstones. A peer's bytes pass the budget's gate before they're written, as a record's do.
- **One migration,** which carries the rows over as point 6 has it.
- **`ThreadReading`** (the node's answer): `part_unkept` gives way to a count of known missing replies and what's uncertain, with its reason. The answer to a look gains how many of the replies it brought were among the missing.
- **`open_thread`** (`community_reading.rs`) asks in the new order.
- **The judge** (`osp-sim`) reads "a node that let a reply go says so" from the node's own log of what went: for every reply a node let go for room, doesn't hold again, and whose author hasn't taken it back, the node's answer for that thread counts it as missing or says the thread may be missing replies of that part. The mark's words in the plan stay.
- No change to `osp/community/0`.

#### Limits it leaves

- **A node can still hold part of a thread and say nothing,** where it never held the rest, the thread began after its horizon, and no reply of it went for room. That's 6.0h's limit, unchanged, and why nothing ever says "complete".
- **A reply the node never held isn't known missing.** That includes one it passed by in a list for lack of room.
- **A known missing reply may never come back,** and the line stays, because it's true. No online node may hold it. Its voucher may be past its 60 days where the node no longer holds it (the second [stated limit](#stated-limits)). A dishonest author's surplus for a day may no longer find a place.
- **Past an allocation a node knows less than it did.** A part of a thread that fell back says "may still be missing" for as long as the node carries the community, even after every reply is back.
- **A thread carried over from before the change warns for good** if a reply of it had gone for room, even where every reply has since come back: the node never kept which went.
- **A node paused for room forgets what it let go,** as it forgets everything else about the community's talk.
- **A peer can still leave replies out of its list.** It can no longer stop the node saying what's missing, and it can't add to what the node counts as missing either: only the node's own letting go does.
- **Mallory's reactions, when a full node lets them go, fill the newcomers' allocation.** Threads then say that newcomers' reactions may be missing, which is so. Members' entries are untouched.
- **An entry a closure hides still takes its place in the allocation.**
- **A thread that has forgotten its peers,** or has read more than 16, asks one read long ago as if new.

#### Tests

Written with the implementation; [as built](#as-built-2026-12-29) names each. In the store (`db/community_reading.rs`, `db/migration_tests.rs`). The first replaces `part_of_a_thread_is_unkept_until_a_peers_list_of_it_is_read_whole`, which held the rule that went.

| Test | Holds |
| --- | --- |
| Jan's thread, the regression | The node holds 48 replies and lets 31 go. It reads a list of the 17 it holds to its end. It still counts 31 missing. Fails on the code as it is |
| What's remembered | Each reply let go for room leaves one entry with its ID, author and thread. One already taken back leaves a tombstone and no entry. One that goes with a closure leaves none. The owner's own never go |
| Held again, three ways | The 31 come back by a page of the opened thread, as the context of a newer reply, and by an ordinary pull after room is given. The count falls by one with each, and the line stops at none |
| The author's delete | Kim's signed delete of her missing reply ends its entry. Mallory's signed delete of the same reply makes a tombstone and ends nothing. A list's line naming a delete ends nothing. The tombstone going for room later brings no entry back |
| Never complete | A thread older than the horizon, never held. One list of 17 read whole: it still says earlier replies may not be here. A second brings 31 more: it still says so, and now says how many were found |
| A closure hides and doesn't end | A closure arrives dated before a reply the node had let go. The reply isn't counted as missing, and its entry is still there and still counted in the allocation. A second closure with a lower ID and a later date arrives, which puts the reply's date in again: it counts as missing again. Held again, its entry ends as any does |
| The bound | Replies go until members' entries pass their allocation. Threads fall back in the stated order, an opened one last. The entries' bytes are never over the allocation after any single reply goes, with 8,000 going in one round. A fallen-back part keeps its warning after a list is read whole and after every reply is back |
| A flood erases nothing of members' | 5,000 reactions by free identities, spread over every thread, go for room. Newcomers' entries keep to their allocation with the members' allocation free. Every member's entry and count is as it was, in every thread. A member's reply that then goes from a thread whose newcomers' part fell back leaves its entry |
| The other way round | Members' entries pass their allocation and threads fall back for members' replies. Newcomers' entries of those threads are as they were, and a newcomer's reply that then goes from one leaves its entry |
| Remembered peers | Each peer a thread remembers is counted in discussion's holdings. Past a hundredth of the half the thread opened least lately forgets its peers, and one opened today keeps them |
| Remembered peers, not a byte free | Past discussion's half the oldest reply of another thread goes for a peer's 32 bytes, and under it a file's copy. No reply of the thread being read goes, nor one since the horizon while the older replies the owner opened hold their half. Where nothing may go, the oldest peer does |
| Carried over | A database made by the build before: a thread with a reply gone and a list since read whole warns again, for both parts, and takes no entry when another reply goes. A thread older than the horizon still says earlier replies may not be here. An unfinished list reads on from its place. No entry and no remembered peer exists after the migration, and the budget's count matches the rows |
| A pause | Entries, marks and remembered peers go with the community's records, and the budget's count of discussion matches the rows |
| A round's cost | A round's database work, counted in steps, is the same with no entries and with both allocations full (ADR 0052) |

With real nodes on the simulated network, everything asked through the app's requests:

| Test | Holds |
| --- | --- |
| Alice, Bob and Jo | Alice's node holds 48 replies and Bob's 17. Jo's node asks Bob's: 17 come, and Jo is told how many were found and that there may be more. He looks again: Alice's node, not yet read, is asked before Bob's is asked twice, and 31 come. Nothing he's told says the thread is complete, before or after |
| The order of asking | A thread of 120: the second look reads on in the same peer's list from its place. Then peers not yet read, then those read, longest ago first. With 17 peers, the first is asked again only after the other 16 |
| Little room, end to end | Jan's node lets 31 of 48 go. She looks, and a peer that holds 17 answers: 31 still missing. She looks again, and a peer that holds all 48 answers: "all 31 are back" |
| A peer that misleads | A peer whose list is empty, ends early, or names replies it then doesn't send. The count of missing replies is what it was after each |
| What the owner is shown | The answers to opening and to reading a thread carry counts of replies and no count or name of a peer |
| `community_thread_opened.rs`, amended | Jo reads both pages of Alice's 120. The line about earlier replies stays, and says 120 were found |
| A full node, end to end | Jan's budget is exactly what her node holds. She looks, and three peers' lists are read to their ends. Her node is inside its budget right after, the thread is whole, the file's copy is there, and her next look asks three other peers. Then the same with discussion under its half: one copy goes for three peers, and one for three replies of one pull |

In the harness (`osp-sim`): the little-room small world asserts the judge's mark as amended, and that at least one thread there fell back.

#### As built (2026-12-29)

Built in one change, with one migration. The protocol (`osp/community/0`) is as it was. What the app is sent changes: the node's answer about a thread (`ThreadReading`) and its answer to a look (`CommunityThreadOpened`).

**Readings, where the amendment left the how to the code.**

- **The entry is written by `let_go_for_room`,** the one function every reply that goes for room passes through: the round's fit, room for another reply, room for the owner's own, and an older opened reply's place. A reply that goes with a closure passes through another, and leaves none.
- **An entry ends by a trigger on the table it's about.** A reply stored again ends its entry in the statement that stores it, whatever path stored it. A tombstone made under the entry's author's identity ends it; one made under any other identity matches nothing.
- **A thread's row is made the first time a reply of it goes,** not only when its owner opens it. It carries the two marks, when a reply of each part last went, and a count of each part's entries.
- **What a closure hides is worked out when the thread is asked about,** from the entries' dates and the chain as held, with one read of the chain. Nothing is written when a closure arrives.
- **"Found so far" counts the earlier replies the node holds because its owner looked,** as far as it still holds them. It isn't a number kept apart: if such a reply later goes for room the count falls, and the reply is then one the node knows is missing.
- **After a look the node says how many replies came and how many of them it had known were missing.** The second is counted from entries that ended while the look ran. "Found 9 of the 12" is those two numbers and what's still missing.
- **"Found and not kept" still gives both reasons:** "this community's room is full, or they didn't pass your node's checks". The node counts records a page named that it didn't keep, and doesn't keep why for each.
- **The peers' bound is kept twice:** when a list is read to its end, before the peer is added, against discussion's half as the round last gave it; and by every round. The entries' bound is kept in the transaction that writes each entry, and by every round, which matters when the owner lowers the community's room.
- **The room a reply makes by going is its bytes less its entry's 160.** The entry is counted in the room the reply left, so the store reports that much less as freed, and as much more when a thread falls back and its entries go with it. What it says went is what discussion's total fell by, to the byte. The first build reported the reply's whole bytes: a node with 200,000 bytes for a community then stood 7,991 over after two pulls, 160 for each reply it had let go, which the whole suite's `community_reply_room` caught. The consequence is the allocation's cost and not a new rule: while a community's entries are inside their tenth, making room for a reply takes more than one reply of its size, so a node short of room holds up to a tenth less talk than before. Six older tests of the store and two with real nodes had rooms measured to the byte for one reply out for one in, and state the entry's room now. A tombstone made when a reply its author took back goes for room is counted as before, by the round.
- **The rows of `community_threads_read` themselves aren't counted in discussion's room,** as before. There is at most one for a thread a reply went from or the owner opened, and they go with the community's records.
- **Choosing the thread that falls back reads the community's threads that hold entries of that part,** once for each thread that falls back. It happens only past an allocation. A round's upkeep reads the kept totals and nothing else: the same steps with no entry and with both allocations full.

**What the app is sent.**

| Field | What it carries |
| --- | --- |
| `missing` | Replies the node let go for room and doesn't hold again, those a closure hides left out |
| `earlier` | The thread began at or before the date the node keeps replies since |
| `found` | Earlier replies here because the owner looked |
| `members_uncertain`, `newcomers_uncertain` | That part of the thread fell back |
| `replies`, `recovered` (answer to a look) | Replies the look brought, and how many of them had been counted as missing |

`part_unkept` is gone. Every field is a count, a date or a yes or no about replies: none names or counts a node.

**Found by the harness's small world, and corrected in the judge.** A reply its author had taken back, let go for room, leaves a tombstone and no entry, as point 1 has it. In a node with little room the tombstone can go for room too, and then the node knows nothing of the reply and says nothing, which is right: there's nothing to get back. The judge counted such a reply as one the node should have said was missing. It was seen once, in one of six runs of the little-room small world, on a thread that hadn't fallen back; the same pattern was then found in every kept run, three to ten times in each, hidden where the thread had fallen back. The node's log (simulator only) now says when a reply went with its author's delete held, and the judge takes that only where the world's records hold a delete of that reply signed by its author by then. The run that missed wasn't kept, so that this was its cause is likely and not shown.

**Limits it adds to [the amendment's](#limits-it-leaves-1).**

- **An older app reads the new answer without its counts.** It shows the date the node keeps replies since and nothing about missing replies until 6.6 builds the screen.
- **A node's first rounds after the migration warn more than before,** for every thread a reply had gone from. That's the conservative carrying-over the maintainer asked for.

**Tests, by name.** In the store: `replies_a_node_let_go_stay_known_missing_whatever_a_peers_list_held` (Jan's 48, 31 and 17), `a_reply_let_go_for_room_leaves_an_entry_and_one_taken_back_or_closed_out_leaves_none`, `a_missing_reply_held_again_is_missing_no_more_however_it_came`, `only_its_authors_signed_delete_ends_what_a_node_knows_is_missing`, `earlier_replies_found_are_counted_and_no_list_read_whole_settles_a_thread`, `a_closure_hides_a_missing_reply_without_ending_what_the_node_knows`, `past_their_allocation_threads_fall_back_in_order_and_stay_fallen_back` (with 8,000 going at once), `a_flood_of_newcomers_entries_erases_nothing_known_of_members_replies` (both ways round), `the_peers_a_thread_remembers_are_counted_and_the_oldest_opened_forgets_first`, `a_peer_remembered_on_a_full_node_takes_its_room_as_an_older_reply_does`, `a_peer_never_lets_todays_talk_go_past_the_opened_replies_half`, `a_pause_forgets_what_was_let_go_with_everything_else`, `a_reply_that_goes_makes_its_room_less_its_entrys`, `a_rounds_upkeep_costs_the_same_with_no_entries_and_with_both_allocations_full`, and the migration's `a_thread_that_let_replies_go_before_is_carried_over_as_fallen_back_for_both_parts`. The order of asking: `a_look_reads_on_first_then_asks_peers_not_yet_read_then_the_one_read_longest_ago`, with 17 peers. With real nodes: `tests/community_thread_missing.rs` (Alice, Bob and Jo; Jan's node with little room; three peers that mislead; what the owner is shown), `tests/community_thread_full_budget.rs` (a node with not a byte free), and `tests/community_thread_opened.rs`, amended. The words an owner reads: `a_threads_lines_tell_known_missing_from_uncertain_and_never_say_complete` (`osp-cli`). In the harness: the little-room small world holds the mark as amended and has threads that fell back, and two planted changes hold the judge to the taken-back rule both ways.

#### Corrected on review: a look on a full node

The review asked for one more check: remembered peers with the budget full. In `tests/community_thread_full_budget.rs` Jan's node gets a budget of exactly what it holds, and she looks for more of a thread. The check found two things wrong, each shown on the code as it was before its correction. The first was this change's own. The second has been in the node since 6.2, and [has a section of its own](#found-by-a-check-on-a-full-node-a-copy-went-for-every-reply-of-a-pull-2026-12-29).

**What a thread remembers of its peers was written past the budget.** It was counted once it was there, and nothing had made room for it.

- Jan's node held 199,048 bytes of 199,048. She looked, and three peers' lists were read to their ends. Her node then held 96 bytes too many, until its next round made that room: by an older reply of another thread with discussion past its half, by a file's copy with it under.
- **Now a peer's bytes pass the budget's gate as a record's do, and the store makes their room as it writes them** (point 5). Her node is inside its budget right after the look.
- **No reply of the thread she's looking in goes for a peer.** The first form of this correction let one go, on a node that held only that thread: she looked for more, and a reply she had went missing.
- A reply that comes in a look still takes the place of the oldest older one, the same thread's too. That's 6.4's rule, and unchanged.

### Found by a check on a full node: a copy went for every reply of a pull (2026-12-29)

**Status:** found by the review's check of [remembered peers on a full node](#corrected-on-review-a-look-on-a-full-node), and corrected in the same change (#650). It has been in the node since [6.2](#62-replies-2026-12-27).

While discussion holds less than its half and no room is free, a file's copy gives way to a reply (6.0d). A copy is much larger than a reply, so what one leaves is room for the replies that come after it. The node didn't count it so. What's free for discussion is worked out from what the community holds, and that figure didn't fall when a copy went, until the next round read it again. So each further reply of the pull found nothing free, and another copy went for it.

| | Before | Now |
| --- | --- | --- |
| Three replies in one pull, on a node with six copies and not a byte free | Three copies went. The node then counted 359,266 bytes of a budget of 503,357 | One copy goes |

**In the exploratory round's saved logs** it shows on nodes whose budget was full.

- In world A 335 copies went for replies in 45 days. 74 times, two to four of them went within three seconds on one node. In 73 of those the first copy alone left more room than all the replies that came could fill at a reply's largest size. The copies past the first were 99, 104 MiB.
- In the little-room copy, Xan's node, about ten hours after it joined, let 57 copies go in a fifth of a second, 60 MB, as 64 replies came.
- In the other worlds no copy went for a reply. Every mark for files was met with this in place, and those readings stay as they are.

**What went were copies,** which other nodes hold and a node may fetch again. No reply, no other record and no file its author keeps went for it. What it cost was the traffic to fetch copies back, and fewer copies about in the meantime.

**The correction.** What a community holds (`RecordRoom::held`) now moves with the budget left, by every record and copy that comes or goes between two rounds. Which copy goes, when one goes and how much discussion may hold are as they were.

**Tests:** `what_a_copy_leaves_is_free_for_the_talk_that_comes_next` (the budget), and the last part of `tests/community_thread_full_budget.rs` with real nodes.

### Found by stage 6.5's tests: a wanted file never got talk's room (2026-12-27)

**Status:** the correction was approved by the maintainer after an external review on 2026-12-28, and merged.

6.0d says: "When a wanted file doesn't fit and discussion holds more than half, discussion's oldest tips go, down to half." The store's tests hold that rule. [6.2's limits](#limits-it-leaves) said no node test had a file want the room. The third of [stage 6.5's five tests](../testing/p12-threads.md#order-of-work) is that test, and on a real node the rule didn't work.

**What happened,** reproduced with real nodes on main at 45e4bc3. Jo's node has room for 800,000 bytes. Alice, Kim and Jimmy say 637,000 bytes under one post, which is 240,000 past discussion's half, and no file is there to want the room. Gail then posts a note with a file of 300,000 bytes.

1. Jo's node hears of the file and has 155,000 bytes free. The file is passed over for room.
2. At the start of its next round the node lets its 28 oldest replies go for the file, as the rule says.
3. In the same pass it sees that the community has free room and that its horizon was moved forward for lack of room. It takes that as room given back, moves the horizon to where it was, and starts its lists of discussion again.
4. The round's pull fetches the 28 replies again.
5. The file is passed over for room again.

That repeated every round: 28 replies let go and fetched again every 3 minutes, and the file never came. With a second and a third file wanted it was 46 and 47 replies a round.

**The cause** is in what a node counts as room for discussion, in two places (`refresh_record_rooms` and `gate` in `community_budget.rs`):

- **Room a wanted file is waiting for was counted as free for discussion.** The horizon went back into it, and a new reply that arrived in the round took it. With people still talking, a new reply or two each round is enough to keep a file out even where nothing is fetched again.
- **A copy's place was counted as room for discussion's horizon to go back into,** though past its half discussion may not take a copy's place. So a node that held any file, with discussion at its half and its horizon moved forward, fetched its older replies again each round and let them go one by one. This one showed once the first was corrected. It wasn't run apart on main.

**The correction.** One rule, used in both places: of the room nothing holds, discussion may take what no file the community would fetch is waiting for; and its own side of the split is its own whatever files want (`RecordRoom::free_for_talk`). The budget now tells each community's room how many bytes of files it would fetch and doesn't hold (`Share::lacks`). Nothing else changes: when replies go for a file, which go, and how a file is picked and fetched are as they were.

**What a node does now,** in the same scenario (`osp-node/tests/community_file_and_talk.rs`):

- A file of 390,000 bytes is passed over once, in the round the node hears of it. In the next round the oldest replies go for it, down to half, and the file is fetched. Another round changes nothing.
- Kim goes on talking. Her new reply takes the oldest reply's place, not the file's.
- A second, smaller file comes while discussion is at its half. No reply goes for it: it takes the first file's place, as a new file takes the copy used least lately.
- The files then hold less than their half and none is waiting, so discussion may use the room: the horizon goes back and the replies that went are fetched again, once.
- Throughout: the community isn't paused or out of date, the thread's placement is where it was, and Jo's own reply and the newest replies are kept.

A unit test holds the rule's cases (`discussion_takes_free_room_no_wanted_file_waits_for`).

**How far it reached.** Only a node on which a community's discussion is more than half of that community's room. With the default budget of 10 GiB a busy community's month of talk is a few megabytes, so an ordinary node doesn't get there. A node with a very small budget does, and so would stage 6.5's world with little room, which is built to.

**A limit it leaves.** A file that is wanted and can't be fetched, for a week at most, keeps discussion from growing past its half for as long as it's wanted. Before, the node took the room back and let it go again every round.

**The order in which a file gets its room, kept for the prototype (the maintainer, 2026-12-28).** When a wanted file doesn't fit and the community holds a copy that may go, the copy goes for it at once, in the round the file is picked (ADR 0047's turnover), and discussion isn't asked. Discussion past its half gives way only at the next round's start, so only where no copy could go. On a node where talk filled the room first, each new file therefore takes the last one's place, and the files don't grow to their half while discussion holds more than its own. 6.0d's sentence can be read to ask for the other order: discussion's part past half first, then copies.

The maintainer's decision: "Retain the existing file replacement order for the prototype and report its consequences during validation." So the order stays as built, and stage 6.5's world with little room reports how much of their half the files hold. The other order would put discussion inside distribution's choice of what to fetch, which stage 4.6 measured; it stays a bounded change in `community_distribution.rs` if validation shows it matters.

### Room, clarified, and what a flood on a small node found (2026-12-28)

**Status:** the rule is the maintainer's, given after an external review on 2026-12-28. The corrections are built and brought forward for review in [#642](https://github.com/Jayotis/open-social-p2p/pull/642). They aren't merged.

Stage 6.5's fourth test ([the flood](../testing/p12-threads.md#found-by-test-4-a-flood-on-a-small-full-node)) and the harness's world with little room found a node doing things 6.0d says don't happen, all on a node whose room for a community is small and nearly full of members' talk. The maintainer clarified the rule and authorized the corrections: "The objective is bounded storage and network work, forward progress, and recovery when room genuinely becomes available. Preserve default storage limits."

#### The rule, sentence by sentence

Jo's node carries Gardeners. Alice, Kim and Jimmy are members. Ned and Nora are newcomers. Mallory floods.

1. **"Newcomers are guaranteed their tenth of discussion's half."** While newcomers hold less than a tenth of discussion's half on Jo's node, Ned's reply is taken, whatever else holds the room.
2. **"Members may borrow unused space, and newcomers may reclaim that allocation."** Members' talk may fill the tenth while no newcomer wants it. Ned's reply inside the tenth then takes the place of the members' oldest reply.
3. **"Beyond the tenth, newcomers must not displace members or files."** Past the tenth, Ned's reply is taken only into room nothing is using, or in the place of another newcomer's by the level cut. No member's reply goes for it, and no file's copy. What newcomers hold past the tenth is the first to go when a member's reply, the owner's, a file or any other record wants the room.
4. **"Pending discussion records count against the appropriate newcomer allocation."** A reply that waits on Jo's node, for the reply above it, for its author's declaration or for a voucher, counts against the newcomers' tenth while it waits, whoever signed it: nothing has shown yet whose it is. In the level cut it counts as its signer's. It was counted in the community's room and in nobody's part.
5. **"The owner's own replies remain protected."** Jo's own replies never go, for anything. Neither do the replies above one of hers: a reply is held with the one it's under, so Kim's reply that Jo answered stays as long as Jo's answer does. The budget no longer counts the room of either as room discussion could give.

Default limits are as they were: the split at half, the tenth, 200 waiting records a community, 20 minutes of waiting, 10 pages a pull, the days' limits.

#### Was the member's reply that went for a while a violation?

Yes. With the whole flood, Jo's node held 119 of the members' 120 replies in 5 of 16 rounds, and the missing one came back from Alice's node about a quarter of an hour later.

What happened: the flood's replies waited on Jo's node, up to 164 at a time, and each was counted 21 bytes larger as it waited than the room that had been taken for it. That put the community 2,667 bytes over its room. A round fits a community to its room, and asked discussion for those bytes. Discussion's answer didn't count what waited as the newcomers', so a member's oldest reply could be the one to go.

At that moment what waited was more than three times the newcomers' tenth. Under sentence 4 it is the newcomers', and under sentence 3 it goes before any member's reply. So a member's reply went for newcomers' records past their tenth, which the rule forbids.

A member's oldest reply going for Ned's reply *inside* the tenth is not a violation: that is sentence 2.

#### What was wrong, and what is corrected

Each cause was shown by a test that fails on the code as it was, before the code was changed.

| What was wrong | Shown by | Corrected |
| --- | --- | --- |
| **Storage accounting.** A waiting reply's words were counted as they are written out to wait, a few bytes more than the room taken for them | `what_waits_takes_the_bytes_its_room_was_made_for` | It takes what was reserved, to the byte |
| **What waits was in nobody's part.** It didn't count against the tenth, and a member's reply went before it did | `what_waits_past_the_newcomers_tenth_goes_before_a_members_reply` | It counts against the tenth and goes first, the last to come first: for a member's reply, the owner's, and the round's fit |
| **Declaration classification.** A newcomer's declaration is filed with membership's records. One that found no room marked the community "behind", and every peer's list was read from the start | The flood test, a tenth of the flood: behind in 4 of 20 rounds | A peer's declaration is settled as discussion's. It marks nothing |
| **A declaration with no room left its reply waiting.** The reply held its sender's list for 20 minutes, and everything listed after it was fetched again every round | `a_reply_goes_at_once_when_its_declaration_finds_no_room`, `a_declaration_takes_the_room_of_its_authors_last_waiting_reply` | The declaration takes the place of its author's last reply to come that waits for it. If that would leave none, they go with it at once |
| **The level cut stopped at a newcomer with nothing that could go,** such as one whose replies were all answered, and counted only replies already stored | `the_level_cut_passes_a_newcomer_whose_replies_cant_go`, `the_level_cut_counts_what_waits` | It passes such a holder and asks the next, and counts what waits with what's held, by who signed it |
| **Repeated fetching.** A list isn't read past a record that waits. Everything after it was fetched and refused again each round: 23,888 fetches for 1,630 reactions on offer | The flood test, a tenth of the flood: still fetching 622 a round in the twentieth round | The node notes how far a list was tried. A waiting reply whose path came whole and was refused goes at once, and a path isn't fetched twice in one pull. 2,110 fetches for 1,630 on offer, and about 16,550 for 16,300 |
| **Horizon oscillation.** When lack of room pushes the horizon forward, the node goes back for what went once a tenth of the community's room is free. On a small room a tenth is less than one reply: every round the node listed everything again and fetched an older reply back, which took a newer one's place | `community_little_room`, first part: on main, after one round Jo's node held the tenth and the twelfth of twelve replies, not the newest two | The node keeps the bytes that went, were refused or were passed by for room, and goes back only when that much is free |
| **Protected owner space.** The budget counted the owner's own replies as room discussion could give. A node full of them fetched replies it could hold none of | `community_little_room`, second part: on main, three fetched with no room for any | Her own are counted apart. Others' replies are passed by without being fetched, noted, and come when she raises her budget |
| **What the owner answered was counted as room too,** and so were the declarations held as evidence, the tombstones and the deletes: none of them goes for another record. A note was fetched on that room and admitted, the store couldn't make the room, and the community was marked "behind" | `what_could_go_leaves_out_the_replies_above_the_owners`, `no_record_counts_on_the_room_of_talk_that_stays`; `community_little_room`, fourth part: 75 fetches in 5 rounds for 5 records that nothing could go for | The replies above one of the owner's are marked, and their bytes kept. A record counts on the replies that could go and on what waits past the tenth, and on nothing else. The same count says when a community is full for its other records, and when there's room again |
| **"Room again" started discussion's lists over.** A community that's behind starts every list over once a tenth of its room could be made. With the overcount above that was every round, and discussion's lists were among them: each reply refused for room was fetched again from every peer, every round | The same part of the test; in the harness's world with little room, one reply was fetched about 70 times in a day by one node | Catching up starts the other lists over and leaves discussion's. Discussion is listed again by its own rule, once what was short is free |
| **What was refused was counted once for each peer that offered it.** Every peer's list offers the same replies, and each is tried once from each. With three peers the node waited for three times the room before it went back; refetched every round, the count never stopped growing (8.8 MB to be free in a room of 71 KB, on one node of the harness's world) | The same part, its last stage, with the count added up over lists: Jimmy's six replies never came, with room for all of them | It's counted against the list that offered it. What has to be free is the most any one list counted |
| **A community that stayed behind started its lists over every round.** A record with no room marks its community behind, and once a tenth of the room could be made every list starts over. Some records still find none: one larger than all that could go for it, and one that has to wait for what it names (a placement for its receipts, a withdrawal for its placement), which waits only in room that's free and makes nothing give way. Each was fetched and refused again, every round | `community_little_room`, fifth part: a note fetched in each of 8 rounds; in the harness's world with little room, one node fetched one withdrawal 38 times in a day | Its lists start over again only when there's a tenth of its room more than the least it has had since they last did |
| **The room it had tried was forgotten when the round that tried didn't meet the record again.** That round ends with the community not behind. When the record is met rounds later, from a peer that round didn't pull from, the lists started over once more, at every such meeting | The same part, last stages: a second note that only Kim's node lists, fetched at each of 4 meetings | The room last tried with is kept whether or not the community is behind, and follows the room down |
| **A reply went for its own answer.** Until a node holds an answer to it, a reply is a tip like any other, and the oldest tips go first. In a full room Kim's reply went to make room for Bob's answer to it, and the answer was then held with nothing above it, against 6.0c. A peer offered the answer asked for the reply above it and got nothing | `a_reply_never_takes_the_room_of_the_one_its_under`; in the harness's world with little room, Alice's node let a reply go and stored its answer 3 ms later, and Jo's node asked her for the reply a round after | The reply one coming in is under doesn't go for it, nor for it to wait. Another tip goes, and with none the answer finds no room |

Three totals are kept by triggers, as [ADR 0052](0052-rounds-dont-read-history.md) asks: the bytes that wait, the bytes of the owner's own replies, and the bytes of the replies above hers. The mark on those is made by one walk up the path when she writes a reply, and taken off by one when a reply of hers goes. One migration adds them, with a column on each list's cursor for what that list offered and was refused.

#### What a node does now

- **In the flood test** (`osp-node/tests/community_flood.rs`), after every round: no member's reply is away, the community is within its room, and it isn't marked behind. The list ends in 3 rounds with a tenth of the flood and in 8 with all of it. The four known exceptions are ordinary assertions.
- **With little room** (`osp-node/tests/community_little_room.rs`): rounds with nothing new fetch nothing. A new reply still comes, in the oldest's place. Given room for everything, the node fetches what went, once.
- **Full of the owner's own replies:** Kim's replies are passed by, the community isn't marked behind, and they come when Jo raises her budget.
- **Full of what the owner answered:** Jo answered Kim's three replies, and the room is full. Gail's note and Jimmy's replies, offered by three nodes, aren't fetched, round after round. The community is behind, which is true: a record of its other records was passed over, and Jo is told it wants more room. With room for half a reply, each new reply is fetched once from each list and no more. With room for all of it, the note and Jimmy's six replies come, each once.
- **A record larger than all that could go:** it's fetched, refused, and the community is behind. Its lists start over once, as talk could give way, and it's refused again. Then nothing is fetched for it, while talk goes on in the same room. When Jo gives it room, it comes.
- **Newcomers' tenth, on a node's own budget:** with the room full of members' talk, Ned's first reply takes the members' oldest reply's place. Nora's replies take the place of Ned's last, until she holds as much as he does. After that no member's reply goes for theirs, and no file's copy. When a file or a member wants room, they keep what they hold of their tenth.

#### Readings, where the rule left the how to the code

These are the developer's. The maintainer accepted them for the prototype after the external review of 2026-12-28.

- **What waits goes the last to come first.** It hasn't been shown, and its sender's list offers it again.
- **A recognized member's reply that waits is still counted as a newcomer's while it waits.** Kim's first reply on Jo's node comes before her declaration and waits for it. If the newcomers' tenth is full of newcomers' records it finds no room, though Kim is a member. The room it wanted is noted, so it comes when that much is free. Counting it as a member's from the start would mean trusting who signed it before its basis is checked; the question is open.
- **What has to be free before the node goes back** is everything that went since the horizon was pushed, plus what was refused or passed by. A member's reply refused for room counts by its size. One passed by unfetched counts as 1 KiB, as a list gives no sizes. A newcomer's counts for nothing: it is owed no room past the tenth.
- **The owner is passed in the level cut,** not a stop: her replies can't go, and the next holder is asked.
- **The owner's replies are marked as hers when they're stored.** A database from before the mark gets it in one pass as the node starts, and the replies above hers get theirs in the same pass.
- **A node whose room is full of what stays is behind, and says so.** Jo's own replies, what they answer, the evidence and the community's other records fill her room: the next note is passed over. That isn't a fault of the node's, and nothing is fetched for it until she raises her budget or something goes.
- **The deletes discussion holds count as staying.** A delete goes only with the reply it deletes, and which of them could go isn't kept as a total. So a node counts on no room that isn't there, and on up to its deletes' bytes less than there is.
- **An answer never displaces what it answers.** In a room where the only reply that could go is the one an answer is under, the answer finds no room and is counted as refused, like any member's reply with no room. It comes when there's room for both.
- **A community that's behind is tried again with more room, not after a time.** The room it last tried with is kept while the node runs, whether or not the community is behind, and the least it has had since. A tenth of its room more than that starts the lists of a community that's behind over. After a restart the node tries once more. A timed retry would fetch the same record again with nothing changed.
- **What was refused is the most one list counted,** not each reply once by its ID, which would take a table of what was refused. Two peers whose lists offer different replies make the figure too small, and the node then goes back once early, finds what doesn't fit and notes it again.

#### Limits it leaves

- **Going back is all or nothing.** A node that let 300 KB of talk go and gets 100 KB of room fetches none of it back: lists are read oldest first, so what came back would take the place of newer replies. A node short of room for months counts everything that went in that time, though only the last 30 days could come back.
- **One early return.** Replies passed by unfetched count as 1 KiB each, so the node can go back once before they fit. It then fetches each once, finds no room, notes their real sizes, and stays.
- **Declarations kept as a reply's evidence count in discussion, not against the tenth.** A newcomer's declaration is about as large as a reaction. Many newcomers with one reaction each can hold about as much again in declarations, in room members' replies gave up while the newcomers were inside their tenth.
- **A chain that can't be read within a pull's pages waits its 20 minutes.** Ten pages of a path are read again each round until it does. Nothing is fetched.
- **A record passed over waits for a tenth more room,** as a community that's behind waits for a tenth of its room before its lists start over ([ADR 0047 §4.5](0047-community-subscriptions-and-hosting.md#45-one-budget)). If 5 KB comes free and the record needed 4, it isn't fetched until a tenth more than at the last try could be made. After the review of 2026-12-28 this stays as built for the prototype, recorded as a known limitation: recovery can be delayed when there is room enough for the record itself and less than that tenth.
- **A record that waits for what it names never makes talk give way.** A placement that isn't proved yet, on a node with no free room for it, is passed over though members' replies could go: it isn't checked, and what isn't checked displaces nothing. The node is behind until there's free room or the placement's receipts come.
- **The order in which a file gets its room** is [as built](#found-by-stage-65s-tests-a-wanted-file-never-got-talks-room-2026-12-27), kept for the prototype.

### A day's two counts (2026-12-29)

**Accepted by the maintainer after the external review (2026-12-29), and merged (#645).** On what counts among the ten: "The newcomer limit includes both unvouched emoji and vouched newcomer text."

**What was found.** The exploratory round of stage 6.5 ran a community for 45 days. At its end two nodes that had joined late lacked four replies every other node held. Pam was vouched on day 2, wrote five replies on day 3 as a vouched newcomer, became a recognized member that day and wrote nine more. The nodes that were there took all fourteen as they were written. Xan's node joined on day 32 and was listed them in another order: it held ten of Pam's day when two of her vouched replies came, and didn't hold them. A reply by Kim under one of the two could then never be stored there.

**Why.** 6.0e gave one limit for each kind of author, "100 replies from a recognized member, 10 from anyone else", and the code counted every reply held for the day against the limit of the reply that was coming in. A day in which its author's standing changed had two limits and one count. Which replies fit depended on which came first, so the claim beside the rule, that every node holds the same replies of an honest author, didn't hold on such a day.

**Decided by the maintainer on 2026-12-29:** "maximum 100 total replies per identity, community and UTC day, of which no more than 10 may have newcomer standing. Each reply's standing is determined by its verified basis at its signed date. Becoming a member does not reset either counter."

**As built.**

- **Two counts for a day** (`DayHeld` in `osp-proto`): all the replies a node holds from the author for that UTC day, and those among them that don't stand on a member's basis. A reply has a place if fewer than 100 are held and, unless it's a member's, fewer than 10 that aren't. "Newcomer standing" is read as everything short of a recognized member's: a newcomer's emoji and a vouched newcomer's words together, as the ten were before.
- **Each reply is counted as it was judged when it was taken,** which is by its own basis at its own signed date (6.2). What its author stands on now, or stood on in the replies that came first, isn't read.
- **Receiving** (the checking path): the reply's own standing against the two counts. Not held and not refused, as before.
- **Signing:** the owner's node reads what her reply will stand on before it signs, and asks the same question. After ten replies as a newcomer she's told the day is full; once she's a member that day she writes on, to a hundred in all. A member who lapses during a day may still send ten that aren't a member's.
- **Before fetching** (a list's entry): an entry doesn't say what a reply stands on. With a hundred held the reply is passed by. With fewer than ten held that aren't a member's it's fetched. In between only a member's reply has a place, so it's fetched if its author could have signed one that day by what the node holds: a reply of that day held here stood on a member's basis, or they're a recognized member now, or their membership lapsed or was withdrawn after the reply's date. Anyone else's is passed by without a request.
- **Flood protection is as it was.** Mallory's free identities hold ten places a day each and her eleventh costs no request. Nobody holds more than a hundred. A member can't have more than ten replies held that aren't a member's by signing them with a lesser basis.
- **No migration.** Both counts are read from what the node already keeps of each reply: its day and what it stood on.

**For an author who signs within the counts, every order of arrival ends with the same replies held.** Neither count depends on order: a member's reply needs only that fewer than a hundred are held, and the author signed at most a hundred; one that isn't a member's needs also that fewer than ten such are held, and the author signed at most ten.

**Tests.** In `osp-proto`: `a_days_two_counts_dont_depend_on_the_order_of_arrival`. In the store (`db/community_replies.rs`), each asking as a pull asks, the list's check first and then the checking path:

| What | Test |
| --- | --- |
| Ten as a vouched newcomer, a member from noon, twelve more; an answer to one of the ten and an answer to that. Four orders of arrival, one of them with the answers first: the same 24 replies on each node | `a_day_in_which_its_author_becomes_a_member_is_held_whole_in_any_order` |
| Ten and ninety make a hundred in either order; an eleventh that isn't a member's has no place with forty free; nor a hundred-and-first; the next day both start again | `becoming_a_member_starts_neither_of_a_days_counts_over` |
| A member whose voucher runs out at noon: ninety and ten in either order; a node that subscribes after both vouchers ran out, listed the ten first, still asks for the ninety and holds them, and passes by what's dated after the lapse | `a_member_who_lapses_during_a_day_has_one_day_and_not_two` |
| Mallory's forty in a day: ten held, thirty passed by in the list, and not held if sent; a member's hundred-and-first the same | `a_flood_is_held_to_the_days_counts_and_passed_by_in_lists` |

On the simulated network (`community_reply_day.rs`): Jo sends three emoji and seven replies in words and her node signs no eleventh; Kim's node vouches for hers as well and she writes five more that day as a member; a node that subscribes afterwards holds the same sixteen. Thirty days on she writes twelve as a member, the vouchers run out, and her node signs ten emoji and no eleventh.

**Limits it leaves.**

- **A dishonest author's surplus still differs from node to node,** as 6.0e says: the first to arrive within the counts are taken.
- **A node that joins before it has read an author's standing** may pass by her member's replies of a day of which it already holds ten that aren't a member's. It takes them when its lists start over. It needs a day with ten replies before membership and more after, read by a node in its first rounds: not seen, and not built for.
- **A restricted identity** is read as never a member by the list's check, as before.

### Amendment: after a reopening, a node asks for what the reopening lets in (2026-12-29)

**Accepted by the maintainer on 2026-12-29, after the external review of #649,** "subject to the exact ten-minute clock-boundary correction", which is made in [step 2 below](#proposed-one-more-reading-of-each-list-dated-from-the-reopening) and in the tests. **Built on 2026-12-30:** [as built](#as-built-2026-12-30), below. The maintainer asked for the design on 2026-12-29: "Investigate and propose a targeted solution to the excessive discussion-list traffic following thread reopening. Design only."

#### What a node does today, and what it costs

6.3 has it: "When a link lets in replies that were out, it lists the community's discussion again from its horizon, so those it passed by are offered again." As built, a node that stores a reopening forgets its place in every peer's list of that community's discussion. Each list is then read again from its start: every reply the peer holds since the node's horizon, a line each.

Stage 6.5's exploratory round measured it in world A (finding 2 of its report, #647). Film there has 24 nodes, each on nearly every other's list.

| | Discussion's lists received, all nodes together |
| --- | --- |
| An ordinary day | about 50 MiB |
| Day 13, a thread reopened | 301 MiB |
| Day 27, a thread reopened | 389 MiB, and 556 the day after, when two newcomers joined as well |
| Day 41, a thread reopened | 1,544 MiB |

On day 41 that is about 62 MiB a node, where the day's replies come to about 0.4 MiB a node. It grows with what a community said in the last 30 days and with the peers a node lists, and one moderator's act sets it off on every node at once. No bound was passed: no round ran over its 3 minutes.

**What it got back in that run: nothing.** In the logs of all 54 nodes no reply was declined because its thread was closed, and none was let go for a closure. So at none of the four reopenings was there a reply to get back. Each reopening reached every node then in its community within 6 minutes of its signed date, 3 minutes at the median. At day 41's, three replies and deletes in the whole community were dated between 10 minutes before the reopening and the last node's hearing of it.

#### What a reopening can let in

Only replies of the reopened thread dated from the reopening on (6.3: "after a reopening, replies dated from the reopening on are in again"). A node can lack one of them in two ways:

- **It declined the reply.** The reply came while the node held the closure and not yet the reopening. Its author's node had the reopening already, so this takes a reply written in the minutes a reopening needs to get round.
- **It let the reply go.** The closure reached the node after the reopening was signed, and the node let go of everything dated after the closure, the replies dated from the reopening on among them.

Answers to such a reply are dated no earlier than it, so they're dated from the reopening on as well. Nothing dated before the reopening changes, and nothing in any other thread.

#### Proposed: one more reading of each list, dated from the reopening

1. **The node keeps its place in every peer's list.** A reopening no longer starts them over.
2. **It notes a date for the community:** the reopening's signed date, less the 10 minutes a clock may run ahead (6.0e), less one millisecond, and no earlier than its horizon. A peer may have dated a reply up to the whole 10 minutes before its signed date (6.0f).

   *Corrected on review: the millisecond.* Say a thread's reopening is dated 12:00:00.000. A reply signed at exactly 12:00:00.000 is in (6.3: "from the reopening on"). Its author's clock may be exactly 10 minutes ahead of a peer's, the most a node takes, and a peer that stores the reply then dates it 11:50:00.000, by its own clock. A list gives only what is dated **after** the date it's asked with. Asked with 11:50:00.000 it leaves that reply out, and a node that passed it by while the thread was closed never gets it. Asked with 11:49:59.999, it gives it. No reply that is in carries an earlier date: a node checks a reply's signed date and dates it by the same reading of its clock.

3. **It reads each peer's list of discussion once more from its start, asking only for what's dated after that date.** That is `ids` with `since`, the request that exists (6.0f): the peer lists replies dated after it, and deletes of them. The reading stops at the place the node's own cursor for that peer had when the reopening came. Past that place the ordinary cursor goes on as if nothing had happened.
4. **What the list names is treated as in any pull:** fetched if the node lacks it, with the path above it, inside the pull's 10 pages. What it holds is passed by.
5. **What the node keeps for it:** the date, and for each peer how far this reading got and where it ends. One small row a peer, gone when the reading ends. A second reopening meanwhile takes the earlier of the two dates and begins the readings again.

**What it would have cost in world A.** On day 41 a node would have asked each of its 24 peers one question and been listed at most the three records dated in the window, where it was listed about 62 MiB.

**What the peer does.** It answers from the query it has, which reads its list's rows in order and sends the ones dated after the date. So its work is still in proportion to its list, once for each asker and reopening, but it sends a few lines where today it sends them all, a page at a time. Whether that reading needs an index by date is for the implementation to measure, with a scale test in the way of ADR 0052.

**The protocol doesn't change.**

#### What it leaves, and what it could also close

- **A reopening dated far back** lists everything since its date, at most what today's restart lists. A moderator can date one back; that is a [stated limit](#stated-limits) already.
- **A node's work is no longer the same after every reopening.** It depends on how much was said since the reopening's date, which is small whenever the reopening gets round in minutes.
- **Two closures made against each other** ([6.3 as built](#readings-where-63-left-the-how-to-the-code), reported on review and left for the governance stages): where a later-dated closure with a lower ID displaces an earlier one, replies dated between the two are in again and nothing asks for them. The same reading, dated from the first closure, would ask. It isn't proposed here; the mechanism would fit it when that case is decided.

#### Alternatives looked at

| Way | What it costs | Why not first |
| --- | --- | --- |
| **Note each reply declined or let go for a closure, and ask for those by ID at the reopening** | No list is read at all | A new table that needs a bound and a fallback past it. Replies dated into a closed thread cost Mallory nothing, so she can fill it. It would be the next step if the peer's reading above proves to matter |
| **Read the reopened thread's own list from each peer** (`thread`) | In proportion to the thread, whatever its dates | A thread of thousands is read whole from every peer, and what the reopening lets in sits at its end |
| **Go back in each peer's list to where the first reply was declined** | Everything listed since the closure | Needs a place kept for each peer and closed thread, and reads days of lists where the dated reading reads minutes |
| **Leave it** | As measured | It stays inside every bound, and it is the largest cost stage 6 showed |

#### Tests proposed

In the store: a reopening leaves every cursor where it was and notes the date; a second one takes the earlier date; the rows go when the readings end and when the community's records are removed.

With real nodes on the simulated network:

| Test | Holds |
| --- | --- |
| A reply declined is got back | Kim's node holds the closure. Jo's node has the reopening, and he answers; Jimmy answers him. Kim's node is offered both and declines them. The reopening comes: within two rounds her node holds both |
| A reply let go is got back | The closure reaches Kim's node after Jo's answer, dated after the reopening, was stored there. Her node lets it go. The reopening comes, and it's back |
| Nothing older is listed again, the regression | Kim's peers hold 300 replies older than the reopening. After it her node is listed none of them. On the code as it is, it is listed all 300 from each peer |
| A clock ahead, at the boundary | Jo's reply is signed at the reopening's very date by a clock exactly 10 minutes ahead of a peer's, so the peer dated it exactly 10 minutes before the reopening. Kim's node gets it. Asked for without step 2's millisecond, it isn't listed. One signed 5 minutes ahead is got as well |
| The other side of the boundary | A reply a peer dated 10 minutes and 1 millisecond before the reopening isn't listed |
| A reopening dated back | It lists from its date, and no further back than the horizon |
| The ordinary cursor | A reply that arrives at a peer during the reading is listed once, by the ordinary cursor |
| The peer's work | Serving a dated list from a long one, counted in steps (ADR 0052) |

In the harness (`osp-sim`): the formal world reports discussion's lists received on the days a thread is reopened beside an ordinary day's. *(Built 2026-12-30, for every world: [as built](#as-built-2026-12-30).)*

#### As built (2026-12-30)

The five steps above are what the node does, and the protocol is unchanged. The store's part is in `community_reopened.rs`, and the pull's in `community.rs` (`read_reopened`). What the design left to the code:

- **What's kept sits on the cursor's own row:** the date, how far the reading got, how far it was tried, and where it ends. So whatever starts a list over for another reason ends the reading with it: a peer's new epoch, room given back to discussion, the end of a pause, an unsubscription.
- **The reading comes last in a pull,** in what the pull's 10 pages have left after everything new. After a reopening dated far back it can list a great deal, and new talk doesn't wait for it. What doesn't fit goes on at the next pull.
- **It ends at the furthest place the list was tried.** That is the cursor, or a place past it while the cursor waits up to 20 minutes behind a reply that waits. What was declined in between isn't fetched again for the cursor, so a reading that stopped at the cursor would lose it.
- **The horizon is applied as the peer is asked,** since it may have moved on since the reopening came.
- **A page read while a thread was reopened is read again.** What the page passed by was judged by the closure alone. The node counts a community's reopenings, reads the count before anything on a page is judged, and notes how far the page got only if the count is still the same. That happens on the node of the moderator who reopens, and on any node when the reopening is on the page itself. It costs one more request, and the page's lines again. Shown on Alice's node: it passed Gail's reply by for the closure, Alice opened the thread before the page was done with, and without this her node's cursor moved past the reply.
- **What finds no room again isn't counted again.** A node short of room counts what each peer's list offered and it couldn't take, and lists discussion again once that much is free ([Room, clarified](#room-clarified-and-what-a-flood-on-a-small-node-found-2026-12-28)). The reading is offered the newest of that again. It keeps a count of its own, and at its end the larger of the two is the list's. A page that's read again puts the count back to what it was before it. Added together, a reading that refused 300 bytes of the same talk made a node wait for 1,300 bytes of room where 1,000 were owed, and each reopening added its part.
- **A reply that arrives while a list is being read again may be named twice, and is dealt with once.** The design has it listed once. A request can't say where to stop, so where the reading's page has room, the peer goes on past its end and names again what the cursor's page named, a line each. The node leaves whatever is past the end to the cursor.

**The peer's work, measured.** The design left open whether the peer needs an index by date. Asked from the start of its list for what's dated after a date, a peer looked at every reply it holds: 9,358 steps of SQLite's engine behind 200 older replies and 900,358 behind 20,000, to list the same 5. A founder's node keeps everything, so there it would grow for as long as the community lives, once for each asker and reopening. The index by date existed already. A list asked for from its start now begins at the first record dated after the date, and that request takes 531 steps behind either. A newcomer's first request is the same kind of request, so it was measured too: [ADR 0052](0052-rounds-dont-read-history.md#a-list-asked-for-from-a-date-2026-12-30) has the figures and how the place is found. An ordinary pull's request, from near the list's end, takes the 205 steps it took before.

**Tests.** With real nodes, one story in `community_thread_reopened.rs`: Jimmy's node never hears that the thread was closed, and Kim's reads his list and Alice's through endpoints that note each page.

| The design's test | Where in the story |
| --- | --- |
| A reply declined is got back; nothing older is listed again | Kim's node declines Jo's answer and Gail's answer to it. After the reopening it's listed those two once more by Jimmy's node, nothing by Alice's, and none of the 300 by either. It has both |
| A reply let go is got back | The closure and the reopening come in one page after Jo's answer. Her node lets it go, and has it back |
| The ordinary cursor | Jimmy's node lists one record to a page, so the reading takes two pulls. A reply said in between comes first, and each of the seven is listed once |
| A reopening dated back | Gail dates one back four days: listed from its date, and with a later horizon from the horizon |
| A clock ahead, and the other side of the boundary | Jo signs with the reopening's very date, 10 minutes ahead of Jimmy's node: got. Asked with that date less 10 minutes, the list leaves it out. One a millisecond earlier isn't listed. One signed 5 minutes ahead is got |
| *(added)* A thread reopened in the middle of a page | As above, on Alice's own node |

In the store (`community_reopened.rs`): the cursors stay and the date and end are noted; two reopenings are read for together from the earlier date; a page read while a thread was reopened counts for nothing; what a reading or a page read again refuses for room is counted once; whatever starts a list over ends its reading; a list asked for from its start gives the same records as one read whole, on rows made at random; and the peer's work is the same behind 200 older replies and behind 20,000, and for a first page with 2,000 to list and with 20,000.

**In the harness, since (2026-12-30).** The threads judge reports what a node received of discussion's lists on each day a thread was reopened, beside the day after and an ordinary day's, the part that was read once more, and what the reopening let in. [Measured](../testing/p12-threads.md#what-a-reopening-costs-measured-2026-12-30): in world A, from before this amendment, a node received 62 MiB of lists on the day of the last reopening against 1.6 on an ordinary day. In a small pair of runs with the amendment and without it, a node's day with a reopening went from 1,663 KiB to 675, of which 13 were read for the reopening. An event log tells a reply declined because its thread was closed from the others a node doesn't hold, in a simulator's build only.

### Amendment: a newcomer's reply that gave way isn't fetched again while the room is as it was (2026-12-30)

**The aim is the maintainer's (2026-12-29):** "I approve the objective of preventing unnecessary automatic refetching while storage pressure remains unchanged." The design was accepted on 2026-12-30 with six refinements, and approved after the external review with one amendment, to the mark that judges it. **Built the same day, and accepted on review** with every departure from the design named below, and with one part that isn't from the design: [what a list's reply is asked about as](#what-a-lists-reply-is-asked-about-as). The review asked for one correction, to [what an answer with a bad record is worth](#readings-where-the-design-left-the-how-to-the-code). It changes no limit, no default, no record and no request, and adds no table.

#### Why a full node fetched the same replies again

Past their tenth, newcomers' replies give way to each other (6.0d). One that went is still on the lists of the node's peers. Each list offers it once, and nothing on the node remembers it, on purpose (6.0f). So the node fetched it again from the next list. It came in, in the place of the next one, which the list after that offered.

What was missing wasn't memory. Who goes and who comes in were decided by two different orders. For another newcomer's reply, the oldest tip of whoever held the most went; for a member's, the oldest of any newcomer. What came in was anything whose author didn't hold the most, or anything at all in the place of its own author's oldest, whatever the dates of the two. So the reply that went could be the very one to come in next.

In a world of seven nodes with 1 MiB each, two of Mallory's nodes and three test days, 34,519 newcomers' replies came to the nodes. 21,859 of those had come to the same node before, and 16,476 were stored on a node that had stored them before ([measured](../testing/p12-threads.md#what-comes-again-to-a-full-node-2026-12-30)).

#### The rule: one order, asked three times

Jo's node carries Gardeners. Ned and Nora are newcomers, Kim is a member, and Mallory floods under many identities.

1. **Who gives.** Whenever newcomers' talk past their tenth gives way, whether to another newcomer's reply, a member's or any other record, whoever holds the most gives first: a record of theirs that still waits, or else their oldest tip. So when Kim's reply wants room, one of Mallory's ten goes before Ned's only one. Somebody with nothing that may go is passed. Between identities that hold the same, each node decides by a hash keyed with a secret of its own, so nobody can make keys that others' replies go before.
2. **Who comes in.** A newcomer's reply comes in others' place only while they hold more than its author would with it, and never in the place of a newer one of its own author's: by date, then by ID. With the first rule, every exchange then leaves what the node holds better by one order, and what went can't come back while the others stand. *(Corrected 2026-12-31: that's so only where replies all have one size. Since then [each newcomer's horizon](#amendment-each-newcomer-has-a-horizon-2026-12-31) keeps out what went until there was room for it.)*
3. **The store is asked before a fetch.** A list's entry gives a reply's author and date, and the node knows what it holds. So it asks its store whether it would take the smallest reply there is, by that author and with that date ([as built](#what-a-lists-reply-is-asked-about-as): the largest reaction instead). If not, the entry is passed by, for the price of a line. Nothing is written down about the reply. The next list's entry for it is asked about afresh, of what the node holds then.
4. **What a reply needs above it comes with it, or none of it does** ([below](#what-a-reply-needs-above-it)).
5. **Two checks beside it.** A reply its author took back, by a tombstone here, isn't fetched from a list. Where another reply needs it above itself it's still fetched, as a record without its text. And while nothing is free, an entry that gives no author or no date is passed by, in that one peer's list.
6. **With room again, the lists are read again, one peer's a round.** The node notes that newcomers' talk went or was passed by for want of room. Once a tenth of the community's room is free, or newcomers hold a tenth less than their tenth (2 KiB at least, in both), it reads one peer's list from its start each round: the next peer's each time, and each once. What it passed by comes then.

#### What a reply needs above it

A reply is held only with the one it's under (6.0c) and with its author's declaration (6.2). One that comes before those are here lacks them.

- **It takes nobody's place to wait.** With room free it waits in the store, as before. With none, the node keeps it in memory while it reads the page it came on, and fetches what it lacks from the same peer. Then it stores all of it in one transaction: what was missing above it, from the top down, their authors' declarations, and the reply itself. If one of them isn't taken, none is, and nothing has gone for any.
- **Above a newcomer's reply** each takes room as its own author's. It's needed whatever its date, so no newer one of that author's is held against it.
- **Above a member's answer** all of it takes room as the answer does. Say Kim answers Ned, and this node had let Ned's reply go. As a newcomer's it may find no room, and Kim's answer, which has room, can't be held without it. So Ned's comes with hers, and counts with the members' for as long as hers is held, as 6.0d has it once both are here. That room is lent on nobody's word. The answer is here, with its signature and its own basis checked. It reaches up its own line only, by what each reply signed. And what it's lent to is stored with the answer or not at all.
- **What isn't decided yet waits in the store,** in room made for it as for a newcomer's reply, as every waiting record did until now: a reply that names a voucher this node hasn't walked, and one with such a reply above it. A new member's first reply is one. It lends nothing while it waits.

#### What building it changed

The design was followed as approved. Its own tests, and measuring it, found places where it didn't yet do what it's for:

| The design | What was found | As built |
| --- | --- | --- |
| A reply that lacks the one above it waits in the store, in the place of a stored one | If what it waited for then found no room, all of it went and the stored one was gone for nothing. The next list brought that back. A chain of ten on five lists did it at every list (`a_chain_that_went_from_its_tip_is_asked_for_at_most_once_from_each_list`) | It takes nobody's place to wait, and what it needs is stored with it or not at all, for every reply and not only a member's answer |
| The author's holdings are held against the others' | The first reply of someone new brings a declaration, which takes room as well. The store refused the two together where the question had looked at the reply alone, so each such reply was fetched, with its declaration, from every list | The two are counted together, in the question and in the store |
| It's refused if nobody holds more than its author would | Somebody may hold more and have too little to give. That is where a long flood ends up: one identity with one reply more than the others | The question adds up what those who hold more could give |
| The question is asked while newcomers hold their tenth and nothing is free for the smallest reply | With 970 bytes free, and only first replies on offer that need 1,357, nothing was asked and everything was fetched | It's asked of each entry, by what's free and what that author's reply takes |
| The smallest reply is a reaction of one character | The first version took a reply without its text for the smallest, 803 bytes. That one comes with its delete, and takes more | 837 bytes, as the design has it, held by a test |
| Discussion's lists are read again when a flag set by a pass says so | In the design's own case, room given while everything had gone before anything was passed by, nothing set it | What went and what was refused set it too, unless there's room by the same measure already: then the lists would bring back what's refused again, each round |
| A path's replies are each stored by themselves | *(4, above)* | A path of 1,000 is stored in one transaction. Who holds the most is worked out once for it and followed from there. Worked out for each reply it held the database for 68 seconds on a node with 23,000 newcomers' replies; it takes 1.4. *(Since 2026-12-31 it isn't worked out at all: [below](#what-it-costs-a-node))* |

A flood of 16,300 replies listed to one node cost it 17,443 fetches as first built and 2,446 with these changes, and it held as many at the end.

**Found and corrected with it: what a member's answer brought into the members' part stayed there.** 6.0d counts a newcomer's reply with the members' because a member's answer under it is held. When that answer went, or its author took it back, nothing counted the replies above it as newcomers' again. They do now, up to the next one that another member's reply keeps. A member's reply that was taken back keeps nothing by itself, and passes on what a reply under it keeps.

**Also found: letting a reply go read every record of the community's discussion,** to look for its delete. That's older than this change. It's looked up by what it deletes.

#### What a list's reply is asked about as

**This wasn't in the approved design. It was the developer's proposal, and the review accepted it with its price (2026-12-30).** The order in which the store takes and lets go, rules 1 and 2, isn't touched by it.

A list gives no size. By rule 3 the node asks its store about the smallest reply there is, 837 bytes. A reaction takes 845 under a post and 947 under a reply. Say one identity still holds a reply more than the others, and that reply takes 845. For the smallest reply there is that's room enough, so the answer is yes. For a reaction to a reply it isn't, so the store refuses it once it's here. Nothing has changed by that. The next reaction gets the same yes and the same refusal, and so does every other in that list and in the next peer's, and in the same peer's if it offers its list again each round. A flood that has levelled out comes to rest near such a point, because that's where the exchanges end. In the measured world 7,257 replies were fetched and refused by the rules alone, on one node 1,259 in a row with nothing stored between them. In a second world, whose flood nearly fits, more came to the nodes than before the amendment.

So a list's reply is asked about as if it took **1,100 bytes,** a little more than the largest reaction without a basis (1,071), and what would go for it is counted without the entry the node may keep of it. A reaction that's then fetched for another's place is taken, unless one that came with it took that place first.

| Seven nodes with 1 MiB, three test days | Before | The rules alone | With this |
| --- | ---: | ---: | ---: |
| Newcomers' replies that came to a node | 34,519 | 20,026 | 14,357 |
| of them again, and for nothing | 9,385 | 6,875 | 1,708 |
| Fetched and refused | 2,963 | 7,257 | 909 |
| Stored again where there was no room | 5,417 | 0 | 0 |

**The price is a reaction that would just have fitted.** It's passed by, for as long as nothing changes. That leaves less room unused than a reply takes, or somebody with one reply more here than another newcomer who could have had its place. And somebody new is heard, declaration and all, where those who hold two or more can give three between them; by the rules alone two are enough. The nodes held as many of the flood at the end as without it, of as many people.

#### What it costs a node

Asked before a fetch, an entry costs 104 steps of SQLite's engine, whether the node holds 3,500 newcomers' replies or 100,000, by ten identities or a hundred thousand: it reads what its own author holds. Who holds the most is one pass over the newcomers' replies, once for each time what they hold changes. The plan has [the table](../testing/p12-threads.md#what-asking-before-a-fetch-costs-2026-12-30). At 100,000 replies that pass takes a fifth to a third of a second in a build that isn't optimized. Totals kept for each identity, as ADR 0052 has them, would end it, and weren't built first.

**Kept since 2026-12-31.** The formal round's first world showed where this was wrong: "once for each time what they hold changes" is once for each reply, where each takes another's place. A flood of 5,000 reactions took nodes whose room was gone up to 205 seconds in one round, past its 3 minutes. What each newcomer holds is kept now, as the rows change ([ADR 0052](0052-rounds-dont-read-history.md#what-each-newcomer-holds-kept-as-it-changes-2026-12-31)). Who gives, in what order, who gives among equals, and what a reply that goes makes room for are as this amendment has them. In one case they weren't before, which that record names: on a path with an answer that a member had taken back.

#### Readings, where the design left the how to the code

- **"Checked" is the answer's own basis.** Kim may be a member the node knows well: while a voucher her answer names isn't walked here, it lends nothing.
- **An answer with an undecided reply above it counts as undecided.** Its line can't be stored before all of it is decided.
- **A peer that names a path and doesn't send all of it** has its reply passed by in its list, and nothing of the path is stored: a peer holds what's above the replies it lists.
- **A member's answer whose path is longer than a pull may read** waits in the store as before, within its 20 minutes, and the next pull tries again. A newcomer's, with nothing free, is passed by.
- **If a page breaks off,** what's in memory is offered by the list again.
- **A reply still in memory isn't fetched twice in one page,** whichever other reply turns out to need it.
- **A reply stored from memory is work of the peer that sent it** (ADR 0048, 5.1b), as one stored when it comes is, and only if its own basis is a member's (6.0i).
- **An answer with a bad record in it counts for nothing, however late that shows** (corrected 2026-12-30, on the review of this amendment). A reply is checked once what it lacked is here. That may be as its line is stored, in a later pull, or in the round that has walked a voucher it names. What else came in its answer had been credited by then. It's credited now once all of the answer has been checked ([ADR 0048](0048-community-standing-and-sponsorship.md#decided-while-building), 5.1b). That holds for every kind of record that waits, not for replies alone.
- **An opened thread is read whatever the level** (6.4): the owner asked. What finds no room is told to her as found and not kept.
- **After a restart** the lists are read again if newcomers hold their tenth, as the node can't know what it passed by.

#### Limits it leaves

- **A list gives no size.** By the rules alone a reaction may be fetched and refused for being larger than the smallest reply, each time a list offers it. Asked about [as a large reaction](#what-a-lists-reply-is-asked-about-as), that leaves three: a reply of more than 1,100 bytes, which the words of a vouched newcomer can take; a reaction for which only an older one of the same author's could go, and that one is too small; and a reaction offered while newcomers are less than a reply short of their tenth. A node passes nothing by there, as that room is theirs, and the reaction may be a few bytes too large for it. Nothing is stored for any of them.
- **Nor does it say what a reply is under.** A reply whose place could only be that of the one it's under, and a chain that finds no room as a whole, are fetched and refused each time a list offers them. The plan has [the figures](../testing/p12-threads.md#what-comes-again-to-a-full-node-2026-12-30). The review left both for the backlog.
- **A member's reply from before they were a member** is a newcomer's by its basis. The list doesn't say so, and it's asked for as a member's.
- **When everyone holds one reply, somebody new isn't heard** until someone holds more or there's room. That's the limit 6.0d has had: Mallory crowds other newcomers and nobody else. It costs a line now and no fetch.
- **Room is found again one list a round.** A reply that only the last peer of a turn holds comes after as many rounds as the node has peers.
- **Nodes don't agree on who gives** between identities that hold the same. They hold different things already, and nothing compares them.
- **What's undecided can still take a place for nothing.** A reply that names a voucher nobody sends waits its 20 minutes in the place of a newcomer's, as [before](#limits-it-leaves).

#### Tests

In the store (`community_level.rs`, `community_line.rs`, `community_discussion.rs`): the design's first seven and its 7a to 7c, among them one over holdings made at random that holds the question to what the store then does; that a reply takes nobody's place to wait; that a first reply is held with its declaration or takes nothing; that a line leaves nothing if one of it isn't taken; that what a member's answer brought up goes back with it; and that a reaction fetched for another's place is taken however little is free. `community_level_cost.rs` holds that an entry and a reply of a line cost the same beside ten times as much talk.

With real nodes (`community_newcomer_level.rs`):

| Test | Holds |
| --- | --- |
| `a_newcomers_reply_that_went_is_fetched_once_however_many_peers_list_it` | 600 reactions on five peers' lists, room for 230: each comes once, none is stored twice, and rounds after that fetch nothing. Before: 2,084 arrivals and 431 stored more than once. By the rules alone: some 900 arrivals, and none stored twice |
| `a_peer_that_lists_the_flood_again_every_round_costs_lines_and_no_fetch` | Before: a fetch, a store and a reply let go for each line, every round |
| `once_everyone_holds_one_reply_a_new_identitys_first_costs_a_line` | 600 identities with one reply each, on three lists: the second and the third cost no fetch |
| `a_newcomers_first_reply_still_comes_in_a_flood` | Ned is heard within a round |
| `when_room_is_given_one_list_is_read_again_and_what_was_passed_by_comes_once`, `a_flood_that_is_closed_out_leaves_its_room_to_what_was_passed_by_for_it`, `recovery_reads_another_peers_list_each_attempt` | Recovery, by either measure of room, one peer after the other |
| `a_members_answer_under_a_newcomers_reply_that_went_is_held_with_it`, `a_members_answer_that_isnt_held_leaves_nothing_of_its_line`, `a_new_members_answer_waits_for_its_walk_though_what_its_under_has_no_room`, `what_a_new_member_says_and_an_answer_to_it_come_though_nothing_is_free`, `a_members_answer_whose_path_a_pull_cant_read_to_its_end_waits` | What a member's answer lends, and what it doesn't |
| `an_answer_whose_path_doesnt_come_is_offered_again_and_takes_nothing` | A peer that withholds part of a path, and one that breaks off |
| `a_deleted_reply_is_fetched_as_a_parent_without_its_text`, `a_delete_of_a_reply_that_was_passed_by_leaves_a_tombstone_and_the_reply_isnt_fetched_after` | Deletes |
| `a_false_hint_hides_a_reply_in_the_liars_list_only`, `an_entry_without_hints_is_passed_by_in_its_own_peers_list_only` | What a dishonest list can do |
| `a_reply_that_was_in_hand_is_work_unless_its_answer_had_a_bad_record`, `vouchers_that_come_with_a_bad_declaration_are_no_work`, `a_members_reply_that_came_in_a_path_with_a_bad_one_is_no_work` | What counts as work |
| `an_answer_is_no_work_once_a_reply_of_it_in_hand_is_refused`, `an_answer_is_no_work_once_a_reply_of_it_that_waited_is_refused`, `an_answer_is_no_work_until_a_later_pull_decides_a_reply_of_it_that_waits`, `an_answer_is_no_work_until_a_round_decides_a_reply_of_it_that_waits`, `an_answer_is_no_work_until_a_round_decides_what_a_reply_of_it_is_under`, `a_reply_with_somebody_elses_delete_beside_it_is_no_work`, `a_placement_with_somebody_elses_withdrawal_beside_it_is_no_work` | The same where the bad record is refused only later. In each, something a member stands behind came in the same answer and was stored at once. Before, it was credited, in the partner record too |
| `an_opened_thread_is_read_whatever_the_level`, `a_chain_that_went_from_its_tip_is_asked_for_at_most_once_from_each_list` | A look, and the limit held to its bound |

`community_discussion_waits.rs` holds the other end: a record that waits out its 20 minutes isn't refused, and what came with it is credited then, for the day it came.

The harness has a mark for it, "no newcomer's reply that a node let go for room is stored on that node again while the room there is as it was", and counts the traffic apart from it.

### Amendment: each newcomer has a horizon (2026-12-31)

**Status:** accepted in principle by the maintainer on 2026-12-31, after an external review, with two exceptions to be corrected that the draft had named. They're corrected here, for review: [below](#two-exceptions-and-their-correction).

It isn't what had been approved for this finding, on the developer's recommendation: a newcomer's reply would have ranked by how much newer talk of its own author's is here beside it. Building that showed that it would have let a flood push people out, and that some of what went would still have come back ([below](#why-not-by-newer-talk)). This leaves the order as it is.

#### What was found

The formal round on build def4240 stopped on it: 19 of 73,168 newcomers' replies that went for room came back with no room for them since. All were Quin's, on two nodes. Each of those nodes did what rules 1 and 2 of the [amendment of 2026-12-30](#amendment-a-newcomers-reply-that-gave-way-isnt-fetched-again-while-the-room-is-as-it-was-2026-12-30) say. What was wrong is what that record concluded from them.

On Nia's node Quin held the most of any newcomer, 21,292 bytes of words. Each of Mallory's identities held 9,470, in ten reactions. Members wrote, and Quin gave for it:

| What happened | Quin has | Each of Mallory's |
| --- | ---: | ---: |
| Eight of his replies go for members' talk, the oldest first | 21,292 to 9,947 | 9,470 |
| The eighth is a long one, 2,428 bytes | 7,519 | 9,470 |
| A list offers the first of the eight again, 1,337 bytes, where 1,063 are free. With it he'd hold 8,856, less than Mallory's do. It comes, in the place of one of hers | 8,856 | 9,470, and the one who gave 8,523 |
| The list offers the next, and it comes in the place of the one before. And so on, six times | 9,103 | 9,470 |

He gave more than was needed, since what gives is a whole reply. By what each of them holds, a shorter one then has its place again. Where replies all have one size that can't happen, and the amendment of 2026-12-30 was measured with a flood in which they do.

#### The rule

**Once a newcomer's reply went for room, none of its author's that's as old or older comes in another's place before there was room for a reply of its size.** How old one is goes by the date that was signed, then by ID. The room is what was free at some moment since that author's last one went, or what newcomers had left of their tenth.

Members' talk has had a horizon from the start: what went moves it forward, and nothing at or before it is asked for again ([6.0c](#60c-what-a-node-keeps)). Newcomers each have one of their own now.

- **So none that went is taken back before there was room for it.** That holds whatever sizes the replies have, whatever anybody says meanwhile, whoever holds how much, however many newcomers there are, and after a start.
- **The order is as it was.** Who gives, who gives among equals, and who comes in while others hold more: rules 1 and 2 stand. Nothing that was here before is let go for another reason or in another order.
- **What's free is for whichever comes,** as before.
- **Once there was room for it, the order says whether it comes.** One of Quin's took 1,337 bytes, and went. Later a member takes a reply back, and 2,000 are free. Two of Mallory's are offered first and take that room. Quin's may then come in the place of one of hers, if she holds more than he does with it.
- **What Quin says next comes as before.** It's newer than what went.
- **The same before a fetch and when it's stored.** Both ask one function. A list's entry gives no size, so it's asked about [as 1,100 bytes](#what-a-lists-reply-is-asked-about-as), as it is for the order.

Two kinds of reply aren't held against it: what another reply needs above itself, which is taken whatever its date ([above](#what-a-reply-needs-above-it)), and what the owner asks for by opening a thread (6.4).

**Room for its size, and not for any reply.** As first built, a horizon held until there was room for the largest reply there is. Checking that draft showed what it does where room comes in smaller pieces. Mallory's next reactions take each piece as it comes, and what went of Quin's stays out for good. In `room_that_comes_in_pieces_gives_people_their_part_again` Quin begins with 7,519 bytes, and each of Mallory's four identities with 8,450. A member takes twelve long replies back, less than 5,000 bytes are free at any time, and Mallory's list is read first each time. At the end Quin has 16,523 bytes and each of hers 16,055 or 16,900. As first built he still had 7,519, and each of hers 18,590.

#### What a node keeps for it

- **For each newcomer of whom a reply went,** the date and the ID of the newest that did, and which of all that went there was the last of theirs.
- **The most room there was since.** It's noted as each record of discussion comes, in steps of 16 bytes. A note goes once there's as much room later on, so a few say it for everyone, and there are never more than some 590.
- **In memory,** in the same database as what newcomers hold ([ADR 0052](0052-rounds-dont-read-history.md#what-each-newcomer-holds-kept-as-it-changes-2026-12-31)), and undone with a transaction that is.
- **Nothing, once there was room for any reply:** 10 KiB, which is what the largest takes with its author's declaration.
- **Of 4,096 newcomers in a community at most,** up to three quarters of a megabyte. Identities are free, so without a bound a flood could fill a node's memory with them. Past it those with the oldest dates are forgotten, and the newest of these dates then holds for everyone. It's never later than ten minutes ago, so a flood can't hold back what people have just said.
- **A trace of each reply that went while it was dated less than ten minutes ago,** for what no such date can say. [Below](#two-exceptions-and-their-correction).
- **After a start** nobody's own date is known. When a newcomer's reply last went for room is: a thread's row has had it on disk since the [amendment of 2026-12-29](#amendment-what-a-node-says-of-a-thread-it-holds-part-of-2026-12-29). That date holds for everyone then, in the same way.

#### Two exceptions, and their correction

The draft that was reviewed had two cases in which one that went could come back with no room for it since. Both come from a date standing in for what had been forgotten, where the date couldn't be late enough.

1. **More newcomers than are kept.** A flood of thousands of identities goes through a full node in a few minutes. Those who are forgotten are known by one date from then on, and that's ten minutes ago at the latest. So what they had said since then could come back. Of 10,000 identities' replies that went in one minute, or were dated ahead, 6,147 would have.
2. **A reply dated ahead of the node's clock, after a start.** One of Mallory's is dated five minutes ahead. It comes, and goes a minute later. The node starts again. On disk is when it went, and by its own date it's newer than that. So it came back, once for each start.

Holding everyone back to the newest of those dates would have closed both. Then a flood dated ten minutes ahead would keep out, for as long as it goes on, whatever people say. So they're known by themselves instead:

- **A reply that goes leaves a trace** while it's dated less than ten minutes ago or ahead. A trace is eight bits in a table of a fixed size, placed by a hash of the reply's ID (a Bloom filter). Ned was forgotten, and his reply of two minutes ago is offered again: its eight bits are set, so it's held back. What he says next has other bits, and comes as before.
- **A trace is there until the date for everyone says as much.** That date moves on with time, as far as anybody was forgotten. The traces before it go as the next reply does.
- **On disk there are those alone of replies that went before their own date.** That's one small table, `community_traces_ahead`, with a migration. Few replies are dated ahead of a node's clock and go in those minutes, so as a rule it's empty. A start reads it. Each one that goes ahead of its date takes those of earlier dates with it.
- **It takes no more however many go:** some half a megabyte of memory for a community and 0.4 MB on disk at most.
- **It never misses one that went.** It may take another for one that did, where others happen to have set all its eight bits. Then that one waits for room as if it had gone. Of 200,000 replies that hadn't gone, none was taken so where 20,000 had within ten minutes, 24 where 50,000 had, and 1,377 where 100,000 had. Nobody can aim for that: the hash is keyed with a secret of the node's.

| One that went came back with no room for it since | As reviewed | Here |
| --- | ---: | ---: |
| 10,000 identities' replies went in one minute, half of them dated ten minutes ahead | 6,147 | 0 |
| 1,000 histories made at random, in half of which the node keeps three newcomers and no more | 291 | 0 |
| The same histories, in half of which it starts again now and then | 17 | 0 |

The second and the third row each have the other exception corrected. In 2,000 histories more none came back either. In another 2,400 everything that went was written down beside the store, for forty newcomers of whom eight are kept: one that went was looked up 3.5 million times, and known each time. 87,788 times nothing but its trace said so. And none that didn't go was held back but for the dates.

**Found while that was checked, and corrected with it:**

- **That one of its author's went counts after a start as well, and once they were forgotten.** The newer of two of Quin's went, the node started, there was room for one for a moment, and then the older went. By the rule the room before that counts for none of his. It did for the newer one. The other way round, whose date is kept is held by that alone: each time others were forgotten, he lost the room there had been since his last one went.
- **When one last went is written down for a reply that its author had taken back, too.** It wasn't, and after a start that one could have come back. Nor does a clock that's set back write an earlier time over a later one.
- **A clock that's behind as the node starts,** as a small board's may be after a power cut until it has the time from the network. What went later than the clock said was let back from then on. Now it's held back again once the clock is right.
- **The store holds the date that was signed against the horizon,** as the question before a fetch does. It took the time at which a reply came, if that was earlier. So where Quin's clock is eight minutes fast and one of his went, what he said next was fetched and refused, from each list, for eight minutes. Now it comes from the first.
- **Room that was measured before one went isn't room since.** A record's room is measured first and noted as the store looks at the record. If the owner writes in between, one may go for that. The node counts what goes now, sees that one went since, and doesn't note that room. It takes two things on one node within a fraction of a millisecond: of 57,600 measurements with real nodes it was so for none.

#### Why not by newer talk

The order that was approved ranked a newcomer's reply by the bytes of its own author's newer talk that are here beside it. The one with the most would go first, and one would come in only before one that has more. In a model with a fixed set of replies, offered again and again, nothing came back. Two things were missing from that model.

1. **Replies are answered.** Only a reply with none under it may go. At the end of a chain that's most often its author's newest, with no newer talk beside it, so it would go last, however much its author holds.
2. **People go on writing.** When Nora says something new, her older replies all have more newer talk beside them than before. What went of Quin's may rank before one of hers then, and comes back with no room since. That's rarer than by today's order, and the mark is none.

So the order was built in a copy of the store, and held against today's and the horizon there, on the same histories:

| | Today's order | By newer talk | Today's order with the horizon |
| --- | ---: | ---: | ---: |
| Mallory's twenty identities write a chain of 200 reactions a day for three days, three people react beside it, and there's room for 140. What one person has here then | 4,788 bytes | 845 | 4,788 bytes |
| And one of Mallory's | 4,673 bytes | 5,235 | 4,673 bytes |
| 64 histories made at random: replies that came back in another's place with no room for them since | 79 | 8 | 0 |
| In how many of them | 37 | 6 | 0 |

845 bytes is one reaction. `a_flood_in_chains_leaves_people_their_part` holds that from now on, and fails with the order by newer talk.

#### What it costs

- **An older reply that comes late may not come.** If one of Quin's comes to a node for the first time after a newer one of his went there, it isn't taken in another's place, where it was before by what he holds. It comes once there was room for it.
- **How often that would have been.** In the three worlds that the formal rounds stopped on, 175,583 newcomers' replies took another's place. Read from the nodes' logs, their horizons would have held back 31 of those. Each had gone from that node before. For 19 there had been no room since: the ones the round stopped on. For the other 12 there had been, but not since another of their author's went. None was one that the node hadn't had, and none was held back for a start, of which there were 48.
- **A node's work** grows a little and doesn't grow with what's held ([ADR 0052](0052-rounds-dont-read-history.md#what-each-newcomer-holds-kept-as-it-changes-2026-12-31)): 3,191 to 3,271 steps of SQLite's engine for a reply that others go for, where it was 2,860 to 2,914, beside 1,000 replies or 100,000, and the same time to a few hundredths of a millisecond. Where those that go are a flood's of the last minutes it's some 70 more for their traces, and 160 where they're dated ahead of the node's clock. An entry that's asked about before a fetch takes 176 steps where it took 140.

#### Limits it leaves

- **A list gives no size,** and the horizon meets that as [the order does](#limits-it-leaves-3). Words that went take more than the 1,100 bytes they're asked about as. Where there was room for 1,100 since and not for them, they're fetched and refused, once from each list that offers them. And a reaction that went isn't fetched where 1,000 bytes are free, though it would fit.
- **After a start, what was said before one last went** and hasn't come yet waits for room, whoever's it is.
- **Past 4,096 newcomers, an older reply of somebody who was forgotten** may come in another's place for the first time, if it's dated in the last ten to twenty minutes. What went of theirs doesn't.
- **A node's clock that's wrong.** Where it's behind as the node starts, what went later than it says may come back until it's set right. Where it was ahead as one last went, and is right again at a start, the node can't tell that from the first. So what comes only once that time is over, and was said before it, waits for room; what comes until then doesn't. And where it was ahead for a moment while the node runs, a flood past 4,096 newcomers holds back what people said a minute ago, until that time has come.
- **Somebody's clock that was ahead and is set right.** One of theirs went that was dated ahead. What they say until that date, which is ten minutes at most, waits for room.
- **A reply that goes while it waits for its evidence** moves no horizon. It was never stored.
- **The question may say no where the store would have said yes,** in one case that isn't this change's. When a reply at the end of a chain goes, the one it's under may go too. If that's another person's, who holds the most and had nothing that might go until then, the question doesn't count it. So a newcomer's first reply may be refused that would have had a place: 1 of 36,902 that were offered in 120 histories. It was so before, and it's left as it is.
- What [the amendment of 2026-12-30](#limits-it-leaves-3) leaves is as it was.

#### Tests

In the store, `community_level.rs`: `what_went_isnt_taken_back_for_its_author_gave_more_than_was_needed` has the sizes of Nia's node and fails on the code before this, where the first of Quin's comes back; and the flood in chains. `community_horizon.rs`: histories made at random, in which people write words of every length, answer, delete, date some of it ahead, lists offer what was said in any order and what went again, some of it waits, the room grows and shrinks, the node starts again, and in half of them it keeps three newcomers and no more; that what went may come once there was room for exactly its size; room that comes in pieces; the most room since any of 1,000 goings, held against all of it written down; what holds after a start, and where the clock was ahead before it; that a reply dated ahead isn't newer when it comes again; that the room which a waiting record found when it came lifts nothing later; that what's undone is undone here; that what an answer needs and what the owner looks for aren't held back; and the bound, with 5,000 identities, and with 10,000 whose replies went in one minute or are dated ahead.

For [the two exceptions](#two-exceptions-and-their-correction) besides: everything that went written down beside the store, whoever is forgotten, however time goes on and whenever the node starts; that what went before its date isn't taken back after a start; that one its author took back says when one last went as well; that a trace goes as the date for everyone comes to it, to the millisecond; that who's kept is held by their own date and not by a trace; that the node's secret places the traces; that room from before an author's last one went counts for none of theirs; clocks that are ahead or behind, at a start and for a moment; what somebody says next whose clock is fast; room that was measured before one went; and that room for any reply, and a pause, forget it all.

With real nodes, `community_newcomer_level.rs`: `someones_words_that_went_dont_come_back_for_one_too_many_went`. Six of Quin's go on Jo's node, and three more peers list them. Before, eight copies came and five were stored. Now none comes. And `words_that_went_before_their_date_dont_come_back_after_a_start`: the same with Quin's clock five minutes ahead, and Jo's node starts again in between. And `once_there_was_room_for_one_that_went_it_may_come_in_anothers_place`: some comes free for a moment, and one of his has its place again by the order.

What costs a reply the same whatever is held (`community_level_cost.rs`) is held for a flood's replies too now, said just now or dated ahead.

The harness's mark is unchanged, and so is how it's judged. It asks two things of a newcomer's reply that went and comes in another's place. Whether there was room for its size since it went: that's what the horizon now holds, and it counts only the room since its author's last one went. And whether whoever gave held more in all than its author does with it: that's still what decides who gives and who comes in.

## Stated limits

- **Two members who collude with an author can confirm a placement that shouldn't count.** Decision 33 accepted this. It costs two recognized members' keys, and the receipts name them. Two members who share one dishonest node are the same case.
- **Before stage 7.3, a node that joins late can check an old reply or receipt only as far back as some node still keeps the chain behind its vouchers.** Where no node does, the reply isn't shown there: unknown, not invalid (decision 32: "missing proof remains pending"). It's the limit ADR 0048 already has for members' own standing, and founders' nodes are where the chain is kept longest. Roster anchors end it.
- **Enough free identities make newcomers' emoji short-lived.** Every newcomer gets the same small part of the newcomers' room, and Mallory can make that part smaller than one reply. Members' discussion, files and the community's records lose nothing. The way out for a real newcomer is the one the design already has: a node that serves.
- **One voucher is cheaper than two.** Mallory can earn text for an identity with three days of real work for one member's node, and must keep working to keep it. One member who colludes with her, or whose node is taken over, can vouch for as many of her identities as that node will sign for, and each voucher names that member. What those identities then write is still in the newcomers' part, at ten a day.
- **In a quiet community text may open slowly, or not at all.** A voucher needs a member's node to have lacked something on three days. Where members' nodes lack little, a newcomer's node has little to serve them. In the measured run's quiet community the first voucher came after 2.6 days at the median and 3.3 at the most ([6.5](../testing/p12-threads.md#what-else-it-measured)).
- **A recognized member can move a newcomer's chain into the members' part by answering it,** and a hundred a day. It costs a member's standing to do it on purpose, and it displaces members' oldest tips, nothing else. Discipline is stage 10's.
- **A reply can be dated into a closed thread, and a closure can be dated back.** A dishonest author dates a new reply before the closure and every node takes it. What bounds it: the day's limit counts by signed date, so each identity adds at most the rest of its allowance for the days before the closure; a reply can't be dated before the reply it answers, or before the voucher that lets it carry text. A moderator can date a closure back as well, which takes out what was said since that date. Both are accepted for the first implementation. Acting on deliberate abuse of either is stage 10's.
- **Deleted text can come back on a node that let its tombstone go.** A node forgets its oldest tombstones when they pass a tenth of discussion's room. A peer that's out of date, or dishonest, can then bring that text back to it when its thread is fetched again, and it stays until the delete arrives again. This is accepted for development only: closing it belongs to stage 12's history retention, before any public release. A node that never heard of a delete has no protection, as today. And no delete reaches a copy someone made outside the network.
- **Emoji aren't harmless by being emoji.** Flag letters that don't make a flag are drawn as letters in boxes, and some pictographs are letters and signs, so a short word can be spelled in 128 bytes. The maintainer accepts that as the limit of talking in symbols; what a row of them means is for moderation, not for the check. An emoji Unicode adds outside its reserved places isn't taken until the table changes with the protocol.
- **A community with fewer than three recognized members can't confirm a placement.**
- **Someone who reaches a node first with receipts it can't check can keep a member's not-yet-checked receipt from it** ([6.1 as built](#corrected-on-review-receipts-a-node-cant-check-yet)). The node gets the receipt only if another peer offers it later, which isn't promised. Accepted for the prototype (2026-12-26).
- **A reply taken from a node that hasn't heard of its delete isn't passed on by a node that has,** until the signed delete reaches that node again ([6.2 as built](#limits-it-leaves)). The text is never shown there meanwhile.
- **Replies that never complete take newcomers' room on a full node for 20 minutes at a time** ([6.2 as built](#limits-it-leaves)). Members' replies lose nothing: what waits counts against the newcomers' tenth ([Room, clarified](#room-clarified-and-what-a-flood-on-a-small-node-found-2026-12-28)).
- **A full node still fetches some newcomers' replies each time a list offers them and keeps none of them,** since a list gives no size and doesn't say what a reply is under ([amended 2026-12-30](#amendment-a-newcomers-reply-that-gave-way-isnt-fetched-again-while-the-room-is-as-it-was-2026-12-30)).
- **A node goes back for discussion it let go only when all of it fits,** and newcomers' declarations aren't counted against their tenth ([Room, clarified](#limits-it-leaves-1)).
- **A newcomer author's deleted post can come back on a node that never held its placement,** if tombstones made with free identities push its own out of the newcomers' tenth ([6.3 as built](#limits-63-leaves)). A member's post, and any node that holds the placement, aren't exposed to it.
- **A node that has heard nothing of a delete shows the post a peer brings it,** until any peer brings the delete, and a node paused for room forgets what it had checked ([6.3 as built](#what-the-maintainer-asked-to-be-looked-at)). The second is assigned to stage 12.2 with the tombstones' limit above, to be closed before any public release.
- **A visitor sees a community as the one node he reads from holds it.** His node checks who signed each record and what each carries, and not the authors' standing, which it says ([6.4 as built](#decided-what-a-visitors-node-checks)). A lying node can show him signed replies the community never took, or leave records out. It can't change anyone's words, and what it showed him isn't shown as another node's when he reads from one. Accepted for the prototype (2026-12-27).
- **A node whose clock runs more than 10 minutes ahead has its replies passed by** until its clock is right.
- **No node is promised the whole discussion,** and no reply is promised a place on every node (decision 36).

## Consequences

- A community's talk adds no essential record, can't pause it, and can't take its files' room past half or an opened file's protected place.
- A new subscriber can react and answer in emoji on the first day, and writing never earns standing.
- Sync stops listing a community's whole history to newcomers, and stops starting over when a peer lets records go.
- The store gains content kept beside records, a sixth scope, and two requests. `osp/community/0` changes shape, which is fine before a public release.
- Stage 5's sponsorships get the ordering rule they were waiting for, and placements can be enabled.
- Stage 10 gets the shape it needs for hiding and removing: content that stops being served under a record that stays.
- Stage 4.7's app answers gain the facts of 6.0h. Its screens for files are untouched.
