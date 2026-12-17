# ADR 0049: Community threads and nested replies

**Status:** Proposed (2026-12-16). A draft for the maintainer's review: nothing here is built, and no number in it is measured. The spec for stage 6 of the [P12 build plan](../42-p12-build-plan.md#stage-6--threads-and-nested-replies-docs-25-36-adr-0049). It carries out [Doc 25](../25-p12-5-thread-admission-and-nested-replies.md) and decisions 31 to 40 of [Doc 36](../36-p12-technical-thread-admission-and-replies.md), and reopens none of them. It would amend [ADR 0045](0045-community-records-and-sync.md) (§2.2 to §2.4: a sixth scope, two kinds of link, and how discussion is listed and fetched) and [ADR 0047 §4.5](0047-community-subscriptions-and-hosting.md#45-one-budget) (what counts as essential, and where discussion sits in the order of room). It changes nothing in how files are distributed. Nine [choices](#choices-for-the-maintainer) are the maintainer's.

## How to read this record

Stage 6 lets a community talk: an author places a post in a community, and subscribers answer it and each other. The review of 2026-12-16 read the plan against the code and found that the store, the budget and sync were built for records that members write and every node keeps. Replies are written by anyone who subscribes, and no node can keep them all. So this record has two parts.

- **[Foundations](#60-foundations)** (6.0a to 6.0h) are what has to be decided before any stage 6 code: which records must be kept and which may go, how much room talk may take and from whom, what a node holds when it holds part of a discussion, how sync lists it, and how deletes keep working. The maintainer set five requirements for these on 2026-12-16; [the table below](#the-five-requirements) says where each is met.
- **[The stage's own parts](#61-placements-and-receipts)** (6.1 to 6.6) are the records and rules Doc 42 lists, written on those foundations.

[What changes in the code that exists](#what-changes-in-the-code-that-exists) lists every change to sync, to which records are let in, and to storage, each with the reason for it. None of it is merged before stage 4.6 is accepted.

People below: **Alice** writes posts, **Kim**, **Bob**, **Jo** and **Jimmy** subscribe, **Mallory** is hostile.

## Context

### What stage 6 must establish

Each is an aim the measured run (6.5) has to test.

1. **Kim can reply without anyone's leave.** She subscribed and has no standing yet. Her reply reaches other subscribers while Alice's node and every moderator's node are off.
2. **Every node shows the same conversation from the same records.** Whatever order they arrived in, and after a restart, a reply sits under the reply it answered.
3. **What an author deletes is gone, and what answered it stays.** The deleted text or post leaves every node that learns of the delete and never comes back there. The replies under it keep their place.
4. **Talk can't be used to take a community away.** No one identity, and no number of free identities, takes room from members' discussion, from files, or from the records a community is checked by. None of them pauses a community.
5. **A node that keeps part of a discussion says so.** It's never shown as behind for what it chose not to keep. A newcomer reads the recent discussion without listing the community's whole history.
6. **A placement legitimately made stands.** Nothing its author or sponsor signs later, whatever date they give it, takes it back. One made after the authority behind it ended doesn't count.
7. **Nothing else changes.** Ordinary replies (ADR 0028), follower sync, and file distribution as stage 4.6 measures it behave as before.
8. **Reading is private.** A visitor reads a public discussion without showing who they are, and a subscriber opening an old thread isn't tied to her community identity by it.

### What the code has today

Checked on main at e75d838.

- **One list of what a record needs.** `CommunityRecord::dependencies` (`osp-proto/src/community.rs`) names the records a record is checked against. A record waits for them in the pending table, each is written to `community_deps`, and **any record a kept record depends on is essential** (`ESSENTIAL` in `db/community_budget.rs`): never removed for room, able to take a fifth of the community's room back from ordinary records, and, if essential records alone don't fit, a reason to pause the community and remove everything. It was built for evidence: a sponsorship keeps the vouchers it names.
- **Records come before files, and nothing limits how many one identity sends.** A record that doesn't fit the budget left lets the community's copies of files go (`RecordRooms::reserve`). Where sponsorships are checked the code says: "No limit on how many is checked here: what a node holds depends on what arrived when, so limits are for signing." Limits bind honest nodes only. That's sound today because only members write content.
- **Sync lists everything, oldest first.** Kim's node lists Bob's records in the order Bob's node stored them, from a cursor, and has caught up in a scope when it has read one peer's list to its end. A record it couldn't take for room is passed over and the community is marked behind; when room comes its cursors start over. **Any removal on Bob's node makes a new epoch for all of Bob's communities** (`next_epoch`), and every peer then lists all of them from the start.
- **A delete is essential and kept for good.** A delete that arrives before its target is kept only if its signer is the founder or a member, so free keys can't fill the store with deletes of nothing. A node that holds a record's delete serves the delete and no longer the record.
- **Declarations stay home.** Kim's node signs a participation declaration when she subscribes. It's kept only on her node and served to nobody (`OWN_ONLY`).
- **Sponsorships are checked by what they name,** at their own signed date (`Sponsored::{Counts, DoesNot, NotYetKnown}`). The proto's header states the limit: a dishonest former Writer can date one inside the time her basis covers, and "stage 6 must settle this, with the order of placements and withdrawals, before placements are enabled."
- **The only record carrying a post is the test fixture's note.** Distribution reads the files to fetch from it. A thread's ID, `BLAKE3("osp-thread-v0" ‖ community ID ‖ post ID)`, is already in the proto.

### The five requirements

The maintainer's, 2026-12-16, and where this record meets each.

| Requirement | Where |
| --- | --- |
| Records needed to check a record are told apart from records it refers to for the conversation. A reply's ancestors never become an essential record that must be kept | [6.0a](#60a-two-kinds-of-link-evidence-and-context), [6.0b](#60b-small-signed-records-and-content-that-can-be-taken-away) |
| Flooding and a fair share of room are settled before subscribers may reply | [6.0d](#60d-room-discussion-and-files), [6.0e](#60e-limits-on-what-a-node-takes-in) |
| Discussion a node chose not to keep is told apart from a community that is behind | [6.0c](#60c-what-a-node-keeps), [6.0h](#60h-what-the-owner-is-told) |
| Deletes are applied and passed on correctly, including one that arrives before its record | [6.0g](#60g-deletes) |
| Every change to sync, to which records are let in, and to storage is named before the stage's code starts | [What changes](#what-changes-in-the-code-that-exists) |

## Decision

### Words used below

- **Structure record:** a placement or a reply. It's small and signed, says where it sits in a thread, and commits to its content by a hash. The content isn't in it.
- **Content:** a placement's post, and a reply's text. It travels with its structure record and can be taken away without it.
- **Evidence:** a record another record is checked against. Kim's reply is checked against her declaration.
- **Context:** a record another record refers to so a reader can follow the conversation. A reply's parent is its context, and so is everything above the parent, up to the placement.
- **Belongs to:** a delete belongs to the record it deletes, and a receipt or a withdrawal to its placement. A record that belongs to another is taken, counted and let go together with it, never before it and never alone.
- **Tip:** a reply that nothing the node holds answers.
- **Horizon:** on one node, for one community, the date from which the node means to hold replies. Before it, the node promises nothing.
- **Recognized member** and **standing:** as in [ADR 0048](0048-community-standing-and-sponsorship.md#words-used-below). A **newcomer** is a subscriber with a declaration and no standing.

### 6.0 Foundations

#### 6.0a Two kinds of link: evidence and context

A record's links are split in two, and the store treats them differently.

| | Evidence | Context |
| --- | --- | --- |
| On arrival | Waited for in the pending table and fetched from the sender, as now | The same |
| While the record is kept | Kept as essential | Kept as an ordinary record |
| When room is needed | Never let go while the record is kept | Let go after every record that names it |
| Counts toward essential bytes, the reserve and pausing | Yes | No |

`dependencies()` becomes `evidence()` and `context()`. `community_deps` records which kind each link is, and `ESSENTIAL` reads evidence links only. The order of removal reads both, as it does now: "a reply goes before its parent" (ADR 0047 §4.5).

**What a reply names.** Evidence: the founding record and its author's declaration. Context: its parent. So Mallory's chain of 10,000 replies, each answering the last, is 10,000 ordinary records. It can all be let go, last reply first. Nothing in it is essential and it can't pause a community.

**What a placement names.** Evidence: the founding record and the authority behind it (6.1). It has no context but the withdrawal it follows, if it puts a post back (6.3): it's the top of its thread. Replies name it as context, never as evidence, so a thread with replies doesn't pin its placement, or the sponsorship and vouchers behind that. When the last reply goes, the placement is an ordinary record again.

#### 6.0b Small signed records, and content that can be taken away

A structure record carries no text. A reply commits to its text with `BLAKE3(salt ‖ text)`, and the text and its 16-byte salt travel beside it. A placement names its post by the post's ID, which is already the hash of the post's signed bytes, and the post travels beside it. A node checks the content against the commitment when it arrives.

This is what makes a deleted reply a real placeholder. When Kim deletes her reply, every node drops the text and the salt, and keeps the record: about 500 bytes that say who wrote it, when, in which thread and under which parent, with her signature. Jo, who subscribes a month later, is given that record and Kim's delete. His node checks both itself: the signature, that the delete is by the record's author, and where the record sits. It never had the text and never needs it. Nothing about a deleted reply is taken on a peer's word, and nothing of the text is left: the salt goes with it, so the hash that remains can't confirm a guess.

The same holds for a post its author deleted or withdrew from the community (6.3), and it's the shape stage 10 needs for hiding and removing: the content stops being served and the thread keeps its shape.

**Content is admitted, counted and let go with its record,** except when a delete or withdrawal takes it away alone. A node never keeps text without its record, and never serves a record it holds live without its content.

The alternative is in [choice 1](#choices-for-the-maintainer): keep the text inside the reply and have the delete say where the reply sat.

#### 6.0c What a node keeps

Two rules give every node a thread it can show whole, without making any of it permanent.

- **A node holds a reply only together with its parent,** and so with everything above it up to the placement. Every reply a node holds can be placed, and is checked against the parent it really names: the same thread, the same community. A reply whose parent the node won't take isn't taken either.
- **A node lets a reply go only when it holds no reply to it.** Threads shrink from their tips. What's left is always a thread with its top on.

**The horizon.** A node doesn't keep a community's whole discussion unless it has the room and the history is short.

- When Jo subscribes, his node's horizon for the community is 30 days back (provisional). It asks peers only for replies dated after the horizon. Older replies come only as the context of newer ones, or when Jo opens their thread.
- When discussion needs room (6.0d), the node lets tips go, oldest first, and the horizon moves forward to the date of the newest reply it let go. It moves only forward. A reply let go this way isn't asked for again: it's dated at or before the horizon.
- Tips in threads the owner never opened go before tips in threads she opened or wrote in. Her own replies never go for room, as her own records never do (ADR 0047, 2026-12-11).
- **A thread the owner opens is fetched whole, on demand** (6.4), whatever its age, and then counts as opened.

**Placements are not behind the horizon.** A node lists every placement, as it lists every post's record now. So it knows every thread that exists, and distribution knows every file, exactly as today. They're small, and only a Writer or a sponsored author can write one. Trimming them by age is stage 12's history retention.

**Depth.** No depth is invalid (Doc 36, decision 34). The work is bounded instead: a path comes 100 records a page, a node follows at most 10 pages of path for one reply in a round, and a reply waiting on a longer path waits in the pending table within its limits. A reply's ID is the hash of bytes that contain its parent's ID, so a reply can't be its own ancestor and no check for cycles is needed.

#### 6.0d Room: discussion and files

ADR 0047's order of room (2026-12-11) gains one place and changes nothing above or below it.

1. Essential records. Unchanged.
2. The owner's own records. Unchanged; her placements and replies are among them.
3. The community's other records. Unchanged; placements join them, each with its post and its receipts, as the posts' records they are.
4. **Discussion:** replies, their texts, the declarations they name, and their deletes. New.
5. Files the owner opened. Unchanged.
6. Copies fetched automatically. Unchanged.

**Discussion and files share what's left after the records, split at half** (provisional). Each may use what the other doesn't want. A reply that doesn't fit lets automatic copies go, as a record does now, only while discussion holds less than half. Past half it lets discussion's own oldest tips go. When a wanted file doesn't fit and discussion holds more than half, discussion's oldest tips go, down to half. So a community that only talks may use its whole share for talk, a community of videos keeps at least half for them, and neither can crowd the other out.

**Newcomers' replies hold at most a tenth of discussion's half** (provisional). When that part is full, a newcomer's new reply takes the place of the oldest tip of whichever newcomer holds the most there. That's the level cut the budget already uses between communities and between tags: one identity that floods loses its own replies first, and can't take another newcomer's place. A member's reply never gives way to a newcomer's.

**A reply counts in the newcomers' part when it, or any reply above it, is a newcomer's.** A member's answer to a newcomer lives where the newcomer's reply does. Otherwise one member's reply at the end of Mallory's chain would move the whole chain into the members' room, and the chain could never go while that reply stayed.

**The budget asks, discussion answers.** [Doc 43](../43-p12-community-distribution-as-built.md) asks for a review, before stage 6, of how the budget and standing call into each other, and suggests the direction: "the budget owns making room, and asks each domain what it can let go." Discussion is built that way from the start. It answers three questions: how many bytes it holds, in which part (members', newcomers', the owner's); what it would let go next; and let go of this many bytes. The budget alone decides when. Moving standing's upkeep of the voucher chain behind the same three questions is that review's work, done as its own change before 6.1.

#### 6.0e Limits on what a node takes in

Signing limits don't stop Mallory: her node isn't honest. So the limits below are checked by every node on what it takes in. They decide what a node **holds**, never whether a reply is **valid**. A reply not taken for a limit is not bad data: it costs its sender no standing, and the node doesn't call it invalid.

- **A reply's text is at most 4,000 bytes,** as an ordinary reply's (ADR 0028). Text only (Doc 42).
- **Per author, per community, per UTC day by the reply's signed date:** 100 replies from a recognized member, 10 from a newcomer (provisional). The first to arrive are taken. An honest node signs within the same limits, so for an honest author every node holds the same replies. Only a dishonest author's surplus differs from node to node, and replies to the surplus live only where it does.
- **A reply dated more than 10 minutes ahead of the node's clock isn't taken,** so nobody spends tomorrow's allowance today. A reply dated at or before the horizon isn't taken unless it's context or its thread was opened.
- **Which limit applies is read once,** when the reply is taken: its author's standing at the reply's date, as the node's records show it. Unknown is newcomer. It's kept with the reply and decides which part of the room it counts in.
- **Deletes aren't counted.** A delete is taken only with the record it deletes (6.0g), so there's never more of them than replies.
- **The pending table's limits stay** (1,000 on the node, 200 a community, 20 minutes).

What this leaves Mallory, with any number of free identities: a tenth of discussion's half on each node, where she crowds other newcomers and nobody else. See [stated limits](#stated-limits).

#### 6.0f Sync for discussion

Sync stays pulls only, every 3 minutes, 10 pages a community and peer. Five things change.

1. **A sixth scope, `discussion`,** for replies and their deletes. It's pulled after content and before discovery. Placements, receipts and sponsorships stay in content, listed in full.
2. **`ids` for discussion takes `since`:** the peer lists only replies dated after it, and deletes of such replies. Kim's node sends its horizon. Each entry gives the record's author and date as well as its ID and kind, so a node passes by what it won't take, over a limit or before its horizon, without fetching it. A flood then costs a node a line of a list for each record it passes by, not a fetch of up to 4,000 bytes.
3. **`get` answers carry content:** for each structure record the peer holds live, its text or post. For a deleted one, its delete instead.
4. **Two new requests.** `path { community, record }` gives the records from `record`'s parent up to its placement, nearest first, at most 100 a page. It replaces asking for a missing parent one level a round. `thread { community, thread, after }` lists one thread's records whatever their date, for a thread the owner opens.
5. **The cursor passes four things and waits for two.** It moves past a record that was stored, refused for good, not taken for a limit, or outside the horizon. It stops before one still pending or not fetched. None of the four marks the community behind.

**Letting records go makes no new epoch.** A record's place in a node's list comes from a counter that only goes up (`next_seq`), and a record a node lets go and later takes back gets a new, higher number, so a peer's cursor finds it again. Read in the code: no removal needs peers to start over, and the epoch is needed only if the tables themselves are rebuilt. A node test has to show it (Bob lets a record go and takes it back; Kim's cursor at Bob finds it) before the change is made. A node's own cursors aren't reset when it lets discussion go on purpose either: there's nothing to fetch back.

**Recent first** (Doc 42, 6.4) is met by the horizon, not by reversing the list: Jo's node lists the last 30 days and nothing older. Inside those days it still lists in the order the peer stored them, which brings parents before their replies. Listing newest first would need a second cursor running backward; it's left out unless the measured run shows joining a busy community takes too long.

#### 6.0g Deletes

**A delete takes the content and leaves the record** (6.0b). ADR 0045's rule that deletes win is kept and gets simpler for discussion.

- **A delete of a structure record is fetched together with that record.** The peer holds both, lists both, and sends both. Jo's node checks the delete against the record's author there and then. It stores the record and the delete and never the content.
- **If Jo's node doesn't want the record** (it's before his horizon, over a limit, or there's no room), it keeps a tombstone: the record's ID and author, for 30 days (provisional). If a peer that hasn't heard of the delete offers the record meanwhile, its content isn't taken.
- **A delete goes with its record:** counted as discussion, let go with it, tips first. It isn't essential. Today every delete is, and is kept for good; that stays true for every other kind.
- **Deletes that arrive before their records** are then three cases, each kept. A delete of another kind (a sponsorship can't be deleted; a fixture note can) keeps ADR 0045's rule: from the founder or a member only, kept, and it wins when the target comes. An ordinary delete of a post (ADR 0019) that a node holds when a placement of that post arrives: the placement is stored and the post never fetched or shown. A tombstone, then the record with its text from a peer that's out of date: the record is stored, the text never.
- **A delete travels to nodes whose cursors have passed its record,** as now: it gets its own, later place in each node's list.

**One defect in today's code is closed by this, and needs a test either way.** A delete that arrives before its target from someone who is neither founder nor member is refused, and a refused record is passed for good: that peer's list never offers it again. With only members writing content it can't be refused wrongly today. With subscribers writing it would be, if their deletes were still checked without their targets. They no longer are. A node test will hold the case: Kim, a newcomer, deletes her reply; Jo's node is offered the delete before it has the reply; the text is never shown on Jo's node.

#### 6.0h What the owner is told

The catch-up states of ADR 0047 §4.5 keep their meanings. Discussion adds two facts and never uses "behind".

| What's true on Jo's node | What he's told | Is it a fault? |
| --- | --- | --- |
| It holds replies from its horizon on | "Keeps replies since 16 November" | No. It's what the node does |
| It let part of a thread go, or never listed its older part | In the thread: "Earlier replies aren't kept on this node", with a way to fetch them | No |
| It hasn't yet read a peer's list to its end | "Catching up" | No, it passes |
| No peer answers | "Nobody answered just now; still trying" | Not the node's |
| A record the community is checked by found no room | "Out of date: it needs more room" | Yes: the owner has to act |

A node can't know of replies no peer listed to it, so it never says a thread is complete. It says what it holds and since when.

### 6.1 Placements and receipts

Two new kinds, in the content scope.

```text
placement {
    post,        // the original signed post's object ID
    media,       // the files the post uses: hash and size of each
    authority,   // writer { writer_basis, member_basis }, or sponsorship { sponsorship }
    after,       // the placement withdrawal this one follows, if it puts the post back (6.3)
}

receipt {
    placement,     // the placement's ID
    member_basis,  // why the witness was a recognized member then
}
```

**A placement** is signed by the post's author. Its content is the post itself: an original post, not a reply and not a reshare. A node that takes a placement with its post checks that the ID is the post's, that one identity signed both, and that `media` lists the post's files. Distribution reads the files from `media`, as it reads them from a fixture note today, so nothing in how files are fetched changes. The thread's ID is ADR 0045's. One thread per post and community (decision 31): a second placement of the same post while one stands is refused, and on a tie the lowest ID stands.

**Authority** is named, as a sponsorship names its own (ADR 0048 §5.5). A Writer, Moderator or Founder names why they are one and why they were a recognized member at the placement's date. Anyone else names a sponsorship: it must count by what it names, be for this post and author, and be dated at most 14 days before the placement.

**A receipt** is how a placement gets a time nobody on either side of it chose (decision 33). A recognized member's node signs one by itself, the first time it takes a placement, when all of this is true by its own clock:

- the placement is dated at most 24 hours back and at most 10 minutes ahead;
- its post is here and checks;
- the author, or the sponsor, could still do it now, as this node's records show: a Writer with standing, or a sponsor who could still sponsor and whose sponsorship this node holds no withdrawal of;
- the witness is neither the author nor the sponsor, and holds fewer than two receipts for it already.

**A placement counts** when its authority checks at its own date by what it names, and two receipts are held for it, by different recognized members, each dated within 24 hours after it. Then it counts on every node and for good. This is the rule ADR 0048 left to stage 6:

- Alice sponsors Kim's post and withdraws. Kim places it. Bob's node saw the placement first and signs. Jimmy's saw the withdrawal first and doesn't. Whether the thread stands is whether two members' nodes saw the placement first, and every node reaches the same answer from the same receipts. Neither Kim's date nor Alice's decides it.
- Alice resigned as Writer last month and now signs a sponsorship dated two months back. Her basis covers that date. No honest witness signs: by its own records she can't sponsor now.
- Everything a sponsor or author does after the receipts (withdrawing, leaving, resigning, lapsing, and discipline from stage 10) stops later placements and never this one.

**Meanwhile.** A node that took a placement within 24 hours of its date, and found its authority good by its own records, shows and serves it at once: otherwise no witness could see it. If two receipts haven't come 72 hours after its date, the node stops showing and serving it, and the replies under it, until they do. The author's own node tells its owner "not yet confirmed". A node that meets a placement later goes by the receipts alone.

**Receipts belong to their placement.** A node keeps at most four for one placement. A receipt's named vouchers are kept with it, as a sponsorship's are, until stage 7.3's roster anchors give a shorter proof.

### 6.2 Replies

One new kind, in the discussion scope.

```text
reply {
    thread,       // the thread's ID
    parent,       // the placement's ID, or another reply's
    declaration,  // its author's participation declaration
    text,         // BLAKE3(salt ‖ text)
}
```

**Who may reply** is anyone who subscribed: the reply names its author's declaration, which must be by the same identity, in the same community, and dated at or before the reply. Members name theirs too. Standing decides how much room a reply may have (6.0d, 6.0e), never whether it's valid, so a reply names no vouchers and keeps none.

**Declarations open as evidence only.** A node serves Kim's declaration by its ID to a node asking for it, when it holds a reply of hers that names it. It never lists declarations, so there is no list of a community's subscribers to read, only the authors of replies, who are public by replying (decision 35). A declaration is kept while a reply naming it is, and goes with the last. Other people's withdrawals of their declarations stay closed: leaving doesn't undo what someone said (Doc 25).

**The checks,** in the one checking path: the signature; the kind's fields and size; the evidence is here; the parent is here and in the same thread and community; the thread's placement counts, or is shown meanwhile; the thread wasn't closed to this reply (6.3); the limits of 6.0e; room. A reply whose evidence or parent isn't here yet waits in the pending table, as records do now. One that fails a check is refused. One stopped by a limit or by room is only not held.

**Order.** Replies to the same parent are shown oldest first by signed date, then by ID (Doc 42). The app's ranking, if any, is local.

### 6.3 Deletion, withdrawal and closing

- **Kim deletes her reply:** 6.0g. Her text goes; the record stays and shows "[Deleted]"; what answered it stays under it.
- **Alice deletes her post.** Her node writes the ordinary delete (ADR 0019) for her followers and, in each community where it placed the post, a community `delete` of the placement. Every node that learns of either stops showing and serving the post under that placement and lets go of the placement's holds on its files. Files another placement or a follower relationship still holds are untouched, as now. The placement record stays and shows "Original post deleted by author", and the discussion goes on. Nothing brings the post back: once a placement is deleted, its thread takes no new placement (decision 40).
- **Alice withdraws a placement** with `placement_withdrawal { placement }`: this community only, and the same effect there, shown as "Original post withdrawn". She puts it back with a new placement naming the withdrawal in `after`: the same thread, fresh authority, fresh receipts (decision 40). Withdrawals and returns are a chain, read as ADR 0048 reads leaving and rejoining: each link checked against the one it names, and a fork settled by the lowest ID. A withdrawal belongs to its placement.
- **A moderator closes a thread** with `thread_closure { thread, after }` and reopens it with `thread_reopening { closure }`, in the moderation scope, which opens for these two kinds. `after` names the reopening a second closure follows, so these are a chain too. In stage 6 a moderator is a founder, as in stage 5; stage 10 brings the full rules and hiding and removing. A node that has held a closure for 72 hours takes no more replies in that thread, whatever date they carry. Before that it takes only replies dated before the closure. A node that first meets the thread closed takes the replies its peers hold that are dated before the closure.

### 6.4 Reading

- **Joining.** Jo's node reads administration, moderation and membership as now, then every placement, then replies since its horizon. He sees the community's threads and the last month of talk without listing its history.
- **Opening an older thread.** The node asks a peer for `thread`, then `get`, and keeps what comes as opened. It asks through the viewing endpoint, as it does for a file the owner opens (ADR 0047), not from the endpoint its automatic work uses.
- **Visitors** read through the private viewing endpoint (ADR 0024, decision 37). It answers `ids`, `get`, `path` and `thread` for the content and discussion scopes of the communities the node carries, and nothing else. It takes nothing in. What a visitor's node reads goes to its private cache, not to a community store, and is never served on.
- **No pushes.** A reply spreads by pulls, 3 minutes a hop. If the measured delay is too long, pushing one's own new reply to partners is the next step, as its own decision.

### 6.5 The measured run

Report: `docs/testing/p12-threads.md`. Its marks are written after exploratory small worlds have sized the provisional numbers here, and before the formal run, as [Doc 25 G](../25-p12-5-thread-admission-and-nested-replies.md#p125g--simulation-and-validation) asks. The tiers are the usual ones: node tests, small worlds of 20 to 50, scaling worlds of 100 to 250, and one formal run. Each aim above gets at least one part:

| Aim | Part |
| --- | --- |
| 1 | Newcomers reply with the author's and every moderator's node off |
| 2 | Replies delivered out of order, twice, and across restarts; every node derives the same tree |
| 3 | Deletes that arrive late, first, and from a peer that's out of date; a deleted root |
| 4 | One identity flooding; a thousand free identities flooding; chains thousands deep and replies thousands wide; what honest members' discussion and files lose (the aim is: nothing) |
| 5 | A small budget in a busy community: the horizon moves, nothing is shown as behind; a newcomer's time to read the last 30 days |
| 6 | A placement and a withdrawal racing; a backdated sponsorship; two colluding witnesses, recorded as the stated limit it is |
| 7 | The stage 4.6 distribution marks and ADR 0028's reply tests, unchanged |
| 8 | A visitor's reads leave no public identity on any node's records |

Measured alongside: bytes a new reply costs each node, how long a reply takes to reach 95% of subscribers, and the pending table under missing parents.

### 6.6 The app

Its requirements get their own document with 6.6, as Doc 44 did for 4.7. From this record it needs: the two facts of 6.0h in the node's answers, "not yet confirmed" for a placement's author, the three placeholders, and fetching a thread's earlier replies.

### Rights

Added to ADR 0045's table.

| Kind | Scope | Evidence | Context | Who may write | Who may read from a node |
| --- | --- | --- | --- | --- | --- |
| `placement` | content | the founding record; its authority's records | the withdrawal in `after` | the post's author, with authority | anyone |
| `receipt` | content | the founding record; its `member_basis` | its placement, which it belongs to | a recognized member, not the author or sponsor | anyone |
| `placement_withdrawal` | content | the founding record | its placement, which it belongs to | the placement's author | anyone |
| `reply` | discussion | the founding record; its declaration | its parent | anyone with a declaration | anyone |
| `participation` | membership | the founding record | none | the subscriber | by ID, as evidence of a held reply; never listed |
| `thread_closure`, `thread_reopening` | moderation | the founding record; the moderator's office; the link it names | none | a moderator | anyone |

`delete` is allowed for a reply and a placement, by its author, and refused for a receipt, a placement withdrawal, a closure and a reopening.

## What changes in the code that exists

Every change to sync, to what's let in, and to storage that stage 6 needs from code already on main. Each is its own change with node tests, made after stage 4.6 is accepted and the cleanup and the tag-index correction are merged, and before 6.1.

| # | Change | Where | Why |
| --- | --- | --- | --- |
| 1 | Links are evidence or context; only evidence makes a record essential | `dependencies()` in `osp-proto`; `community_deps`; `ESSENTIAL` | 6.0a |
| 2 | `participation` is essential only when it's the owner's own; a delete of a structure record isn't essential | `ESSENTIAL`, `REMAINS` | 6.0e, 6.0g |
| 3 | Letting records go makes no new epoch, and letting discussion go doesn't reset the node's own cursors | `next_epoch`, `reset_cursors` and their callers | 6.0f |
| 4 | The budget asks each domain what it can let go; standing's voucher upkeep moves behind the same questions | `community_budget.rs`, `db/community_budget.rs`, standing's trimming | 6.0d; Doc 43's review |
| 5 | `ids` takes `since` and lists author and date; `get` carries content; `path` and `thread` | `osp/community/0`; `community_ids` | 6.0f |
| 6 | The cursor passes records not taken for a limit or the horizon, without marking behind; a delete is fetched with its record | `Pull::run`, `fetch_lacking`, `cursor_after` | 6.0f, 6.0g |
| 7 | A structure record that was deleted is still served, without its content | `SERVABLE` | 6.0b |
| 8 | Declarations are served by ID as evidence | `OWN_ONLY`, `SERVABLE` | 6.2 |
| 9 | Limits on intake by author and day; the newcomers' part; the split with files | the checking path; the budget | 6.0d, 6.0e |
| 10 | Tombstones with an end date, for structure records | `community_tombstones` | 6.0g |
| 11 | The moderation scope opens for two kinds; the viewing endpoint answers community reads | `SERVABLE`; the viewing endpoint | 6.3, 6.4 |

**What doesn't change:** how files are found, fetched, announced, held and let go among themselves; who is asked for a file and in what order; partners, referrals and introductions; standing and vouchers; follower sync; ordinary replies. The fixture note stays for tests and the simulator, which read files from it until placements exist.

## Order of building

1. **Before 6.1,** each its own PR: change 3 (epochs) with its test; change 1 (links); change 4 (the budget's questions, with the Doc 43 review); changes 5 to 7 (sync), which nothing uses until 6.2.
2. **6.1** placements and receipts: changes 7 and 11's content half; `placed` beside `Sponsored`.
3. **6.2** replies, with changes 2, 8, 9 and 10 **in the same PR as the kind itself.** Declarations never open without the limits, and replies are never taken without both.
4. **6.3,** then **6.4,** then exploratory worlds, the marks, **6.5,** and **6.6.**

## Tests

- **6.0a:** a chain of replies is ordinary to its top; letting it go takes it tip first; a community full of them isn't paused; a sponsorship's vouchers are still essential.
- **6.0b:** a reply's text that doesn't match its commitment is refused; a deleted reply's record and delete, with no text, give a newcomer the same tree; no text or salt is left in the database after a delete.
- **6.0c:** a reply isn't held without its parent; a thread shrinks from its tips; the horizon moves forward and never back; nothing let go is asked for again; the owner's own replies never go.
- **6.0d:** discussion stops taking copies' room at half; a wanted file takes discussion's room down to half; a member's reply never gives way to a newcomer's; one flooding newcomer loses its own replies first.
- **6.0e:** the 101st and the 11th reply of a day aren't held and aren't refused as bad data; a reply dated ahead isn't taken; a reply over a limit costs its sender nothing.
- **6.0f:** Bob lets a record go and takes it back, and Kim's cursor finds it with no new epoch; `since` lists nothing older; a flood is passed by without one `get`; a path of 250 comes in three pages; none of this marks a community behind.
- **6.0g:** the three cases of a delete before its record; Kim the newcomer's delete offered first; a tombstone ends after 30 days; a delete reaches a node whose cursor passed the reply.
- **6.1:** a placement counts with two receipts and not with one, or with two from one member, or with the author's or sponsor's; the race with a withdrawal comes out the same on every node; a backdated sponsorship gets no honest receipt; a placement not confirmed in 72 hours stops being shown.
- **6.2 and 6.3:** a reply across threads is refused; a reply into a thread closed 72 hours ago isn't taken; a deleted and a withdrawn root keep their replies; a placement put back is the same thread.
- **Regression:** ADR 0028's replies, follower sync and the distribution node tests pass unchanged.

## Choices for the maintainer

Each with what I'd choose, as the developer who has to build it, and why.

1. **Content beside the record, or inside it.** Leaning: **beside** (6.0b). It costs a commitment check and content in `get` answers. Inside is less to build, but then a deleted reply's place in its thread is known only to nodes that held it. A node that joins later has to take it from the delete, on the author's word, or from a peer, on the peer's. Mallory can then move the replies under her deleted reply somewhere else on new nodes.
2. **A reply held only with everything above it, or holes allowed.** Leaning: **only with everything above it** (6.0c). Every held reply can be shown in place and is checked against its real parent, and opening a thread never has to fetch anything inside the horizon. The cost is that keeping one deep reply keeps its path. With holes a node keeps less, but must store replies it can't check against their parents, and reading a thread sends requests that follow what the owner reads.
3. **The horizon: 30 days at joining, forward only, older threads on demand.** Leaning: **yes,** with 30 days provisional. Filling room in the background with older history is stage 12's.
4. **Discussion and files split at half; newcomers' replies a tenth of discussion's half.** Leaning: **both,** provisional, sized by exploratory worlds. The other ways: replies rank as records do now and may take every copy's room, which lets talk push a community's files off small nodes; or replies rank below files, which lets files leave a talking community no room to talk. This adds a place to ADR 0047's order and changes none of its places.
5. **Daily limits of 100 and 10, checked on intake; 4,000 bytes of text.** Leaning: **yes,** provisional.
6. **A reply names only its author's declaration.** Leaning: **yes.** Standing decides room, not validity. Naming vouchers in every reply would pin voucher chains by the reply and bring back, through evidence, the growth 6.0a removes.
7. **Receipts: two witnesses, any recognized member but the author and sponsor, 24 hours, 72 hours.** Leaning: **yes,** with one question I can't settle alone: **a community with fewer than three recognized members can't confirm a placement at all.** Stage 6 runs on fixtures with four founders, so it doesn't bite yet. For stage 9 the ways are: founding needs at least three members; or a founder's own placement needs no receipts while there are fewer than three. I'd take the first.
8. **A closed thread: 72 hours, then no reply whatever its date.** Leaning: **yes,** with [its limit](#stated-limits) stated.
9. **A deleted post reaches a community by its author's node writing a community delete.** Leaning: **yes,** and any node holding the ordinary delete stops showing the post on its own. The other way is carrying the ordinary delete itself through community sync, so any follower's node could bring it in. That needs a record that isn't a community record in the community store, in several communities at once under one ID.

## Stated limits

- **Two members who collude with an author can confirm a placement that shouldn't count.** Decision 33 accepted this. It costs two recognized members' keys, and the receipts name them.
- **A placement keeps the evidence behind it,** and each of its receipts keeps its witness's vouchers. Those are essential, so essential bytes grow with the number of threads, by something like 10 to 20 KB a thread (an estimate from the records' sizes, not measured). Only Writers and sponsored authors add threads. Stage 7.3's roster anchors and stage 12's retention are what shorten it; 6.5 measures it.
- **Enough free identities make newcomers' replies short-lived.** Every newcomer gets the same small part of the newcomers' room, and Mallory can make that part smaller than one reply. Members' discussion, files and the community's records lose nothing. The way out for a real newcomer is the one the design already has: standing, earned by a node that serves.
- **A reply dated before a closure can reach a node that never saw the thread open,** from a peer willing to serve it. Nodes that saw the closure don't hold it and don't pass it on. Removing it is stage 10's.
- **After a tombstone ends, a peer that's out of date can bring deleted text back to a node that no longer holds the thread,** until the delete arrives again. A node that never saw the delete is in the same place today.
- **A node whose clock runs more than 10 minutes ahead has its replies passed by** until its clock is right.
- **No node is promised the whole discussion,** and no reply is promised a place on every node (decision 36).

## Consequences

- A community's talk can't make any of its records permanent, pause it, or take its files' room past half.
- Sync stops listing a community's whole history to newcomers, and stops starting over when a peer lets records go.
- The store gains content kept beside records, a sixth scope, and two requests. `osp/community/0` changes shape, which is fine before a public release.
- Stage 5's sponsorships get the ordering rule they were waiting for, and placements can be enabled.
- Stage 10 gets the shape it needs for hiding and removing: content that stops being served under a record that stays.
- Stage 4.7's app answers gain two facts about discussion. Its screens for files are untouched.
