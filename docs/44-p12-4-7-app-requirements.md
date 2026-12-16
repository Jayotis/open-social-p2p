# P12 stage 4.7: app requirements (draft)

**Status:** A draft for the maintainer's review, 2026-12-16. Nothing here is built or approved. It sets stage 4.7 of the [build plan](42-p12-build-plan.md#stage-4--subscriptions-and-community-hosting-docs-23-34-adr-0047) against stage 4 [as built](43-p12-community-distribution-as-built.md), because [ADR 0047 §4.7](decisions/0047-community-subscriptions-and-hosting.md#47-the-app) was written for the design tried first and some of its wording no longer fits. Product scope: [Doc 28](28-p12-8-front-page-interface.md), parts C and H, and [Doc 39](39-p12-technical-front-page-interface.md). Building waits for stage 4.6's acceptance and for the maintainer's answers to the [questions](#questions-for-the-maintainer) below.

## What 4.7 is

Three things in the app, behind the Front Page switch in Advanced:

1. **The subscribe sheet:** what Kim reads before her node starts working for a community.
2. **Her subscriptions:** each one's state, what it holds, anything she should know, and Pause, Resume and Unsubscribe.
3. **The community budget,** under You → Home node: her one limit for all communities, and what each takes of it.

The node does all the work. The phone shows state and carries her decisions, and it never talks to a community's nodes.

**It isn't** the community page, discussions or the composer (stage 6), membership status (stage 5.7), founding (stage 9) or preservation storage (stage 9b).

## What exists to build on

| What | Where | State |
| --- | --- | --- |
| Subscribe, pause, resume, unsubscribe, add a contact, set a community's limit, list subscriptions | The node's requests, used today by `osp-cli community` | Built and tested (4.1–4.5) |
| Each subscription's state, catch-up state, bytes of files and of records, share, limit, files held, and messages | The answer to the list request | Built |
| The Front Page tab, showing emerging groups | `app/lib/screens/front_page_tab.dart` | Built (stage 3.5) |
| You → Home node, with Carrying and Advanced details | `node_summary_screen.dart`, `carrying_screen.dart` | Built |
| The phone's bridge: the Rust layer between the screens and the node | `app/rust/src/api/osp.rs` | No community functions yet |
| A community to subscribe to | – | None in a release build before stage 9. Test builds make fixtures. |

## What the architecture changes in ADR 0047 §4.7

Four things found while checking §4.7 against the code:

1. **No request reads or changes the budget.** §4.7 says "the quota goes through the existing config request". There isn't one for storage. The node can change the budget while running, and fits its copies to it at once, but only tests call that, and nothing saves the new value. The nearest thing built is Carrying's settings, which apply at once and are saved in the node's config file.
2. **"Files under the target" belongs to the design tried first.** The list still counts, for every subscription, the files with fewer than 3 copies confirmed elsewhere. Nobody confirms copies that way any more, so the number means nothing. The app mustn't show it.
3. **"Copies will be released, the scarcest last" is no longer true.** A lowered budget lets go at once of the copies used least lately.
4. **The messages are English sentences made on the node.** Elsewhere the app writes the words from what the node reports, as the Carrying screen does.

## Requirements

### R1. The subscribe sheet

Shown before the node does anything. Subscribing takes one deliberate tap on it; nothing subscribes by browsing, opening or viewing.

It must say, in plain words and without scrolling on a small phone:

| It says | Because the node does this |
| --- | --- |
| Your node keeps part of this community's posts and media, and sends them to other subscribers | It pulls records, fetches new posts' files, and serves what it holds |
| It works while your phone is off, and it needs your node to stay on | The node does it, every 3 minutes, on its own. A node that's off contributes nothing and falls behind. |
| It uses your node's storage, up to your community budget (the figure), shared with your other communities | One budget, shared out level |
| It uses your node's upload, within the limits you set for it | Serving keeps to the node's upload and places |
| Other subscribers' nodes can learn that your node carries this community, and which of its files it holds | Her node's media endpoint, tied to her public identity, introduces itself, is passed on in referrals, and announces the new posts' files it holds |
| It doesn't show anyone what you open or read | New posts' files are fetched by every node on its own. Opened files come through a separate throwaway endpoint, and are never announced. |
| Nothing is posted or shared under your name, and it doesn't make you a member | Subscribing is private. Standing comes only from stage 5's vouchers. |
| You can pause or leave at any time, and leaving takes effect at once | Pause and unsubscribe, as built |

