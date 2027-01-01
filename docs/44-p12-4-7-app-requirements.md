# P12 stage 4.7: app requirements

**Status:** Accepted by the maintainer on 2026-12-16, with [the answers](#the-maintainers-answers-2026-12-16) recorded below. Built after stage 4.6's acceptance and the cleanup, against the interfaces that remain: the node's requests (R4) and the screens, wired behind the Front Page switch, with widget tests. **Accepted for the prototype by the maintainer on 2026-12-23,** after checks on two phones; [the acceptance](#stage-47-accepted-for-the-prototype-2026-12-23) lists what is still to be seen on a device and what waits for later stages. Added 2026-12-22, from [ADR 0047's amendment of that day](decisions/0047-community-subscriptions-and-hosting.md#part-3-subscribing-through-several-contacts), part 3, and marked where it stands: several nodes to ask, what each did, the time left, *Cancel*, and the notice when nobody is left to ask. Added 2026-12-23, from parts 4 and 5 of the same amendment and marked the same way: the two notices of a node with no node to pull from, or one, and her contacts ([what's still to be seen](#contacts-and-the-two-notices-added-2026-12-23)). This document sets stage 4.7 of the [build plan](42-p12-build-plan.md#stage-4--subscriptions-and-community-hosting-docs-23-34-adr-0047) against stage 4 [as built](43-p12-community-distribution-as-built.md), because [ADR 0047 §4.7](decisions/0047-community-subscriptions-and-hosting.md#47-the-app) was written for the design tried first and some of its wording no longer fits. Product scope: [Doc 28](28-p12-8-front-page-interface.md), parts C and H, and [Doc 39](39-p12-technical-front-page-interface.md).

## What 4.7 is

Three things in the app, behind the Front Page switch in Advanced:

1. **The subscribe sheet:** what Kim reads before her node starts working for a community.
2. **Her subscriptions:** each one's state, what it holds, anything she should know, and Pause, Resume and Unsubscribe.
3. **The community budget,** under You → Home node: her one limit for all communities, and what each takes of it.

The node does all the work. The phone shows state and carries her decisions, and it never talks to a community's nodes.

**Kept simple** (the maintainer, 2026-12-16). No screen shows protocol counters, counts of copies, rankings of who distributes what, or a score of progress toward membership.

**It isn't** the community page, discussions or the composer (stage 6), membership status (stage 5.7), founding (stage 9) or preservation storage (stage 9b).

## What exists to build on

| What | Where | State |
| --- | --- | --- |
| Subscribe, pause, resume, unsubscribe, add a contact, set a community's limit, list subscriptions | The node's requests, used today by `osp-cli community` | Built and tested (4.1–4.5) |
| Each subscription's state, catch-up state, bytes of files and of records, share, limit, files held, and messages | The answer to the list request | Built |
| Free space on the node's disk | The node's status answer | Built |
| The Front Page tab, showing emerging groups | `app/lib/screens/front_page_tab.dart` | Built (stage 3.5) |
| You → Home node, with Carrying and Advanced details | `node_summary_screen.dart`, `carrying_screen.dart` | Built |
| The phone's bridge: the Rust layer between the screens and the node | `app/rust/src/api/osp.rs` | No community functions before 4.7 |
| A community to subscribe to | – | None in a release build before stage 9. Test builds make fixtures. |

## What the architecture changes in ADR 0047 §4.7

Four things found while checking §4.7 against the code:

1. **No request reads or changes the budget.** §4.7 says "the quota goes through the existing config request". There isn't one for storage. The node can change the budget while running, and fits its copies to it at once, but only tests call that, and nothing saves the new value. The nearest thing built is Carrying's settings, which apply at once and are saved in the node's config file. Decided: two requests modelled on those ([R4](#r4-what-the-phone-needs-from-the-node)).
2. **"Files under the target" belonged to the design tried first.** The list counted, for every subscription, the files with fewer than 3 copies confirmed elsewhere. Nobody confirms copies that way any more, so the number meant nothing. The app never shows it, and it was removed from the node with that design.
3. **"Copies will be released, the scarcest last" is no longer true.** A lowered budget lets go at once of the copies used least lately.
4. **The messages are English sentences made on the node.** Elsewhere the app writes the words from what the node reports, as the Carrying screen does. Decided: the node reports named conditions and the app writes the words.

## Requirements

### R1. The subscribe sheet

Shown before the node does anything. Subscribing takes one deliberate tap on it, and the button comes after everything the sheet says. Nothing subscribes by browsing, opening or viewing.

It says three things, in short plain sentences. Each line is there because the node does what the right-hand column says.

**What her node will do**

| It says | Because the node does this |
| --- | --- |
| Your node keeps part of this community's posts and media, and sends them to other subscribers | It pulls records, fetches new posts' files, and serves what it holds |
| It works while your phone is off. Your node is meant to stay on all the time | The node does it on its own, every 3 minutes. A node that's off contributes nothing and falls behind |
| It uses your node's storage, up to your community budget (the figure), shared with your other communities | One budget, shared out level |
| It uses your node's upload, within the limits you set for it | Serving keeps to the node's upload and places |
| You can pause or leave at any time, and it takes effect at once | Pause and unsubscribe, as built |

**What others can learn**

| It says | Because the node does this |
| --- | --- |
| Taking part can be seen, and it's tied to your public identity. The nodes yours works with can learn that your node carries this community, and which of its new posts' files it holds | Her node's community media endpoint is bound to her public identity. It introduces itself, is passed on in referrals, announces the new posts' files it comes to hold, and asks peers about ones it lacks |
| What you open yourself is asked for separately from that automatic work, and is never announced. That makes it harder to tie to you. It doesn't make it impossible | Every subscriber's node fetches new posts' files on its own, so holding one says nothing of what she opened. A file she opens comes through a throwaway endpoint that nothing automatic uses. The node that sends it learns that someone took it. A relay sees one address behind all of a node's endpoints, and timing can suggest which are one node's |

**What it signs for her**

| It says | Because the node does this |
| --- | --- |
| Your node signs some records with your identity, on its own. If two members' nodes vouch for yours because it helped them, you become a member. Those vouchers are public and name you | [ADR 0048](decisions/0048-community-standing-and-sponsorship.md#52-membership-vouchers): a member's node issues a voucher for a node that did checked work for it on 3 days in 30, and two vouchers from different members make a Reader |
| As a member, your node vouches for members whose nodes help yours. Those vouches are public. What your node received stays private | The same. Vouching is on unless she turns it off: the node has the switch, and the app gets it with stage 5.7 |
| If you've become a member, leaving is public: your node signs a withdrawal other members' nodes will see | [Leaving and rejoining](decisions/0048-community-standing-and-sponsorship.md#leaving-and-rejoining) |
| None of that is a post. Nothing is published as content under your name unless you post it | Membership records say who is a member and who vouched for whom. The note that she subscribed is signed and kept on her own node, and shown to nobody |

- **The budget figure** on the sheet links to the budget screen (R3).
- **It mustn't say:**
  - that files are kept safe, backed up or preserved, or that a number of copies is kept: copies turn over;
  - that she's anonymous, or that nobody can tell what she opens or reads;
  - that nothing is signed in her name.
- **No uptime figure.** The sheet says the node is meant to stay on, and nothing more. The app shows no measure, score or statistic of how much a node is on.
- **The nodes to ask** (added 2026-12-22). Under all of that, just above the button: the nodes the community's code names, in the order they'll be asked. She can take one off, and there's a field for another node's code, up to 8 in all. Nothing is sent before the button. A mistyped code is said to be one there and then.
- **After the tap** the sheet shows Checking: the node is reading the community's founding record, for at most 10 minutes. Then Active. If the check fails or nobody answers, it says so, and nothing is left on the node.
- **While it checks** (added 2026-12-22) she reads what each node did, the time left, and *Add a contact* and *Cancel*. The node's answers and its count of the time are what's shown, and nothing is guessed.

| A node | The sheet says |
| --- | --- |
| Hasn't been asked | Not asked yet |
| Didn't answer | No answer (asked twice). It's asked again a few minutes later, up to 4 times |
| Was busy | Busy (asked once). The same |
| Answered without the community | It answered, and isn't serving this community |
| Sent a founding record that fails | It sent a founding record that failed its checks |
| Sent the community | Then she's subscribed |

- **When every node has said no,** it says that her node has nobody else to ask, and to add a contact or cancel. The check stays open for that until its 10 minutes.
- **When it ends** without a subscription (added 2026-12-22): 10 minutes passed, cancelled, or no room in her community budget. What each node did stays on the screen, and *Subscribe again* goes back to the button with the same nodes.
- **Cancel ends a check and never a subscription** (added 2026-12-22). A node may send the community in the moment she taps it. Then she's told that it was too late, that she's subscribed, and that *Unsubscribe* is how to leave.
- **Stage 5.7's line for this sheet** ("Members can see who vouched for whom") is taken in above, so the sheet is true of a node with standing from the day 4.7 is built.

**After the tap** (added 2026-12-23, from the checks on devices), how it goes takes the place of the text above, so it's in view from its start. *Add a contact* and *Cancel* stay at the foot of the screen, whatever the number of nodes. When the check ends she reads which node sent the community and what each other did, or why she isn't subscribed. After a refusal she's back at the button, with everything the sheet says above it.

### R2. Subscriptions

A "Subscriptions" row on the Front Page tab, where stage 6's Joined view will be, opens a list, with a page for each.

**Each subscription shows:**

| What | From | Words |
| --- | --- | --- |
| State | `state`, and the time left from `check` | Checking · Active · Paused. A new one: "Checking · About 7 minutes left" |
| Whether it shows anything yet | `catch_up` | "Catching up" · "Nobody answered just now; still trying" · "Out of date: it needs more room" |
| Media held | `held_bytes`, `files` | "1.2 GB in 340 files" |
| Records | `records_bytes` | "38 MB of posts and records" |
| Its share of the budget | `share_bytes`, `limit_mb` | "2.5 GB share" or "limited to 1 GB" |
| Since | `since_ms` | "Subscribed 3 weeks ago" |

**What Kim should know,** one line each, only when it applies. The node reports each condition as a named value, and the app writes the words:

| Condition on the node | What the app says | What she can do |
| --- | --- | --- |
| Its records alone need more room than its share | "Paused: its posts and records need more room than its share. It resumes by itself when there's room" | Nothing, or raise the budget or its limit, or unsubscribe from something, for room sooner. If she pauses it herself, it stays paused until her Resume |
| An essential record found no room | "Out of date: it needs more room to stay up to date" | The same |
| A wanted file doesn't fit | "Wants more room than its share" | The same, or nothing: the node carries on with what fits |
| The oldest membership vouchers went for room | "Keeps only recent membership history" | Raise the budget |
| Her own post's record found no room | "No room for your post here: this community's share holds only your own posts and records it can't do without" | Raise the budget |
| Free disk is under 2 GiB | "Your node's disk is nearly full: community copies were let go, and nothing is fetched until there's space" | Free space on the node |
| Her own membership records aren't settled on this node | The two conditions the node has for it, worded with stage 5.7 | Wait |
| It's checked again after a pause for room, and nobody is left to ask (added 2026-12-22) | "Not receiving this community. Your node has no node to pull it from. The 3 it tried didn't answer, or aren't serving it" (the number tried) | *Add a contact*, right under the notice |
| Her node has no node to pull it from, and its first tries didn't help (added 2026-12-23) | The same words. "Your node also goes on trying by itself" | The same |
| Her node has pulled it from 1 node only, or none, for 2 hours, and its first tries didn't help (added 2026-12-23) | "Receiving this community from 1 node only. Your node has found no other for 5 hours" | "Nothing you need to do: your node goes on looking. If you know another node that carries this community, you can add it as a contact" |

**Two kinds of notice** (added 2026-12-23). That nothing arrives is a warning: a warning sign, in the colour the app uses for errors. That it arrives from 1 node is something to know, like the others, with an information sign: in a community of two nodes it's so for good, and nothing is wrong. Both come within 3 hours. The warning gives way to the plain notice once 1 node serves the community, and with 2 both are gone, also from a page she has open. With 2 or 3 nodes her node goes on looking for more, and the app says nothing of it. While nothing arrives, or while it's paused, the page and the list don't say "Catching up".

**Actions:**

- **Pause.** Says: "Your node stops fetching and sending for this community, and keeps what it holds." Takes effect at once.
- **Resume.**
- **Unsubscribe.** A confirmation that says what happens: the node stops at once, the copies it held for this community go unless another community or her own posts keep them, and her own posts' files stay. **If she's a recognized member, or has been one since she last left,** it also says that leaving is public: her node signs a withdrawal other members' nodes will see, and rejoining takes at least 24 hours. (Somebody whose membership had lapsed was told "You're a member here" until 2027-01-01. Now it's "You've been a member here".) The node knows which case applies; the app asks it before showing the confirmation.
- **Add a contact:** a node to reach this community through, by its code. Her node tries it soon, and keeps it, to turn to again when it has too few others (revised 2026-12-23). It keeps 8 a community. With 8 kept, the app says before she adds another that it will be tried and not kept.
- **Her contacts** (added 2026-12-23): each node she gave, by the start of its code, with a button to remove it. Removing asks first. It says that her node no longer keeps that one as her contact, that a node the community comes from stays in use, and that one hers exchanged something with here in the last 90 days may be tried again. It shows the whole code, which she needs to give it again. *Add a contact* and her contacts stand right under the warning when nothing arrives, further down the page with 1 node or with nobody answering, and otherwise in the advanced part of the page.
- **A new one still being checked** (added 2026-12-22) has only *Add a contact* and *Cancel*, with what each node did. There's nothing to pause, limit or leave yet. One checked again after a pause for room is a subscription she has: it has *Unsubscribe*, with its confirmation, and no *Cancel*.
- **Limit this community:** an optional cap in the advanced part of its page (R3).

**The list is never a scoreboard.** No ranks, no counts of what was sent to others, no counts of copies, no protocol counters, no progress toward membership, and no comparison between communities or with other people.

### R3. The community budget

Under You → Home node, a row "Communities: 3.1 of 10 GB" that opens the screen.

- **The budget:** one figure, changeable. The node's own value is 10 GiB unless she set it.
- **It applies at once and is saved,** so it holds after the node restarts.
- **Two kinds of figure, never mixed:**
  - **Counted against the budget.** What the node's accounting charges each community: its records, and the files held for it, with the parts of files still arriving. A file held for two communities is charged to both. Her own posts' files are charged to none. These are the figures the budget limits, and the screen calls them that: "counted against your budget".
  - **On the disk.** What the node's disk really has free, which the node measures. It isn't the same number. A file charged to two communities is on the disk once. The database that holds the records takes more disk than the records' counted bytes: about five times as much in the one subscriber [measured](testing/p12-hosting.md#membership-vouchers-storage-2026-12-12). The screen never calls a counted figure "disk used".
- **Each community's share:** its media, its records, and its limit if she set one. All counted figures.
- **Free space on the node,** with the 2 GiB floor's state: under it, community copies are let go and nothing is fetched.
- **What lowering does,** said before she confirms: "Your node lets go at once of copies over the new budget, the ones used least lately first. Posts and records are kept before copies. Your own posts' files are never touched."
- **Limits per community** sit behind an "advanced" fold. A limit only caps: it never raises a share past the budget.
- **Files she opened** keep their place before automatic copies, up to half a community's room for media. The screen says this in one line; it shows no list of what she opened.

### R4. What the phone needs from the node

| Need | Today | Required |
| --- | --- | --- |
| Subscribe, pause, resume, unsubscribe, contacts, limits, list | Node requests exist | Bridge functions for each |
| Read the budget | Nothing | A request that gives the budget, the total counted against it, and the disk floor's state. Free disk space comes from the status answer, as today |
| Change the budget | Nothing saved; a runtime call for tests only | A request modelled on Carrying's: applied at once, saved in the node's config file, and still in force after a restart |
| Whether unsubscribing would sign a public withdrawal | Nothing | A field on each subscription: recognized member or not |
| Each subscription's conditions | English sentences from the node | A named value for each condition. The node keeps its sentences for the command line and its log |
| "Files under the target" | Gone: removed from the node with the design tried first | Nothing |
| How a check goes, and cancelling it (added 2026-12-22) | Unsubscribing, which would also end a subscription the check had just become | On each subscription being checked: what each node did, and the time left. A request for one check, which tells how it ended. A cancel that ends only a check |
| Too few nodes to pull from (added 2026-12-23) | Nothing | On each subscription: whether it's 1 node or none, for how long, and how many were tried. In a field of its own and not as a condition: an app can't read a list with a condition it doesn't know, and passes over a field it doesn't know |
| Her contacts, and taking one off (added 2026-12-23) | Contacts could be given, and neither read back nor removed | On each subscription: its contacts, in the order given. A request to remove one |
| The subscribe sheet's facts: the community's name, and that its founding record checks | The founding record, once pulled | Enough of it in the answer to subscribe to show a name |

The app–node interface is the project's own and versioned with the app. None of this changes the protocol between nodes.

**Built** (2026-12-19). Each row above as required: the budget's two requests, the named conditions, the recognized-member field and the community's name in the node; a bridge function for each in `app/rust/src/api/osp.rs`; and `app/lib/community_bridge.dart` giving the screens what they need from it. The name comes from the founding record once the node holds it. Until then, and in a release build, where no community can be founded before stage 9, the screens show the start of the community's code. The row added on 2026-12-22 was built that day ([as built](43-p12-community-distribution-as-built.md#how-a-subscription-is-checked)), and the two added on 2026-12-23 on that one ([as built](43-p12-community-distribution-as-built.md#a-node-short-of-leads)).

### R5. Honest state

- **Every action shows its real outcome:** done, waiting for the node, or refused with the reason. A tap is never shown as done before the node answers.
- **Nothing is queued while the node can't be reached.** Subscribe and unsubscribe are disabled then, with the reason. Subscribing needs the node to check the founding record, and an unsubscribe sent later could sign a public withdrawal at a time she didn't choose. This narrows [Doc 39](39-p12-technical-front-page-interface.md)'s decision 64 for these two actions.
- **When the phone can't reach the node,** the screens show the last state it read, marked as such.
- **What's open stays current** (added 2026-12-23, from the checks on devices). While she can see one of these screens, the phone reads her communities again every 10 seconds, or every 3 while a new subscription is being checked, and at once when she comes back to it or the phone reaches the node again. One read at a time. Nothing is read behind another screen or dialog, or with the app in the background. When the app finds it can't reach the node, the open screen marks what it shows and disables what needs the node, without waiting for a tap. A change confirmed after that isn't sent.
- **Numbers are the node's.** The app computes no storage figure of its own.

### R6. Testing

- **Until stage 9, real builds have no community to subscribe to.** The screens are tested against a node built with the test-only fixtures: a fixture community founded on one lab node, subscribed to from another, through the phones.
- **Widget tests** for each state and message in R2 and R3, from fixed answers.
- **On devices:** subscribe, pause, resume, lower the budget below what's held, restart the node and read the budget back, unsubscribe, with the node's own tables read back to check each screen told the truth.
- **The sheet's claims** are checked against Doc 43 whenever distribution changes: a claim the code stops backing is a defect in the sheet.

## Not in 4.7

| What | Where it goes |
| --- | --- |
| Finding a community to subscribe to; the community page | Stages 6 and 9: until then a subscription starts from a code or a test fixture |
| Joined and New views, reading and opening posts | Stage 6 |
| Membership status, in plain words with no score or progress bar; the vouching switch | Stage 5.7: [built on 2026-12-24](45-p12-5-7-membership-interface.md) |
| Activity entries for subscriptions | With stage 5.7's: [built on 2026-12-24](45-p12-5-7-membership-interface.md#what-activity-tells-her) |
| Offering preservation storage | Stage 9b |
| Priorities between communities beyond a limit | Not built on the node; Doc 28 lists it as optional |
| Any measure of how much a node is on | Not planned. The node is meant to stay on |

## The maintainer's answers (2026-12-16)

The draft asked seven questions. The answers, each now written into the requirements above.

| # | Question | Answer |
| --- | --- | --- |
| 1 | The budget request | Yes: requests to read and to change the budget, modelled on Carrying's. A change applies at once and survives a restart. What's on the disk is told apart from what's counted against the budget (R3, R4). |
| 2 | Messages as codes | Yes: the node reports named conditions, and the app writes the words (R2, R4). |
| 3 | What the sheet says others can learn | Revised. It doesn't promise that nobody can tell what she reads. It says that what she opens is asked for apart from the automatic work, which can be tied to her. It says what taking part and hosting reveal. It tells records her node signs on its own, for participation and membership, apart from publishing content under her name (R1). |
| 4 | Queueing while the node is out of reach | No queue for subscribing or unsubscribing. Every action shows its real outcome (R5). |
| 5 | Where things live | Subscriptions on the Front Page; community storage under You → Home node (R2, R3). |
| 6 | A node that's often off | No uptime measurement, scores or statistics. The node is meant to stay on all the time (R1). |
| 7 | When to build | After stage 4.6's acceptance and the cleanup, against the interfaces that remain. |

## How 4.7 is judged done

- Every line of R1's three tables is on the sheet, and each is true of the node as built.
- Each state and message in R2 and R3 has been seen on a device, caused on purpose on a lab node.
- Lowering the budget below what's held lets go at once, the screen says what went, and her own posts' files are all still there. The new budget is still in force after the node restarts.
- No screen calls a counted figure disk use.
- Unsubscribing as a recognized member shows the public-withdrawal warning; as a plain subscriber it doesn't.
- Subscribing with a code whose first node is off works through the second, and the sheet shows both answers. A cancel in time leaves nothing on the node, and one that comes too late leaves her subscribed and says so (added 2026-12-22).
- A node with no way into a community shows its notice within 3 hours: the warning with no node, and the plain one with 1. It goes from the open page once the node has 2. A contact she removes is off the node (added 2026-12-23).
- With the node out of reach, subscribe and unsubscribe can't be tapped, and say why.
- Nothing on any screen ranks, scores or compares, or shows a protocol counter, a count of copies or progress toward membership.
- With the Front Page switch off, nothing of this shows.

## Stage 4.7 accepted for the prototype (2026-12-23)

The maintainer accepted stage 4.7 for the prototype on 2026-12-23, with [#607](https://github.com/Jayotis/open-social-p2p/pull/607). What hasn't been seen on a device, and what can't be caused yet, stays open as listed here. Acceptance doesn't count it as checked.

**What acceptance rests on.** The checks above, made on 2026-12-23 on two Android phones (Pixel 3 XL and 4 XL) against temporary nodes, with the node's own answers read back. The first round found two faults: after *Subscribe* the check was below the edge of the screen, and an open page didn't follow the node. #607 corrected both, and a second round confirmed the corrections on both phones, with a separate test copy of the app. The app's tests cover each state and message from fixed answers.

**Still to be seen on a device.** These don't wait for a later stage. The first two need a test community with more than 1 MB of essential records. (**Corrected 2026-12-24:** they don't. 1 MB is the smallest budget, and a community's own limit may be 0, which pauses it for room. The steps for each row but the iPhone's are in [stage 5.7's device checklist](testing/p12-5-7-device-checklist.md), with those for [the notices added after](#contacts-and-the-two-notices-added-2026-12-23).)

**Seen on 2026-12-25,** on two Android phones: every row but the iPhone's ([the results](testing/p12-5-7-device-checklist.md#results)). Three things in these screens were corrected on the way. A paused community said "Catching up", and in the list "Checking your membership…". The page of one paused for want of room didn't say that it resumes by itself when there's room.

| What | Why it wasn't seen | What covers it now |
| --- | --- | --- |
| "Paused: its posts and records need more room than its share", and its resuming by itself | A test community's essential records are a few hundred bytes, and the smallest budget or limit is 1 MB | `community_budget.rs`, `community_room_pause.rs`, app tests |
| "Not receiving this community. Your node has no node to pull it from", and adding a contact there | It follows a pause for room | `community_check_recovery.rs`, app tests |
| A *Cancel* that comes too late | It needs a node to answer in the moment of the tap | Seen in the app's real screens against real nodes, not on a phone; `community_check_cancel.rs`, app tests |
| "Catching up", and "Nobody answered just now; still trying" | The checks' record doesn't show them | App tests |
| A change confirmed after the node was lost, which isn't sent | Not tried on a phone | App tests |
| Any of these screens on an iPhone | The checks were on Android only | App tests |

**Deferred: conditions that need later stages.** To be seen on a device when their stage can cause them.

| Condition | Waits for |
| --- | --- |
| "Out of date: it needs more room to stay up to date" | A deletion that finds no room, so stage 6.3, which brings deleting to the screens (corrected 2026-12-24; this said real essential records of some size, stages 5.7 and 9) |
| "Keeps only recent membership history" | Real membership history (stages 5.7 and 9) |
| The two conditions for membership records not settled on this node | Their wording and screens, stage 5.7: built on 2026-12-24. One was seen on a phone on 2026-12-25 ([steps 22 and 23](testing/p12-5-7-device-checklist.md#results)). The other needs a record she signed on a second machine, and an identity lives on one node today |

**Also to verify later:** an older app has no cancel of its own ([Doc 43](43-p12-community-distribution-as-built.md#how-a-subscription-is-checked)).

**Known and left as they are:**

- "No room for your post" says to raise the budget, also when the community's own limit is the cause.
- A file of her own post counts in the number of files and not in the size, so a page can say "0 B in 2 files".
- The Front Page switch's text says it shows only groups. (Corrected with stage 5.7.)
- A community's disk warning waits for the node's next round. The node's general warning shows at once.
- The app takes the budget in whole gigabytes only.
- The app learns that the node is gone when a request fails, which took 24 and 29 seconds on the phones.

No further implementation or simulation is authorized by this acceptance.

## Contacts and the two notices (added 2026-12-23)

Built after the acceptance above, from [ADR 0047's amendment of 2026-12-22](decisions/0047-community-subscriptions-and-hosting.md#parts-4-and-5-built-in-the-app-2026-12-23), parts 4 and 5, and [accepted for the prototype](decisions/0047-community-subscriptions-and-hosting.md#parts-4-and-5-accepted-for-the-prototype-2026-12-23) on 2026-12-23. That doesn't count as checked what this section lists. The app's tests cover each state and message from fixed answers, also at a phone's size with large text, and the node's tests cover when each comes and goes. **All of it was seen on a device on 2026-12-25** ([steps 24 to 28](testing/p12-5-7-device-checklist.md#results)), caused like this:

| What | How to cause it |
| --- | --- |
| The warning that nothing arrives, with *Add a contact* under it | Subscribe again to a community left before, through a node that is off. It comes within minutes |
| The notice of 1 node | A community of two nodes. It comes after 2 hours |
| Each going from an open page once the node has 2 | Give a contact that serves, and one more |
| Her contacts: listed, one removed, and given again by the code the app showed | Any subscription |
