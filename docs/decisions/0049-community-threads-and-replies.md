# ADR 0049: Community threads and nested replies

**Status:** Proposed, revised 2026-12-16 after the maintainer's review of the first draft. The review accepted the direction and asked for nine revisions; this version makes them, and [the table below](#what-the-review-changed) says where. Nothing here is built, and no number in it is measured. The spec for stage 6 of the [P12 build plan](../42-p12-build-plan.md#stage-6--threads-and-nested-replies-docs-25-36-adr-0049). It carries out [Doc 25](../25-p12-5-thread-admission-and-nested-replies.md) and decisions 31 to 40 of [Doc 36](../36-p12-technical-thread-admission-and-replies.md), with **decision 35 amended by the maintainer** ([6.2](#62-replies)): a new subscriber takes part at once with emoji, and with text once a member's node has vouched for theirs. It would amend [ADR 0045](0045-community-records-and-sync.md) (§2.2 to §2.4: a sixth scope, how discussion is listed and fetched, when a new epoch is made), [ADR 0047 §4.5](0047-community-subscriptions-and-hosting.md#45-one-budget) (where discussion sits in the order of room) and [ADR 0048](0048-community-standing-and-sponsorship.md) in two places (what counts as work, and what a used sponsorship keeps). It changes nothing in how files are distributed. [Six choices](#choices-that-remain) remain the maintainer's.

## How to read this record

Stage 6 lets a community talk: an author places a post in a community, and subscribers answer it and each other. The review of 2026-12-16 read the plan against the code and found that the store, the budget and sync were built for records that members write and every node keeps. Replies are written by anyone who subscribes, and no node can keep them all. So this record has two parts.

- **[Foundations](#60-foundations)** (6.0a to 6.0i) are what has to be decided before any stage 6 code: what a node must keep and what may go, how much room talk may take and from whom, what a node holds when it holds part of a discussion, how sync lists it, how deletes keep working, and what earns standing.
- **[The stage's own parts](#61-placements-and-receipts)** (6.1 to 6.6) are the records and rules Doc 42 lists, written on those foundations.

[What changes in the code that exists](#what-changes-in-the-code-that-exists) lists every change to sync, to which records are let in, and to storage, each with the reason for it. No stage 6 code is written before this record is accepted, and none of it is merged before stage 4.6 is.

The aim throughout is to reuse what exists: the checking path, the pending table, pulls, the voucher check, the tombstone table, the budget's order of room. Where something new is needed it's named as new.

People below: **Alice** writes posts, **Kim**, **Bob**, **Jo** and **Jimmy** subscribe, **Mallory** is hostile.

## Context

### What stage 6 must establish

Each is an aim the measured run (6.5) has to test.

1. **Kim can take part at once, and in words once her node has worked for a member's.** She subscribed today and has no standing. Her reactions and emoji replies reach other subscribers while Alice's node and every moderator's node are off. When one recognized member's node has vouched for hers, her text replies are taken everywhere, and nobody approved anything.
2. **Every node shows the same conversation from the same records.** Whatever order they arrived in, and after a restart, a reply sits under the reply it answered, and a closed thread holds the same replies.
3. **What an author deletes is gone, and what answered it stays.** The deleted text or post leaves every node that learns of the delete and doesn't come back there. The replies under it keep their place, through deletion, withdrawal and return.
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

**Two sentences of ADR 0048's rules for keeping vouchers change.** "A voucher is kept while anything in effect depends on it: a valid voucher, a live Writer recognition or a used sponsorship" loses the used sponsorship, and "from stage 6 a placement that names it keeps it the same way" becomes: a placement needs its sponsorship until it's confirmed, and keeps nothing essential.

#### 6.0b Small signed records, and content that can be taken away

Accepted on review, and unchanged. A structure record carries no text. A reply commits to its text with `BLAKE3(salt ‖ text)`, and the text and its 16-byte salt travel beside it. A placement names its post by the post's ID, which is already the hash of the post's signed bytes, and the post travels beside it. A node checks the content against the commitment when it arrives.

This is what makes a deleted reply a real placeholder. When Kim deletes her reply, every node drops the text and the salt, and keeps the record: about 500 bytes that say who wrote it, when, in which thread and under which parent, with her signature. Jo, who subscribes a month later, is given that record and Kim's delete. His node checks both itself: the signature, that the delete is by the record's author, and where the record sits. It never had the text and never needs it. Nothing about a deleted reply is taken on a peer's word, and nothing of the text is left: the salt goes with it, so the hash that remains can't confirm a guess.

The same holds for a post its author deleted or withdrew from the community (6.3), and it's the shape stage 10 needs for hiding and removing: the content stops being served and the thread keeps its shape.

**Content is taken, counted and let go with its record,** except when a delete or withdrawal takes it away alone. A node never keeps text without its record, and never serves a record it holds live without its content.

#### 6.0c What a node keeps

Two rules, accepted on review, give every node a thread it can show whole without making any of it permanent.

- **A node holds a reply only together with its parent,** and so with everything above it up to the top of its thread. Every reply a node holds can be placed, and is checked against the parent it really names. A reply whose parent the node won't take isn't taken either.
- **A node lets a reply go only when it holds no reply to it.** Threads shrink from their tips. What's left is always a thread with its top on.

**Long chains get the ordinary safeguards and nothing more.** One person answering themselves a thousand times is rare, and nothing here is built around it. What applies to it is what applies to every reply: the day's limit per author (6.0e), so a member's chain of a thousand takes ten days and a newcomer's a hundred; its author's part of the room (6.0d); letting go tip first; and a path fetched 100 records a page, at most 10 pages for one reply in a round, with a reply on a longer path waiting in the pending table within its limits. No depth is invalid (decision 34). A reply's ID is the hash of bytes that contain its parent's ID, so a reply can't be its own ancestor and no check for cycles is needed.

**The horizon.** A node doesn't keep a community's whole discussion unless it has the room.

- When Jo subscribes, his node's horizon for the community is 30 days back (provisional, accepted for testing). It asks peers only for replies dated after the horizon. Older replies come only as the context of newer ones, or when Jo opens their thread.
- When discussion needs room (6.0d), the node lets tips go, oldest first, and the horizon moves forward to the date of the newest reply it let go. A reply let go this way isn't asked for again.
- When Jo gives the community more room, the horizon goes back to where the lack of room pushed it from, no further than 30 days before that day, and his node lists discussion from there again.
- Tips in threads the owner never opened go before tips in threads she opened or wrote in. Her own replies never go for room, as her own records never do (ADR 0047, 2026-12-11).

**Older discussion is fetched a page at a time** (6.4). Opening an older thread brings its first 100 records, and reading on brings the next 100, each page only if there's room for it. What comes this way counts as opened.

**A moderator's or founder's node keeps the whole discussion while it has room** (Doc 36, decision 36: "moderators prioritize complete discussion records"). It sets no horizon when it joins and lists discussion from the start, so it's where older threads can be fetched from. Its owner's budget still binds it: when room runs short it follows the same rules as any node, and tells its owner that the community's whole discussion no longer fits. In stage 6 a moderator is a founder, as in stage 5.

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

**Newcomers' replies are sure of a tenth of discussion's half, and of no more** (provisional, accepted for testing). Past its tenth, a newcomer's reply is taken only into room nothing else is using. It never lets a copy or a member's reply go, and it's the first thing to go when anything else wants the room. Inside the tenth, a newcomer's new reply takes the place of the oldest tip of whichever newcomer holds the most there. That's the level cut the budget already uses between communities and between tags: one identity that floods loses its own replies first, and can't take another newcomer's place.

**A reply's part is fixed by what it names.** Its basis (6.2) shows what its author was at its signed date, and that decides its part for as long as it's held. Kim's replies from before she was a member stay in the newcomers' part after she becomes one. Bob's from when he was a member stay in the members' part after he lapses or leaves. Nothing moves when someone's standing changes, so nodes don't differ by when they heard of the change.

**A member's reply is a member's, wherever it sits.** It counts in the members' part and never gives way to a newcomer's. When a member answers a newcomer, the newcomers' replies above that answer, up to the top or to the next member's reply, count with the members' from then on: a node can't keep the member's answer without them (6.0c), and a member chose to answer them. Replies under a member's reply count by their own authors. So welcoming a newcomer never puts a member's words at risk. Mallory can't move her own chain into the members' part by herself; a recognized member has to answer it, which is a [stated limit](#stated-limits).

**Older threads the owner opened take at most half of discussion's room** (provisional), the thread opened least lately going first. It's the same shape as the bound on opened files, for the same reason: what she read last month shouldn't leave no room for what's said today.

**The budget asks, discussion answers.** [Doc 43](../43-p12-community-distribution-as-built.md) asks for a review, before stage 6, of how the budget and standing call into each other, and suggests the direction: "the budget owns making room, and asks each domain what it can let go." Discussion is built that way from the start. It answers three questions: how many bytes it holds, in which part; what it would let go next; and let go of this many bytes. The budget alone decides when. Moving standing's upkeep of the voucher chain behind the same three questions is that review's work, done as its own change before 6.1.

#### 6.0e Limits on what a node takes in

Signing limits don't stop Mallory: her node isn't honest. So **every receiving node enforces the limits below on what it takes in.** They decide what a node **holds**, never whether a reply is **valid**. A reply not taken for a limit is not bad data: it costs its sender no standing, and the node doesn't call it invalid.

- **An emoji reply is at most 128 bytes** (provisional) of emoji and nothing else ([6.2](#62-replies) says how that's checked). Anyone with a declaration may send one.
- **A text reply is at most 4,000 bytes,** as an ordinary reply's (ADR 0028). Text only (Doc 42). Its basis must show that a recognized member's node has vouched for its author's (6.2).
- **Per author, per community, per UTC day by the reply's signed date:** 100 replies from a recognized member, 10 from anyone else, emoji and text together (provisional). The first to arrive are taken. An honest node signs within the same limits, so for an honest author every node holds the same replies. Only a dishonest author's surplus differs from node to node, and replies to the surplus live only where it does.
- **A reply dated more than 10 minutes ahead of the node's clock isn't taken,** so nobody spends tomorrow's allowance today. A reply dated at or before the horizon isn't taken unless it's context or its thread was opened.
- **Which limit applies is read from the reply itself:** its basis, checked at its signed date. It's the same on every node that holds the same records.
- **Deletes aren't counted.** A delete is taken only with the record it deletes (6.0g), so there's never more of them than replies.
- **The pending table's limits stay** (1,000 on the node, 200 a community, 20 minutes).

What this leaves Mallory, with any number of free identities: emoji only, a tenth of discussion's half on each node, where she crowds other newcomers and nobody else.

#### 6.0f Sync for discussion

Sync stays pulls only, every 3 minutes, 10 pages a community and peer. Five things change.

1. **A sixth scope, `discussion`,** for replies and their deletes. It's pulled after content and before discovery. Placements, receipts and sponsorships stay in content, listed in full.
2. **`ids` for discussion takes `since`:** the peer lists only replies dated after it, and deletes of such replies. Kim's node sends its horizon. Each entry gives the record's author and date as well as its ID and kind, so a node passes by what it won't take, over a limit or before its horizon, without fetching it. A flood then costs a node a line of a list for each record it passes by, not a fetch of up to 4,000 bytes.
3. **`get` answers carry content:** for each structure record the peer holds live, its text or post. For a deleted one, its delete instead.
4. **Two new requests.** `path { community, record }` gives the records from `record`'s parent up to the top of its thread, nearest first, at most 100 a page. It replaces asking for a missing parent one level a round. `thread { community, thread, after }` lists one thread's records whatever their date, 100 a page, in the order the peer stored them, so each page can be shown as it comes.
5. **The cursor passes five things and waits for two.** It moves past a record that was stored, refused for good, not taken for a limit, outside the horizon, or still without its evidence when its 20 minutes in the pending table end. It stops before one still waiting or not yet fetched. None of the five marks the community behind.

**A reply nobody can check here is passed, not waited for.** Unknown isn't invalid, and it isn't a reason to stop either. A reply whose evidence a peer can't supply is passed in that peer's list, offered again by the next peer's, and asked for again when its thread is opened. Without this, one such reply would hold up everything after it in a peer's list for good.

**What a list says is a hint, never a fact.** The author and date in a list's entry aren't signed there; only the record is. Three rules keep a dishonest peer from hiding a legitimate record from Kim's node for good.

- **A hint only makes Kim's node pass a record by in that one peer's list.** Nothing is remembered about the record itself, so the next peer's list offers it afresh. A peer that lies in its list gains nothing over one that leaves the record out, which any peer can always do.
- **Counts are of records held and checked.** Bob's limit for the day is counted from Bob's replies on Kim's node, never from entries that say "Bob".
- **A record that comes and doesn't match its entry is bad data from that peer,** as bytes that don't match their hash are (ADR 0047).

What's left is the limit sync has always had: a node whose every peer lies learns nothing true.

**Removals make no new epoch.** All seven places that make one today are removals, and from reading the code none of them needs it:

| Where a new epoch is made today | Proposed |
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

- **A delete of a structure record is fetched together with that record.** The peer holds both, lists both, and sends both. Jo's node checks the delete against the record's author there and then. It stores the record and the delete and never the content.
- **While a node holds the record, it holds the delete with it:** counted as discussion, let go with it, tips first. It isn't essential. Today every delete is; that stays true for every other kind.
- **When a node lets the record go, or never wanted it, it keeps a tombstone:** the record's ID and its author, in the table that exists (`community_tombstones`). If a peer that hasn't heard of the delete offers the record later, its content isn't taken.
- **A delete travels to nodes whose cursors have passed its record,** as now: it gets its own, later place in each node's list.

**A tombstone has no end date.** The first draft ended them after 30 days, which would have let a node that knew of a delete take the deleted text back from a peer that didn't. Instead they're bounded by room: **tombstones take at most a tenth of discussion's room** (provisional), newcomers' tombstones inside the newcomers' part, and past that the oldest go first. Counted at 192 bytes as today, a tenth of 100 MB is about 50,000 of them. Where that protection ends is a [stated limit](#stated-limits).

**A post's own signed delete is carried by any member's node that has it.** Alice deletes a post with the ordinary delete (ADR 0019), which goes to her followers. The community `delete` gains one optional field, `proof`:

```text
delete {
    object,   // the record taken back
    proof,    // absent when the signer wrote that record; otherwise the post's own signed delete
}
```

- **Alice's node** writes a community delete of each placement of the post, signed by her, with no proof. That's the author's own, as today.
- **Any recognized member's node that holds her ordinary delete and a placement of that post** writes a community delete of the placement, signed by its owner, with her signed delete as the proof. It does so by itself, as a node signs receipts. A node takes it when the proof is a valid delete of the placement's post, signed by the identity that signed the placement.
- Either way it's an ordinary community delete from there on: it's listed, fetched, and wins, and one that arrives before its placement follows today's rule (kept when its signer is the founder or a member). A node keeps one delete for a placement, the lowest ID.
- A node that holds Alice's ordinary delete stops showing and serving the post at once, whether or not a community delete has reached it.

**Deletes that arrive before their records** are then four cases, each kept. A delete of another kind (a sponsorship can't be deleted; a fixture note can) keeps ADR 0045's rule. A community delete of a placement, the author's or a carried one: the same rule, and when the placement comes its post is never fetched or shown. An ordinary delete of a post that a node holds when a placement of that post arrives: the same result. A tombstone, then the record with its text from a peer that's out of date: the record is stored, the text never.

**One defect in today's code is closed by this, and needs a test either way.** A delete that arrives before its target from someone who is neither founder nor member is refused, and a refused record is passed for good: that peer's list never offers it again. With only members writing content it can't be refused wrongly today. With subscribers writing it would be, if their deletes were still checked without their targets. They no longer are. A node test will hold the case: Kim, a newcomer, deletes her reply; Jo's node is offered the delete before it has the reply; the text is never shown on Jo's node.

#### 6.0h What the owner is told

The catch-up states of ADR 0047 §4.5 keep their meanings. Discussion adds its own facts and never uses "behind": **history a node chose not to keep is not a community that's out of date.**

| What's true on Jo's node | What he's told | Is it a fault? |
| --- | --- | --- |
| It holds replies from its horizon on | "Keeps replies since 16 November" | No. It's what the node does |
| It let part of a thread go, or never listed its older part | In the thread: "Earlier replies aren't kept on this node", with a way to fetch them | No |
| A moderator's or founder's node can't hold the whole discussion | "This node keeps the community's discussion for others, and it no longer fits" | Not a fault; the owner may want to act |
| It hasn't yet read a peer's list to its end | "Catching up" | No, it passes |
| No peer answers | "Nobody answered just now; still trying" | Not the node's |
| A record the community is checked by found no room | "Out of date: it needs more room" | Yes: the owner has to act |

A node can't know of replies no peer listed to it, so it never says a thread is complete. It says what it holds and since when.

#### 6.0i Work and standing

ADR 0048's rules for work that was requested, needed and checked are kept. Two things are said so they stay true once subscribers write.

- **Writing earns no standing.** A reply, a reaction or a placement is a social contribution. None of them counts toward a voucher, as a record's own author earns nothing for serving it today.
- **Carrying a newcomer's reply, or a declaration, is never a day's work.** Carrying a recognized member's reply is, as carrying any member's record is now. A need that free identities can make for nothing isn't a need the community has. Without this rule Mallory earns standing by serving her own identities' replies to members' nodes ([found while revising](#found-while-revising)).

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

**Receipts are kept with their placement.** A node keeps at most four for one placement, the lowest IDs, with the vouchers each names. They're ordinary records, as the placement is.

### 6.2 Replies

One new kind, in the discussion scope.

```text
reply {
    thread,       // the thread's ID
    parent,       // the reply it answers; absent when it answers the post itself
    declaration,  // its author's participation declaration
    basis,        // absent, or as a voucher's issuer basis: founding, or the author's counted vouchers
    text,         // BLAKE3(salt ‖ text)
}
```

**Decision 35, as the maintainer amended it on 2026-12-16.** A new subscriber takes part at once, through reactions and emoji-only replies at any depth: the standard emoji and their combinations, not a short list of buttons. Text replies open by themselves once the subscriber has enough verified working relationships, without Reader membership, a moderator's approval, a waiting period or a number of posts. What they write earns no technical standing (6.0i).

**How that's built from what exists.** The only public, checkable statement of verified work is the voucher: a member's node signs one when Kim's node has served it something it needed, on three days in thirty (ADR 0048 §5.2). A recognized member has two, from different issuers. So the one level below membership that the records can already show is **one valid voucher**, and that's what opens text (provisional; [choice 1](#choices-that-remain)). A reply says what its author had by naming it, as a voucher names its issuer's basis and a sponsorship its sponsor's:

| The reply's basis shows, at its signed date | It may carry | A day's limit | Its part of the room |
| --- | --- | --- | --- |
| Nothing: no basis | Emoji | 10 | Newcomers' |
| One valid voucher for its author | Text | 10 | Newcomers' |
| A recognized member: two issuers, or founding standing | Text | 100 | Members' |

- **It's the existing check.** `basis_check` reads the named vouchers at the reply's date and is asked for one issuer or two. A named voucher that isn't here yet leaves the reply waiting, not refused. A basis that fails with everything known is refused.
- **It isn't a standing.** Nothing is derived or stored about Kim, no roster lists her, and it gives her no right but this one. It's a fact about each reply, read from the reply.
- **It's automatic.** Kim's node names her vouchers when she has them. Until then the app says text opens when a member's node has vouched for hers.
- **It lasts with the voucher.** A voucher is valid for 30 days and renewed while the work goes on. If Kim's node stops serving, her replies go back to emoji. What she wrote stays.

**Emoji only, checked by a table.** `osp-proto` holds a fixed table of emoji characters: Unicode's pictographs (78 ranges in its Emoji 15.1 data, which include the places Unicode has reserved for future emoji and no letter or digit), skin tones, flag letters, and the joining characters that combine them. A reply with no basis is taken only when every character of its text is in the table and at least one is a pictograph. The twelve keycaps (a digit, `#` or `*` in a box) are allowed only whole. There's no list of approved sequences and no new dependency. Every node must use the same table, so it changes only with the protocol. The review asked for any substantial technical hurdle to be named: I found none.

**A reaction is an emoji reply.** The app shows a single emoji that nothing answers as a reaction on what it answers. That's how it's drawn, not another record: there's no separate emoji protocol. Taking a reaction back is deleting that reply.

**Who may reply** is anyone who subscribed: the reply names its author's declaration, which must be by the same identity, in the same community, and dated at or before the reply. Members name theirs too.

**Declarations open as evidence only.** A node serves Kim's declaration by its ID to a node asking for it, when it holds a reply of hers that names it. It never lists declarations, so there is no list of a community's subscribers to read, only the authors of replies, who are public by replying (decision 35). A declaration is kept while a reply naming it is, and goes with the last. Other people's withdrawals of their declarations stay closed: leaving doesn't undo what someone said (Doc 25).

**The checks,** in the one checking path: the signature; the kind's fields and size; the evidence is here; the basis holds, and the content fits it (emoji with none); the parent is here, in the same thread and community, and not dated after the reply; the thread has a placement that counts or is shown meanwhile, whether or not it was withdrawn or deleted since; the thread wasn't closed to a reply of this date (6.3); the limits of 6.0e; room. A reply whose evidence or parent isn't here yet waits in the pending table, as records do now. One that fails a check is refused. One stopped by a limit or by room is only not held. A node dates a reply no earlier than the reply it answers.

**Order.** Replies to the same parent are shown oldest first by signed date, then by ID (Doc 42). The app's ranking, if any, is local.

### 6.3 Deletion, withdrawal and closing

**The conversation survives all of these.** A reply to the post names the thread, not a placement, so what happens to placements never moves or loses a reply. Replies stay, and new ones are taken, under a deleted post and under a withdrawn one (decisions 38 and 40), unless the thread is closed.

- **Kim deletes her reply:** 6.0g. Her text goes; the record stays and shows "[Deleted]"; what answered it stays under it.
- **Alice deletes her post:** 6.0g. Every node that learns of it stops showing and serving the post and lets go of the placement's holds on its files. Files another placement or a follower relationship still holds are untouched, as now. The top of the thread shows "Original post deleted by author", and the discussion goes on. Nothing brings the post back: once a placement of it is deleted, no placement in that thread shows it (decision 40).
- **Alice withdraws a placement** with `placement_withdrawal { placement }`: this community only, and the same effect there, shown as "Original post withdrawn". She puts it back with a new placement naming the withdrawal in `after`: the same thread, fresh authority, fresh receipts (decision 40). Her placements and withdrawals in a thread are a chain, read as ADR 0048 reads leaving and rejoining: each link checked against the one it names, and a fork settled by the lowest ID. The post is shown when the chain ends in a placement, and that placement, or one before it back to the last withdrawal, counts. A chain holds at most 16 links (provisional); past that it stays as it is.
- **A moderator closes a thread** with `thread_closure { thread, after }` and reopens it with `thread_reopening { closure }`, in the moderation scope, which opens for these two kinds. `after` names the reopening a second closure follows, so these are a chain too. In stage 6 a moderator is a founder, as in stage 5; stage 10 brings the full rules, and hiding and removing.

**A closed thread takes the replies dated before the closure, and no others.** The closure's own signed date is the cut. A reply dated before it is in, on every node, whenever it arrives: what was said before the closure survives a slow delivery (decision 39). A reply dated at or after it is out, on every node: a node that took one before it heard of the closure lets it go when the closure comes. After a reopening, replies dated from the reopening on are in again. So nodes that hold the same records hold the same thread, and when each record reached them plays no part.

The first draft cut by when a node had held the closure for 72 hours, which made nodes disagree for good by when the closure reached them. The cost of the new rule is that the cut trusts the reply's date: see [stated limits](#stated-limits) and [choice 4](#choices-that-remain).

### 6.4 Reading

- **Joining.** Jo's node reads administration, moderation and membership as now, then every placement, then replies since its horizon. He sees the community's threads and the last month of talk without listing its history.
- **Opening an older thread** brings it a page at a time: the node asks a peer for `thread`, then `get`, takes the first 100 records if there's room, and asks for the next page as Jo reads on. It asks through the viewing endpoint, as it does for a file the owner opens (ADR 0047), not from the endpoint its automatic work uses. Moderators' and founders' nodes are where the whole of an old thread is likeliest to be.
- **Visitors** read through the private viewing endpoint (ADR 0024, decision 37). It answers `ids`, `get`, `path` and `thread` for the content and discussion scopes of the communities the node carries, and nothing else. It takes nothing in. What a visitor's node reads goes to its private cache, not to a community store, and is never served on.
- **No pushes.** A reply spreads by pulls, 3 minutes a hop. If the measured delay is too long, pushing one's own new reply to partners is the next step, as its own decision.

### 6.5 The measured run

Report: `docs/testing/p12-threads.md`. Its marks are written after exploratory small worlds have sized the provisional numbers here, and before the formal run, as [Doc 25 G](../25-p12-5-thread-admission-and-nested-replies.md#p125g--simulation-and-validation) asks. The tiers are the usual ones: node tests, small worlds of 20 to 50, scaling worlds of 100 to 250, and one formal run. The simulator and the tests keep the fixture note, and read files from it until placements exist. Each aim above gets at least one part:

| Aim | Part |
| --- | --- |
| 1 | Newcomers react and reply with the author's and every moderator's node off; a newcomer's text is taken from the day one member's node vouches for hers, and not before |
| 2 | Replies delivered out of order, twice, and across restarts; a closure that reaches nodes at different times; every node derives the same tree |
| 3 | Deletes that arrive late, first, and from a peer that's out of date; a post's own delete carried in by a member's node with its author's off; a deleted, a withdrawn and a returned root keep their replies |
| 4 | One identity flooding; a thousand free identities flooding; chains thousands deep and replies thousands wide; what honest members' discussion and files lose (the aim is: nothing); free identities serving each other's replies earn no day's work |
| 5 | A small budget in a busy community: the horizon moves, nothing is shown as behind; a newcomer's time to read the last 30 days; an older thread fetched in pages |
| 6 | A placement and a withdrawal racing; a backdated sponsorship; a witness with old news; receipts that come days late; too few witnesses; two colluding witnesses, recorded as the stated limit it is |
| 7 | The stage 4.6 distribution marks and ADR 0028's reply tests, unchanged |
| 8 | A visitor's reads leave no public identity on any node's records |

Measured alongside: bytes a new reply and a reaction cost each node, how long a reply takes to reach 95% of subscribers, the pending table under missing parents, essential bytes before and after (the aim is: the same), and how many days a newcomer's node takes to earn its first voucher.

### 6.6 The app

Its requirements get their own document with 6.6, as Doc 44 did for 4.7. From this record it needs: the facts of 6.0h in the node's answers, "not yet confirmed" for a placement's author, the three placeholders, fetching a thread's earlier replies a page at a time, reactions drawn from emoji replies, and, for a newcomer, that text opens when a member's node has vouched for theirs.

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

`delete` is allowed for a reply, by its author; for a placement, by its author, or by a recognized member with the post's own signed delete as proof. It's refused for a receipt, a placement withdrawal, a closure and a reopening.

## What stage 6 keeps, and what bounds it

Everything stage 6 adds to a node's store, in one place.

| What | Counted as | What bounds it | When it goes |
| --- | --- | --- | --- |
| **Essential records** | | **None added** | |
| A placement, its post, its chain of withdrawals and returns | Ordinary record | One thread a post and community; 16 links; only a Writer or a sponsored author writes one | As ordinary records go today; by age from stage 12 |
| Its receipts, and the vouchers they name | Ordinary, with the placement | 4 receipts, 8 vouchers each | With the placement |
| Its authority: a sponsorship, its author's bases | As today | Needed until the placement is confirmed, or 72 hours | By stage 5's own rules |
| A closure or reopening | Ordinary, with its thread | Only a moderator writes one | With the thread's placement |
| A carried delete of a post | Ordinary, with its placement | One kept a placement | With the placement |
| A reply and its text | Discussion | The limits of 6.0e; the parts of 6.0d | Tips first |
| A declaration, and the vouchers a reply names | Discussion, counted once | One declaration and 8 vouchers an author | With that author's last reply here |
| A reply's delete | Discussion, with its record | One a reply | With the record, leaving a tombstone |
| A tombstone | Discussion | A tenth of discussion's room | Oldest first |

A voucher is about 1.7 KB as stored (measured in ADR 0047's part 8), and receipts will be about the same. So a thread's placement, two to four receipts and their vouchers are some 5 to 20 KB of ordinary records, an estimate and not a measurement, with the vouchers shared between every placement the same members witnessed that month. Ordinary records already grow until stage 12 trims them by age (ADR 0047); a node they outgrow says it's out of date and needs more room, and is never paused for them.

## What changes in the code that exists

Every change to sync, to what's let in, and to storage that stage 6 needs from code already on main. Each is its own change with node tests, made after stage 4.6 is accepted and the cleanup and the tag-index correction are merged.

| # | Change | Where | Why |
| --- | --- | --- | --- |
| 1 | Links from stage 6's kinds make nothing essential; what such a record names is kept with it | `ESSENTIAL`; `community_deps` | 6.0a |
| 2 | `participation` is essential only when it's the owner's own; a delete of a reply or a placement isn't essential | `ESSENTIAL`, `REMAINS` | 6.0a, 6.0g |
| 3 | Removals make no new epoch; letting discussion go doesn't reset the node's own cursors | `next_epoch`'s seven callers; `reset_cursors` | 6.0f |
| 4 | The budget asks each domain what it can let go; standing's voucher upkeep moves behind the same questions | `community_budget.rs`, `db/community_budget.rs`, standing's trimming | 6.0d; Doc 43's review |
| 5 | `ids` takes `since` and lists author and date as hints; `get` carries content; `path` and `thread` | `osp/community/0`; `community_ids` | 6.0f |
| 6 | The cursor passes records not taken for a limit, the horizon, or evidence that didn't come, without marking behind; a delete is fetched with its record | `Pull::run`, `fetch_lacking`, `cursor_after` | 6.0f, 6.0g |
| 7 | A structure record that was deleted is still served, without its content | `SERVABLE` | 6.0b |
| 8 | Declarations are served by ID as evidence | `OWN_ONLY`, `SERVABLE` | 6.2 |
| 9 | Limits on intake by author and day; the parts of discussion's room; the split with files; opened files' half counted after discussion | the checking path; the budget | 6.0d, 6.0e |
| 10 | Tombstones for discussion: when each was made and in which part; bounded by room, with no end date | `community_tombstones` | 6.0g |
| 11 | The moderation scope opens for two kinds; the viewing endpoint answers community reads | `SERVABLE`; the viewing endpoint | 6.3, 6.4 |
| 12 | A newcomer's reply, and a declaration, credit no day's work | where a served record is credited: `note_work`'s callers in `community.rs` | 6.0i |
| 13 | A basis can be asked for one issuer as well as two, and may name one voucher | `basis_check`, `check_basis` in `osp-proto/src/standing.rs` | 6.2 |
| 14 | `delete` gains `proof`; a member may delete a placement with the post's own signed delete | `CommunityDelete`; `eligible` in `db/community.rs` | 6.0g |
| 15 | The table of emoji characters and its check | new, in `osp-proto` | 6.2 |

**What doesn't change:** how files are found, fetched, announced, held and let go among themselves; who is asked for a file and in what order; partners, referrals and introductions; how vouchers are earned, issued, checked and kept; follower sync; ordinary replies. The fixture note stays for the tests and the simulator.

## Order of building

1. **Before 6.1,** each its own PR: change 3 (epochs) with its tests; change 1 (links); change 4 (the budget's questions, with the Doc 43 review); changes 5 to 7 (sync), which nothing uses until 6.2.
2. **6.1** placements and receipts, with change 11's content half and `placed` beside `Sponsored`.
3. **6.2** replies, with changes 2, 8, 9, 10, 12, 13 and 15 **in the same PR as the kind itself.** Declarations never open without the limits, replies are never taken without both, and no reply is ever taken while carrying one could earn standing.
4. **6.3** with change 14, then **6.4,** then exploratory worlds, the marks, **6.5,** and **6.6.**

## Tests

- **6.0a:** a chain of replies is never essential; letting it go takes it tip first; a community full of them isn't paused; essential bytes are the same with and without a busy discussion; a sponsorship's vouchers are no longer kept for a confirmed placement.
- **6.0b:** a reply's text that doesn't match its commitment is refused; a deleted reply's record and delete, with no text, give a newcomer the same tree; no text or salt is left in the database after a delete.
- **6.0c:** a reply isn't held without its parent; a thread shrinks from its tips; the horizon moves forward under pressure and back when room is given; the owner's own replies never go; a founder's node lists from the start.
- **6.0d:** discussion stops taking copies' room at half and uses more when files don't want it; a wanted file takes discussion's room down to half; a reply never takes the room of an opened file inside its half; a member's reply never gives way to a newcomer's; a member's answer brings the newcomers' replies above it into the members' part; a reply keeps its part when its author's standing changes; one flooding newcomer loses its own replies first.
- **6.0e:** the 101st and the 11th reply of a day aren't held and aren't refused as bad data; a reply dated ahead isn't taken; a reply over a limit costs its sender nothing.
- **6.0f, epochs** (the maintainer's list): Bob removes a record and takes it back, and Kim's cursor finds it with no new epoch; a delete reaches a node whose cursor passed its record; the same across Bob's and Kim's restarts; with Bob's budget under pressure, removing all day; Kim catches up after room is given; Bob carrying three communities and removing in one.
- **6.0f, the rest:** `since` lists nothing older; a flood is passed by without one `get`; a path of 250 comes in three pages; a peer whose list gives a false author or date hides nothing from a node with one honest peer, and is noted for bad data when the record comes; a reply whose evidence no peer has doesn't stop the list; none of this marks a community behind.
- **6.0g:** the four cases of a delete before its record; Kim the newcomer's delete offered first; a tombstone still refuses the text after 60 days; tombstones past their room go oldest first; a member's node carries Alice's signed delete and every node drops the post; a carried delete with another author's signature is refused.
- **6.0i:** a newcomer's reply served to a node that lacked it credits nobody; a member's does.
- **6.1:** a placement counts with two receipts and not with one, or with two from one member, or with the author's or sponsor's; the race with a withdrawal comes out the same on every node; a backdated sponsorship gets no honest receipt; a node that's catching up signs nothing; a receipt that arrives a week late counts; a placement not confirmed in 72 hours stops being shown, and its author's second placement is the same thread.
- **6.2 and 6.3:** an emoji reply with a letter in it is refused; a text reply with no voucher is refused, with one is taken, and waits while its voucher isn't here; a reply across threads is refused; a reply dated after a closure is let go by a node that took it first, and one dated before is taken a week later; a deleted, a withdrawn and a returned root keep their replies; a placement put back is the same thread.
- **Regression:** ADR 0028's replies, follower sync and the distribution node tests pass unchanged.

## Choices that remain

The first draft's nine choices were answered by the review: content beside the record, the whole path kept, the horizon, the split and the newcomers' part, and two witnesses stand; closing, tombstones and how a post's delete arrives were sent back and are revised above. Six choices are left, each with what I'd choose as the developer who has to build it.

1. **Text opens at one valid voucher.** Leaning: **yes,** provisional. It's the only level below membership that existing records show, and it means a real member's node needed and checked Kim's node's work on three days. The shortest road to text is therefore three days. Anything faster needs a new record for a single day's work, which I wouldn't add: it's a new mechanism, and one day is cheap to stage.
2. **A reaction is an emoji reply, with no record of its own.** Leaning: **yes.** One kind, one check, one way to delete. The cost is that a reaction is a whole signed record, about 500 bytes, and counts in the day's limit. A thousand reactions to one post are about half a megabyte on a node that keeps them all. A lighter form is worth designing only if the run shows the need.
3. **Emoji are checked by a table of characters, not a list of approved emoji.** Leaning: **yes.** It's small, needs no dependency, and takes emoji Unicode adds later in the places it has reserved. It isn't a filter of meaning: [its limit](#stated-limits) is stated.
4. **A closure cuts by the reply's signed date.** Leaning: **yes.** It's the simplest rule that gives every node the same thread. The stronger rule would have the closure list the thread's last replies, so that only what the moderator's node held counts; nothing could then be dated into it, but the list of a wide thread passes a record's 16 KiB, and a reply still on its way when the moderator closed would be lost.
5. **A member's node carries a post's delete by itself,** as it signs receipts, and only members' nodes do. Leaning: **yes.** The proof is the author's own signature, so the carrier adds no judgment; keeping it to members keeps today's rule for deletes that arrive early.
6. **A moderator's or founder's node has no horizon; the split at half still applies to it.** Leaning: **yes.** If you'd rather such a node put discussion ahead of its copies altogether, as decision 36's "prioritize" could be read, that's one condition in the budget, and it would change what a moderator's node contributes to distribution.

One thing offered, not needed: with receipts, a sponsorship withdrawal can't matter more than 15 days after its sponsorship's date, since no honest witness signs for a placement later than that. It could stop being essential then, which would end the growth ADR 0048 states as a limit of its own. I'd do it after 5.6 has measured that limit, not before.

## Stated limits

- **Two members who collude with an author can confirm a placement that shouldn't count.** Decision 33 accepted this. It costs two recognized members' keys, and the receipts name them. Two members who share one dishonest node are the same case.
- **Before stage 7.3, a node that joins late can check an old reply or receipt only as far back as some node still keeps the chain behind its vouchers.** Where no node does, the reply isn't shown there: unknown, not invalid (decision 32: "missing proof remains pending"). It's the limit ADR 0048 already has for members' own standing, and founders' nodes are where the chain is kept longest. Roster anchors end it.
- **Enough free identities make newcomers' emoji short-lived.** Every newcomer gets the same small part of the newcomers' room, and Mallory can make that part smaller than one reply. Members' discussion, files and the community's records lose nothing. The way out for a real newcomer is the one the design already has: a node that serves.
- **One voucher is cheaper than two.** Mallory can earn text for an identity with three days of real work for one member's node, and must keep working to keep it. What she then writes is still in the newcomers' part, at ten a day.
- **A recognized member can move a newcomer's chain into the members' part by answering it,** and a hundred a day. It costs a member's standing to do it on purpose, and it displaces members' oldest tips, nothing else. Discipline is stage 10's.
- **A reply can be dated into a closed thread.** A dishonest author dates a new reply before the closure and every node takes it. What bounds it: the day's limit counts by signed date, so each identity adds at most the rest of its allowance for the days before the closure; a reply can't be dated before the reply it answers, or before the voucher that lets it carry text. Removing one is stage 10's.
- **Deletion protection ends where its room does.** A node forgets its oldest tombstones when they pass a tenth of discussion's room; a peer that's out of date, or dishonest, can then bring that text back when its thread is fetched again, until the delete arrives again. A node that never heard of a delete has no protection, as today. And no delete reaches a copy someone made outside the network.
- **Emoji aren't harmless by being emoji.** Flag letters that don't make a flag are drawn as letters in boxes, and some pictographs are letters and signs, so a short word can be spelled in 128 bytes. An emoji Unicode adds outside its reserved places isn't taken until the table changes with the protocol.
- **A community with fewer than three recognized members can't confirm a placement.**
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