- **The budget figure** on the sheet links to the budget screen (R3).
- **It mustn't say** that files are kept safe, backed up or preserved, that a number of copies is kept, or that she's anonymous. None is true of stage 4: copies turn over, and a relay sees one address behind all of a node's endpoints.
- **After the tap** the sheet shows Checking: the node is reading the community's founding record, for at most 10 minutes. Then Active. If the check fails or nobody answers, it says so, and nothing is left on the node.

### R2. Subscriptions

A list, and a page for each.

**Each subscription shows:**

| What | From | Words |
| --- | --- | --- |
| State | `state` | Checking · Active · Paused |
| Whether it shows anything yet | `catch_up` | "Catching up" · "Nobody answered just now; still trying" · "Out of date: it needs more room" |
| Media held | `held_bytes`, `files` | "1.2 GB in 340 files" |
| Records | `records_bytes` | "38 MB of posts and records" |
| Its share of the budget | `share_bytes`, `limit_mb` | "2.5 GB share" or "limited to 1 GB" |
| Since | `since_ms` | "Subscribed 3 weeks ago" |

**What Kim should know,** one line each, only when it applies:

| Condition on the node | What the app says | What she can do |
| --- | --- | --- |
| Its records alone need more room than its share | "Paused: its posts and records need more room than its share" | Raise the budget, raise its limit, or unsubscribe from something |
| An essential record found no room | "Out of date: it needs more room to stay up to date" | The same |
| A wanted file doesn't fit | "Wants more room than its share" | The same, or nothing: the node carries on with what fits |
| The oldest membership vouchers went for room | "Keeps only recent membership history" | Raise the budget |
| Her own post's record found no room | "No room for your post here: this community's share holds only your own posts and records it can't do without" | Raise the budget |
| Free disk is under 2 GiB | "Your node's disk is nearly full: community copies were let go, and nothing is fetched until there's space" | Free space on the node |
| Her own membership records aren't settled on this node | The node's two messages for it, as stage 5.7 words them | Wait |

**Actions:**

- **Pause.** Says: "Your node stops fetching and sending for this community, and keeps what it holds." Takes effect at once.
- **Resume.**
- **Unsubscribe.** A confirmation that says what happens: the node stops at once, the copies it held for this community go unless another community or her own posts keep them, and her own posts' files stay. **If she's a recognized member,** it also says that leaving is public: her node signs a withdrawal other members' nodes will see, and rejoining takes at least 24 hours. The node knows which case applies; the app asks it before showing the confirmation.
- **Add a contact:** a node to reach this community through, by its code. For a subscription with nobody answering.
- **Limit this community:** an optional cap in the advanced part of its page (R3).

**The list is never a scoreboard.** No ranks, no counts of what was sent to others, no comparison between communities or with other people.

### R3. The community budget

Under You → Home node, a row "Communities: 3.1 of 10 GB" that opens the screen.

- **The budget:** one figure, changeable. The node's own value is 10 GiB unless she set it.
- **Used:** what's on disk for communities, counted once. A file held for two communities is one file on disk, and the screen says so where the shares add up to more than the total.
- **Each community's share:** its media, its records, and its limit if she set one.
- **What lowering does,** said before she confirms: "Your node lets go at once of copies over the new budget, the ones used least lately first. Posts and records are kept before copies. Your own posts' files are never touched."
- **Limits per community** sit behind an "advanced" fold. A limit only caps: it never raises a share past the budget.
- **Files she opened** keep their place before automatic copies, up to half a community's room for media. The screen says this in one line; it shows no list of what she opened.
- **It applies at once and is saved,** so it holds after the node restarts.

### R4. What the phone needs from the node

| Need | Today | Required |
| --- | --- | --- |
| Subscribe, pause, resume, unsubscribe, contacts, limits, list | Node requests exist | Bridge functions for each |
| Read the budget and what's used | Nothing | A request, or fields on the node summary |
| Change the budget | Nothing saved; a runtime call for tests only | A request that applies at once and saves it, as Carrying's does |
| Whether unsubscribing would sign a public withdrawal | Nothing | A field on each subscription: recognized member or not |
| The disk floor's state | Not reported to the owner | A field with the budget |
| The messages | English sentences from the node | See [question 2](#questions-for-the-maintainer) |
| "Files under the target" | Computed on every list | Not shown. Its removal is a code change proposed in the consolidation review |
| The subscribe sheet's facts: the community's name, and that its founding record checks | The founding record, once pulled | Enough of it in the answer to subscribe to show a name |

The app–node interface is the project's own and versioned with the app. None of this changes the protocol between nodes.

### R5. Honest state

- **Every action shows its real outcome:** done, waiting for the node, or refused with the reason. A tap is never shown as done before the node answers.
- **When the phone can't reach the node,** the screens show the last state it read, marked as such, and actions wait or fail visibly. Whether subscribe and unsubscribe queue for later is [question 4](#questions-for-the-maintainer).
- **Numbers are the node's.** The app computes no storage figure of its own.

### R6. Testing

- **Until stage 9, real builds have no community to subscribe to.** The screens are tested against a node built with the test-only fixtures: a fixture community founded on one lab node, subscribed to from another, through the phones.
- **Widget tests** for each state and message in R2 and R3, from fixed answers.
- **On devices:** subscribe, pause, resume, lower the budget below what's held, unsubscribe, with the node's own tables read back to check each screen told the truth.
- **The sheet's claims** are checked against Doc 43 whenever distribution changes: a claim the code stops backing is a defect in the sheet.

## Not in 4.7

| What | Where it goes |
| --- | --- |
| Finding a community to subscribe to; the community page | Stages 6 and 9: until then a subscription starts from a code or a test fixture |
| Joined and New views, reading and opening posts | Stage 6 |
| Membership status and progress | Stage 5.7 |
| Activity entries for subscriptions | With stage 5.7's |
| Offering preservation storage | Stage 9b |
| Priorities between communities beyond a limit | Not built on the node; Doc 28 lists it as optional |

## Questions for the maintainer

Each with what I'd do, for a yes or a change.

1. **The budget request.** Add one request that reads the budget, what's used and the disk floor's state, and one that changes the budget and saves it, modelled on Carrying's. *Recommended.* The other way is to show the budget read-only in 4.7 and leave changing it to the node's config file.
2. **Messages as codes.** The node reports each condition as a named value and the app writes the sentence, as the Carrying screen does. The node keeps its sentences for the command line and its log. *Recommended:* the app's words can then be corrected without a node release.
3. **The sheet's sentence on what others can learn.** The table in R1 keeps §4.7's wording: other subscribers' nodes can learn that her node carries the community and which of its files it holds. Is that the sentence, or should it also say that the nodes of authors whose files she holds are told (hosting notifications), while those stay on?
4. **Queueing while the node is out of reach.** Doc 39 asks for subscribe and unsubscribe to queue for reconnection. *Recommended for 4.7:* don't queue. Subscribing needs the node to check the founding record, and a queued unsubscribe that signs a public withdrawal later is a surprise. The buttons are disabled with the reason while the node can't be reached.
5. **Where subscriptions live.** *Recommended:* a "Subscriptions" row on the Front Page tab, which is where stage 6's Joined view will be, with the budget under You → Home node as the plan says. Both stay behind the switch.
6. **A node that's often off.** The sheet only says the node needs to stay on. The node doesn't measure how much it's away today. Should 4.7 do more, or leave it to a later stage?
7. **When to build.** *Recommended:* after 4.6 is accepted and the consolidation's deletions are done, so the bridge is written once against the interface that stays. The requests 4.7 needs don't depend on any mechanism whose fate is still open.

## How 4.7 is judged done

- Every row of R1's table is on the sheet, and each is true of the node as built.
- Each state and message in R2 and R3 has been seen on a device, caused on purpose on a lab node.
- Lowering the budget below what's held lets go at once, the screen says what went, and her own posts' files are all still there.
- Unsubscribing as a recognized member shows the public-withdrawal warning; as a plain subscriber it doesn't.
- Nothing on any screen ranks, scores or compares.
- With the Front Page switch off, nothing of this shows.
