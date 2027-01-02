# Community distribution as built (P12 stage 4)

**Status:** The authoritative description of stage 4 as built, accepted as that by the maintainer on 2026-12-16. A description, not a decision. It says how stage 4 of the [P12 build plan](42-p12-build-plan.md#stage-4--subscriptions-and-community-hosting-docs-23-34-adr-0047) works in the code on main after the cleanup of 2026-12-18 (f7e1663), in one place. The decisions behind it, in the order they were made, are in [ADR 0047](decisions/0047-community-subscriptions-and-hosting.md); the runs that tested it are in [the hosting results](testing/p12-hosting.md). Neither is changed by this document. Where they say something different about what the code does today, this document is meant to be right, and is corrected when the code changes. Stage 6's threads have their own description, in [ADR 0049](decisions/0049-community-threads-and-replies.md#as-built) and, for the app, [Doc 46](46-p12-6-6-app-requirements.md#as-built). What they changed here is corrected (2027-01-02).

Stage 4.6, the measured run, was accepted by the maintainer on 2026-12-18, with six named exceptions: [what's still open](#what-is-still-open) lists them and what is still owed. Stage 4.7, the app, was accepted for the prototype on 2026-12-23: its requirements, and what is still to be checked on devices, are in [Doc 44](44-p12-4-7-app-requirements.md#stage-47-accepted-for-the-prototype-2026-12-23).

## In short

Kim subscribes to a community. From then on her node, a machine that's always on, does four things for it without her phone:

1. **It pulls the community's records** from a few of the other subscribers' nodes every 3 minutes, and checks each one.
2. **It fetches the files of new posts,** and any file Kim opens, from nodes that hold them.
3. **It serves** what it holds to whoever asks, within the upload and the places its owner allows.
4. **It lets copies go** when its room is needed, the ones used least lately first.

A new post spreads like this. Alice posts a file. Her node tells up to 64 of its peers that it holds it. Their nodes pull the record, fetch the file, and each tells up to 8 of its own peers that it now holds it too. A node that wants the file asks the holders it has heard of. It asks Alice's node last, whatever Alice's node said, so her part shrinks as copies spread. A node that heard of no holder asks one of its peers which of its missing files that peer holds.

Nobody counts copies, nobody polls for who lacks a file, and nothing goes through the founders or a directory. So a file can be had without Alice's node only while some other node that can be reached holds a copy, and nothing in this stage makes sure one does. Keeping files for certain, and after their authors have left, is not part of this stage: it's stage 9b, preservation.

```mermaid
sequenceDiagram
  participant A as Alice's node (author)
  participant B as Bob's node
  participant K as Kim's node
  A->>B: announce: I hold file f
  B->>A: pull records (from a viewing endpoint)
  B->>A: fetch f (from a viewing endpoint)
  B->>K: announce: I hold f
  K->>B: pull records
  K->>B: fetch f
  Note over K,A: Kim's node asks Alice's only if no other holder it knows sends f
```

## The aims it's judged by

As amended on 2026-12-10, and tested by the measured run:

1. Content doesn't depend on its author or the founders being online.
2. Content spreads by real demand.
3. Small communities get fair resources.
4. Subscribers keep control of their hardware.
5. Useful work never grants authority by itself.

**How far aim 1 goes as built.** A file can be fetched without its author's node while another node that can be reached holds a copy. Stage 4 doesn't guarantee that one does: copies turn over by demand, and nobody counts them. A file whose only copy is on its author's node depends on that node, where the own-post hold keeps it until she deletes it. Guaranteed preservation belongs to stage 9b.

## Words used here

| Word | Meaning |
| --- | --- |
| **Round** | One pass over a node's subscribed communities, every 3 minutes: pull, ask, fetch, announce. |
| **Potential peer** | A node Kim's node has a lead to (a contact, a referral, an introduction) and hasn't yet had a checked record from. |
| **Reachable peer** | A node that served Kim's node at least one checked record of the community in the last 14 days. The only peers it pulls from, fetches from, takes announcements from and refers others to. |
| **Not carrying** | Said of a reachable peer that answered without the community's founding record when asked for it. Kim's node leaves it alone but for three rechecks ([below](#a-peer-that-no-longer-carries-the-community)). |
| **Partner** | A reachable peer with a record of checked work for Kim's node ([ADR 0023](decisions/0023-followers-keep-working-together.md)). A record of work, nothing more. |
| **New post's file** | A file named by a post published in the last 7 days. Every subscriber's node fetches these on its own. |
| **Holder** | A node that holds a file whole and checked, for that community. |
| **Community media endpoint** | A node's stable, relay-only endpoint. Its binding is signed by the owner's public ID, so whoever it talks to knows whose it is. |
| **Viewing endpoint** | A throwaway relay-only key, bound to nothing, that takes new requests for 10 minutes and lives an hour at most ([ADR 0024](decisions/0024-watching-found-posts-without-your-identity.md)). A node has at most 4 at once. |
| **Budget, share, room** | The budget is the owner's one limit for all communities (`storage.community_quota_mb`, 10 GiB unless set). A community's share is its part of it. Its room for media is the share less its records. |
| **Busy** | "Occupied for now". It says nothing of what a node holds or whether it's honest. |

## Subscriptions

A subscription is a row on Kim's node, made only by her own request. It names the community and up to 8 nodes to reach it through (one, before 2026-12-22). A node that already holds the community's founding record, as a former subscriber's does, needs none (corrected 2026-12-22: this said at least one node, always).

| State | Pulls records | Fetches files | Serves | Keeps its holds |
| --- | --- | --- | --- | --- |
| Checking | the founding record only | no | no | none yet |
| Active | yes | yes | yes | yes |
| Paused | no | no | no | yes |
| Unsubscribed | no | no | no | released |

- **Checking** ends when a contact serves the founding record and it passes its checks, when 10 minutes have passed since the request, or when the owner cancels, and by nothing else. A contact that answers without the record no longer ends it. When it ends without a subscription the row goes and nothing is left, the note that the owner is rejoining included. [How a subscription is checked](#how-a-subscription-is-checked) has the rest (rewritten 2026-12-22, with [the amendment of that day](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-22-a-peer-that-has-left-contacts-that-last-and-a-way-out-for-a-node-with-nobody-to-ask), part 3). Until stage 9 founds real communities, only a build with the test-only `community-fixtures` feature can make or check one. The founding record that passes is credited to the contact that served it, as a record the node lacked ([ADR 0048](decisions/0048-community-standing-and-sponsorship.md#51-community-work)); served again later, it is already held and credits nothing.
- **Pausing** stops all the community's network work at once, serving included, and keeps what's held. The node's peers for the community are kept too, and the days of the pause don't count against them ([a member back from a pause](#a-member-back-from-a-pause)). A pause that lands while a round is working on the community stops what the round had left to send ([below](#a-pause-while-a-round-is-under-way)).
- **The node pauses a subscription for room** when the community's essential records alone don't fit its share ([below](#records)), and resumes it once room returns. Only the owner's Resume ends her own Pause. One exception, from the migration that added this: on a node that had a subscription paused for room before it, an owner's Pause given on top of that left no trace, so the node resumes it too ([the limitation](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-17-a-subscription-the-node-paused-for-room-resumes-once-room-returns)).
- **Unsubscribing** takes effect at once: the node stops, releases the community's holds, and forgets its peers: reachable and potential, with their exclusions and cursors. The record of working partners isn't a list of peers and stays, as [ADR 0023](decisions/0023-followers-keep-working-together.md) keeps it: it fades by half every 14 days, and a row whose last work is 90 days old is deleted in the node's next round (since 2026-12-23; before, the next time the node credited any partner). The owner's contacts for the community are deleted ([a node short of leads](#a-node-short-of-leads)). Of the community's records it keeps only the founding record, Kim's own declaration and withdrawal, and her public membership withdrawals and reactivations, for at most 100 former subscriptions and within the budget.
- **Subscribing is private; leaving recognized membership isn't.** Kim's node signs a participation declaration it shows nobody. If she held recognized membership, unsubscribing also signs a public withdrawal and delivers it until three other nodes hold it ([ADR 0048](decisions/0048-community-standing-and-sponsorship.md#leaving-and-rejoining)).
- **Viewing or opening never subscribes,** and never makes the viewer anyone's peer.

### How a subscription is checked

Built on 2026-12-22 from [ADR 0047's amendment of that day](decisions/0047-community-subscriptions-and-hosting.md#part-3-subscribing-through-several-contacts), part 3: at the node, on the command line and in the app.

Kim pastes a community's code, which names up to 8 nodes. Her node has nothing of the community, so it asks those nodes for the founding record. Until one serves it, the subscription is being checked.

**Who asks.** One scheduler for the whole node, a task of its own. A pull round asks nothing for a subscription being checked and never waits for one. Before, every contact was asked at the head of every round, and one that didn't answer held every community's pull up by 20 to 40 seconds.

**One ask at a time on the node.**
- Each ask is one connection from a viewing endpoint, and gets 10 seconds for connecting and answering together. Past that it's cut, and counts as no answer.
- **The checks take turns,** the one that waited longest first. In a check, a node not asked yet goes before one asked again.
- **A new subscription's contact not asked yet goes before everything else,** as a person is waiting at the subscribe sheet. That is at most 32 asks, for 4 checks of 8 contacts.
- So a check with many nodes to ask, as one after a pause for room can have, never has two asks in a row while another check has one due. (The maintainer's rule for the scheduler, 2026-12-22. The amendment's "first asks go first" holds within a check and for new subscriptions. Between a long check's first asks and another check's asks made again, the turns decide.)
- **An ask gives way.** It starts only when one of the node's 4 viewing endpoints is free and no pull, fetch or private view is waiting for one. It never waits in their queue, so none of them waits behind it for longer than the one ask under way.

**A new subscription's check.**
- The contacts are asked in the order given. A node named twice counts once, and the node's own code is refused.
- One that answered without the record, or with one that fails its checks, isn't asked again.
- One that was busy or didn't answer is asked again no sooner than 3 minutes after its last ask ended, and 4 times at most.
- It ends by a record served, by its 10 minutes, or by the owner's cancel. With every contact refusing it waits for the owner to add one.
- A contact added meanwhile is asked next. A check takes 8 contacts in its life, and adding one doesn't extend its 10 minutes.
- At most 4 such checks at once. A fifth subscribe request is refused, with a message to try again in a few minutes.
- The subscribe request answers once the subscription is active, the check has ended, or each contact given has been asked once, and after 20 seconds whatever became of it. The check goes on by itself.
- A former subscriber's node holds the founding record: it's active at once, nobody is asked, and the contacts given are kept as its contacts.

**Cancelling is not leaving.** Kim taps *Cancel*. Alice's node may have served the record a moment before, and then Kim is subscribed. So a cancel is a request of its own, and it ends a check that's still open and nothing else. If the record came first, the subscription is active and stays, and the answer says so. To leave she unsubscribes, which the app asks her to confirm. The two can't cross either. The node takes a served record and a cancel one after the other, under one lock. If the cancel comes first, nothing of the record is kept. If the record does, the cancel changes nothing. Her app's other questions take their turn there too, so none is answered from the middle of a change.

**A check after a pause for room.** A subscription whose founding record went with a pause for room is checked again when it resumes, with the peers it kept.
- It has no 10 minutes and no 4 asks. It ends when a peer serves the record, or when the owner unsubscribes. It doesn't count among the 4.
- A peer that didn't answer is asked again no sooner than an hour later.
- A peer that answers without the record has given [the sign](#a-peer-that-no-longer-carries-the-community): a reachable peer is noted as not carrying, and asked again when its recheck is due; a lead is dropped.
- A lead that doesn't answer uses a try, a day apart and 3 in all.
- Reachable peers go after 14 quiet days of the check.
- **When nobody is left to ask,** the subscription stays as it is and its owner is told: "Not receiving this community. Your node has no node to pull it from. The 3 it tried didn't answer, or aren't serving it. Add a contact." (with the number tried). A contact she adds is asked at once.

**What the owner reads.** The time left. For each contact: not asked yet; no answer, with the number of asks; busy; it answered, and isn't serving this community; it sent a founding record that failed its checks; it served the record. And how the check ended: subscribed, 10 minutes passed, cancelled, or no room in the community budget. The node holds this in memory while the check runs and for 10 minutes after. Nothing of it is written down, and after a restart a check goes on with its first deadline and asks its contacts afresh.

**The owner's API** (`osp-proto`, `rpc.rs`).
- `CommunitySubscribe` takes `contacts`, a list, beside `contact`. A request of before, with one node or none, reads as it did.
- `CommunityCheck` answers with the check of a community, open or lately ended. `left_ms` is the time it has left as the node answers, for a phone whose clock may not be the node's.
- `CommunityCancelCheck` cancels a new subscription's check. It answers with the check as it is then, so `ended` says whether it was cancelled or had ended first.
- `CommunitySubscription` carries `check` while it's being checked, and a new condition, `no_node_to_ask`.
- `CommunityContact` on a subscription being checked adds to the check. `CommunityUnsubscribe` on a new subscription's check still cancels it, and signs nothing: an app from before has no other way.
- `osp_proto::community::parse_code` reads a community's code: its ID, then up to 8 node codes. The ID said again is skipped, so a second code of the same community, put after the first, adds the nodes it names.
- `osp community subscribe --from` may be given up to 8 times, `osp community check` shows a check, and `osp community cancel` cancels one. If the check had ended first it says how, and fails.

**In the app** ([Doc 44](44-p12-4-7-app-requirements.md#r1-the-subscribe-sheet)).
- The subscribe sheet lists the nodes the code names, in the order they'll be asked, just above its button. Kim can take one off, and add others by their codes, up to 8. All it says of what her node will do, what others can learn and what it signs for her is as it was, and still comes first.
- After *Subscribe* she reads what each node did and the time left, with *Add a contact* and *Cancel*. The community's own page shows the same while the check goes on, in place of *Pause*, *Unsubscribe* and the limit: there's nothing to leave yet.
- When the check ends without a subscription she reads how, and what each node did. *Subscribe again* starts from the same nodes.
- A check after a pause for room keeps *Unsubscribe*, with its confirmation, and has no *Cancel*: she's leaving a subscription she had. With nobody left to ask, *Add a contact* stands right under the notice. If she's still on the subscribe sheet, *Ask another node* takes her back to its list of nodes.
- While a new check is open, the screen Kim sees asks her node every 3 seconds. A screen under another one doesn't, and nothing is asked with the app in the background, where it lets go of the node to save the battery.
- A node from before all this tells of no check. With one, the app shows Checking with no detail, and no *Cancel*.

**Privacy.** Every ask goes from a viewing endpoint, as before. The node keeps what its own contacts did, in memory, and nothing about any node that asks it.

**Limits.**
- A phone that comes back more than 10 minutes after a check ended reads that Kim isn't subscribed, and not why.
- A community let go for room is shown by the start of its code until a node serves its founding record again: its name went with its records.
- An ended check leaves nothing on the node, with one rare exception that is older than this: a founding record that found room, when the declaration signed after it didn't, stays as a former subscription's does.
- A subscribe request that names a contact which refuses used to fail with an error. It now answers with the subscription being checked. A program that read the error as "not subscribed" has to read `check`.
- **To verify later: an older app has no cancel of its own** (recorded 2026-12-23). An app from before #605 shows Checking, and the only way out it offers is *Unsubscribe*. It reads her subscription again, and then asks her to confirm. If a node serves the founding record while she reads that question, she's subscribed, and her *Unsubscribe* then ends an active subscription. If she was a member before, that signs a public withdrawal the question may not have mentioned. The node can't tell such a request from one meant to leave. An up-to-date app sends the cancel, which can't do this.
- **What she sees of the contacts once she's subscribed.** The app asks the node how the check ended (`CommunityCheck`) and shows which node sent the community and what each other did, on the sheet and on the subscription's page, for the 10 minutes the node remembers it. If the node was started again meanwhile, or is from before checks were told of, the app says only that she's subscribed. Until 2026-12-23 it dropped the contacts once she was subscribed.
- In the simulator's worlds, which pace the pull rounds themselves, the checks are still made by the node's own scheduler.

**Tests.**
- At the node (`crates/osp-node/tests/community_check_*.rs`): the contacts' answers one by one, and a second contact that serves when the first is off; a twin node beside eight silent contacts; four checks at once; slow contacts; the viewing endpoints; the deadline and a restart; a check after a pause for room; and a cancel and a served record that meet, 60 times, where never both have their way.
- On the command line (`crates/osp-cli/tests/community_subscribe.rs`): three `osp` daemons and a relay on one machine. Bob subscribes through Kim's node while Alice's, named first, is off; a cancel after that leaves him subscribed, and one in time leaves nothing.
- In the app (`app/test/communities_test.dart`, `community_bridge_test.dart`): the sheet, the page and the notices, with a stand-in for the node.

## Peers

Kim's node keeps three kinds of relationship, each established by something different. A node that only asks questions is none of them.

| Kind | What makes it | Bounds |
| --- | --- | --- |
| Potential peer | Where Kim subscribed, a contact she added, a referral, or an introduction | 32 a community, 1,024 on the node. 3 tries, a day apart. 256 tries a day on the node. One that never answers, or that answers and serves no checked record, is excluded for 30 days; one that was busy is only dropped (corrected 2026-12-22: this said only one that never answers). One of the owner's contacts is dropped and never excluded ([a node short of leads](#a-node-short-of-leads)). |
| Reachable peer | It served a checked record in the last 14 days | 64 a community, 4,096 on the node. One that didn't answer isn't picked again for an hour. |
| Partner | Checked work: a record Kim lacked, or a whole checked file | 4 partners and 16 on record a community |

**A round's three places.** Each round, a community is pulled from up to three nodes: one partner, one reachable peer not worked with, and one potential peer due a try. A place with nobody of its kind goes to a reachable peer. A busy or absent node gives its place to the next, up to 3 candidates a place. A node that answers and serves nothing has used the place (added 2026-12-22, from the code).

**Referrals.** Bob answers `peers` with up to 8 of his reachable peers that carry the community, the same 8 all day, and only to a node that is a reachable peer of his own. Any other asker gets an empty list, and becomes a lead of his if his node is short of them ([below](#a-node-short-of-leads)). Kim's node asks a peer once a day once it has answered with a referral. After an empty or failed answer it asks again an hour later, at most 7 asks of one peer a UTC day, and 64 retries a UTC day on the node. Each ask follows a pull that brought a record, or the first pull after a check (next paragraph). One exception: a node short of leads repeats an unanswered ask of a new peer after a pull that brought nothing ([below](#a-node-short-of-leads)).

**Introductions.** So two newcomers with one contact in common can find each other, Kim's node sends `introduce` from its community media endpoint. It does so after a pull from Bob's node that brought a checked record. The first pull after a check in which his served the founding record counts as one, even if it brings nothing new, so her node introduces itself in its first round also where nothing is published yet (since 2026-12-26). Bob takes her as a potential peer only, at most 8 a community a UTC day from everyone together, counting the askers he takes as leads. Kim's node introduces itself only while it has fewer than 4 usable reachable peers, at most 7 times to one peer a UTC day, an hour apart, and not again for 24 hours to a peer that took her. For 24 hours after her subscription resumes from a pause it also does whatever the number of its peers ([a member back from a pause](#a-member-back-from-a-pause)).

**A newcomer's way in** (2026-12-16). Bob tries the nodes that introduced themselves, or that his owner added, before the leads referrals brought, oldest first. Of his 256 tries a day, the last 8 are kept for those first tries. A referral that then introduces itself counts as an introduction. Kim's retries count by the UTC day, the day Bob counts his 8 by, so she can try again as soon as his day turns.

**A first try that fails** (an outstanding limitation, 2026-12-17). If Bob's first try of Kim fails, she waits her day like any lead: his next try comes a day later. Until then her asks are answered empty, and by then her 7 for that UTC day are usually spent. In the node test `community_newcomer_failed_try`, her first referrals came about 36 hours after she joined, against an hour when the first try worked ([the report](testing/p12-hosting.md#a-newcomer-whose-first-try-failed-2026-12-17)). Each wait is one a rule sets, and no defect was found.

**Busy peers.** A node with all 32 of its places for strangers taken, or serving all the community requests it takes at once, answers busy. Kim's node then asks that endpoint nothing for 3 minutes, doubled after each further busy answer up to 30 minutes, for every community and protocol alike. Busy changes no evidence: no copy is doubted, no try counts toward an exclusion, and nothing is held against the peer.

**What others can learn.** A node that serves real records to many subscribers collects 8 referrals a day from each, and over time can list a good part of a community's subscribers by media endpoint. The bounds slow it; they don't prevent it. Stage 4 adds no reputation system for it: Sybil resistance in community discovery is reviewed in P15.

### A node short of leads

Built on 2026-12-23 from [ADR 0047's amendment of 2026-12-22](decisions/0047-community-subscriptions-and-hosting.md#part-4-leads-that-dont-come-from-peers), parts 4 and 5: at the node, on the command line and in the app. That record has [the choices made at the node](decisions/0047-community-subscriptions-and-hosting.md#parts-4-and-5-built-at-the-node-2026-12-23), [the maintainer's decisions on the first build](decisions/0047-community-subscriptions-and-hosting.md#the-maintainers-decisions-on-the-first-build-2026-12-23) and [the app's side](decisions/0047-community-subscriptions-and-hosting.md#parts-4-and-5-built-in-the-app-2026-12-23). [Accepted for the prototype](decisions/0047-community-subscriptions-and-hosting.md#parts-4-and-5-accepted-for-the-prototype-2026-12-23) the same day, after [a small world of 30 nodes](testing/p12-hosting.md#contacts-and-anchors-the-small-world-before-and-after-2026-12-23).

Kim's node learns of new nodes from its peers: a referral, or a peer that took its introduction. If its peers name nobody, or it has none, it had no other way to find one. Now it has two things of its own to fall back on, called **anchors** here.

| Anchor | What it is | Bounds |
| --- | --- | --- |
| **Kim's contacts** | The nodes she named at subscribing, and any she added since | 8 a community, the first 8. Kept until she takes one off or unsubscribes. 3 failed tries, a full list or 14 quiet days take a contact off the list of peers and leave it her contact |
| **Nodes her node worked with** | The record of working partners that [ADR 0023](decisions/0023-followers-keep-working-together.md) keeps: 16 a community, fading by half every 14 days | Only a row whose last work is under 90 days old. Nothing new is stored. It outlasts unsubscribing, as it did |

The community's doors are a third kind, with stage 9.

**Short of leads.** Each round, before it pulls a community, the node counts what it has:
- **Usable peers:** reachable peers that carry the community and answered the last pull made of them. One that didn't answer is picked again an hour later, as before, but isn't counted until it answers.
- **Leads waiting for their first try.**

With no usable peer and no such lead it is short at once. With 1 to 3 usable peers it is short once it has had fewer than 4 for 2 hours. With 4, or with a lead still to try, it isn't.

**A turn.** While short, the node takes up to 2 anchors that aren't on its list of peers as leads: her contacts first, then the nodes it worked with, in each kind the one taken longest ago first. The round then tries them as it tries any lead, one a round: a pull of the founding record from a viewing endpoint, out of the node's 256 tries a day.
- One that serves is a peer. Kim's node introduces itself to it and asks it for referrals, as it does with any peer while it has fewer than 4.
- Still short, it takes its next turn after 2 hours, then 4, 8, 12, and then every 24, each wait a fifth longer or shorter at random. At most 6 anchors a community a UTC day; once they're taken the turn waits for the next day. The 6 are a count of their own: taking a contact off gives the day none back, and a node taken twice counts twice. It never gives up.
- The waits start from 2 hours again after a whole day of not being short.
- A node worked with that fails 3 tries, a day apart, is shut out for 30 days as any lead. A contact that doesn't answer is taken again in its turn.
- **A node that has left is left alone.** One that answered that it doesn't carry the community isn't taken as an anchor for 30 days, contact or not: its answer to a try ended without the founding record, or it was a peer dropped after its three rechecks ([below](#a-peer-that-no-longer-carries-the-community)). It stays Kim's contact. Silence never counts. Only the node's own choice of anchors is held back: a referral that names the node and its own introduction are taken as before, and a contact Kim adds is tried in the next round. The 30 days end when she adds it, or when it serves the founding record. They don't end when she takes it off her contacts: until they're over, it isn't taken as a node hers worked with either.
- **What's kept of an anchor** is when it was last taken, and when it last answered that it doesn't carry the community. An ordinary round clears each once it's 30 days old, also on a node that has its peers and never takes an anchor again, and while the community is paused. Unsubscribing deletes both.

**Asking a new peer again.** A node asked for referrals names nobody to a node it hasn't pulled from, so a new peer's first answer is empty. Kim's node asked again only after a pull that brought a record, and in a community where nothing is published that was the next day's check of the founding record. Now, after a pull that a peer answered with nothing new, her node repeats the ask if all three hold:
- it is short of leads;
- the peer came to serve in the last 24 hours;
- an ask of that peer is on record, and none was answered with a name.

The bounds are the ones these asks already had: an hour apart, at most 7 unsuccessful asks of a peer in a UTC day, and 64 retries on the node. A peer of more than a day's standing is asked after a served pull only, as before, so a node that is short for good asks nothing more than it did.

**An anchor is only ever tried.** It holds no place among the peers and gets no credit for being one. The try credits nothing: it asks for a record the node holds. Nothing new is sent between nodes, and no node learns that it is someone's anchor. Once an anchor is a peer, what it serves that Kim's node lacked is credited as any peer's work.

**An asker as a lead** (added 2026-12-24, [ADR 0047's amendment of 2026-12-23](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-23-a-node-asked-for-names-may-take-the-asker-as-a-lead-and-what-the-comparison-must-also-count)). A node can be on many lists and know nobody: others pull from it, and none tells it that they're there ([the isolated contact](#an-isolated-contact-receives-no-posts-2026-12-23-for-the-peer-retention-work)). Each of them does ask it for referrals, from its community media endpoint. So when Bob's node asks Kim's for referrals and hers is short of leads, hers takes his as a lead:
- **By the checks an introduction passes.** Her subscription is active, his node isn't on her list and isn't shut out, one of the 32 places for leads is free, and fewer than 8 strangers were taken that UTC day. Introductions and askers are one count.
- **As a referral nobody gave.** It gets 3 tries, a day apart, and none ahead of other leads. It takes nobody's place, and it must serve a founding record that passes the checks to become a peer.
- **One at a time.** With a lead waiting for its first try hers isn't short, so the next asker isn't taken. With 4 usable peers it takes none.
- **Nothing else changes.** Bob's node gets the empty list it got before, and isn't told. Nothing is kept of an asker that isn't taken. Nothing is read from a viewing endpoint, so no pull, try or file transfer makes a lead. Being taken credits nothing, and says nothing of whether Bob is a member.

The maintainer [accepted it for the prototype](decisions/0047-community-subscriptions-and-hosting.md#the-asker-rule-accepted-for-the-prototype-2026-12-24) on 2026-12-24, after [a small world of 30 nodes](testing/p12-hosting.md#the-asker-rule-the-small-world-off-and-on-2026-12-24). With the rule, three nodes that others listed and that knew nobody had a peer after 3 minutes to 3.2 hours, and held every post written since. Without it they had none, and no post.

**What Kim is told.** Her node turns to its anchors with fewer than 4 usable peers. She is told only when it has none, or 1. Her subscription's status then carries `short_of_nodes`: whether it pulls from 1 node or none, for how long, and how many it tried. The app and the command line make a notice of it.

| | What it says | In the app |
| --- | --- | --- |
| **No node** | "Not receiving this community. Your node has no node to pull it from. The 5 it tried didn't answer, or aren't serving it." And to add a contact | A warning, with *Add a contact* right under it |
| **1 node** | "Receiving this community from 1 node only. Your node has found no other for 2 hours." And that it goes on looking | Something to know. It says that she needn't do anything |

When it shows:
- **After the node's first tries.** A round has found it short with nothing to take: the anchors of its turn are tried and didn't help, or it had none. That is minutes with no node, and just after the 2 hours with 1: within 3 hours either way.
- **Half an hour later at most, if a first try has to wait.** Nothing is said while a node it knows of waits for its first try, which is usually the next round's. It can be hours away. A busy contact is left alone for 3 to 30 minutes, for all of Kim's communities at once, and then only one of them gets its try. And once her node has spent its 256 tries for the day, the others wait for the next. So that wait holds the notice back for half an hour, the longest a busy node is left alone, and no longer. It changes what Kim is told, and nothing her node asks.
- **With 1 node, once it has had 1 or none for 2 hours.** With none, at once.
- **Not with 2 or 3.** The notice goes in the round that brings the second node. The node goes on with its turns until it has 4, and says nothing of it.
- **Steadily.** Once shown it follows the number of nodes, and a lead waiting for its try doesn't take it away. It starts afresh when the node has had 4 again.
- **Not on the node that founded a community nobody else carries.** When the first other node turns up, its owner is told nothing until her node has tried it, or has waited the half hour.

**What it doesn't say.** It names no node, and nothing about why no other node was named: a contact with no peers and one that chooses to name nobody give the same words. The number tried counts the nodes on the list that don't answer or don't carry the community, the anchors taken while short, one she has since taken off her contacts among them, and any node that answered in the last 30 days that it doesn't carry it.

**Her contacts** are on the subscription's page in the app, and in `osp community list`. She adds one by its code, and can take one off (`osp community contact <community> <node> --remove`). That ends that it's kept as hers, and a try of it that still waits. One that the community comes from stays in use, and one her node worked with in the last 90 days may be tried again as that; she's told both. A ninth is tried and not kept, and she's told so.

**A field of its own, and not one of the named conditions.** An app that meets a condition it doesn't know can't read the list of subscriptions at all. It would say that it can't reach the node, and *Pause* and *Unsubscribe* would be off for as long as the notice stood. It passes over a field it doesn't know. So an app from before this shows no notice, and works as it did. A condition added later would still do that to an older app, as `no_node_to_ask` does to one from before [#605](https://github.com/Jayotis/open-social-p2p/pull/605).

**What the tests showed.**
- **An owner with no way in is told within 3 hours,** at a built node's pace: rounds 3 minutes apart, and a restart after an hour.
  - With no node, after 3 minutes: her one contact is gone, or doesn't carry the community, or is always busy; or she gave none, and the node hers worked with is gone.
  - With 1 node, after 2 hours or a round more: a contact that names nobody; a way back through one node, with two former ones gone; four nodes, three of which went; and a pair, where both owners are told.
  - With one contact that's busy all the time, for nine of Kim's communities: she's told of all nine within 30 minutes, and her node asks the contact 4 times in that time. Without the half hour above, she was told of the last after 165 to 174 minutes over 8 runs, and a tenth would have come after the 3 hours.
- **The notice goes at 2 nodes, and the search goes on until 4.** Kim's node has one node, and five contacts that are gone. They come back one at a time, each once her node has taken a turn. The notice goes in the round that brings the second. With 2, and with 3, her node takes its next turn all the same. With 4 it takes none in three days, though it has two contacts left to try.
- **A member back after 15 days through a node that names nobody** has 3 peers other than that contact within a day: after 2 hours her node takes 2 nodes it worked with before she left, and 2 more at its next turn.
- **A node whose peers all go silent** tells its owner within a few rounds, and the notice stays while they're silent.
- **Two nodes that know only each other** recover through one contact, with nothing published ([below](#a-pair-that-knows-only-each-other-an-accepted-limitation)).
- **A node that has left, taken off the contacts.** Bob's node was the way in for Kim's and for Lee's, and has left both their communities. Lee's node has one other to pull from, so it's short all the time. Lee takes Bob's off the contacts, and it's asked for nothing until its 30 days are over, then once. Kim's node has four others. It never takes a turn, and clears what it kept of Bob's in its first round after the 30 days.
- **A former subscriber who names no node** is active at once and short in its first round: it tries the nodes it worked with before. Until this, the community stayed unavailable to it.
- **A community of fewer than 5 nodes** leaves each of its nodes short for good. Nothing more is sent for it: its turns find no anchor to take, and in a community of three with nothing published each node asks each peer for referrals once a day, as before. With 3 or 4 nodes no owner is told anything. With 2, each is told the community comes from 1 node, for as long as it has 2.
- **A second contact in a community where nothing is published** brings 3 peers other than the first contact after 4 hours, with rounds an hour apart. Before the repeated ask it took 27.
- **A new subscriber of a community that holds only its founding record** introduces itself in its first round, as in any other (since 2026-12-26). Three nodes that carry such a community and nothing else in it all know each other after 4 rounds, with rounds an hour apart. Before, they did only on the second day, and what a new subscriber posted [waited as long](#a-first-post-could-wait-a-day-where-nothing-was-published-yet-2026-12-25-corrected-2026-12-26).

#### A pair that knows only each other: an accepted limitation

**Accepted by the maintainer on 2026-12-23 as a limitation of the prototype.** No further asks are added for it. Since 2026-12-24 a third node that asks either one for referrals ends it, as [an asker](#a-node-short-of-leads). A pair that nobody asks stays one.

Kim's node and Lee's know only each other. Bob's node, which has peers of its own, is Lee's contact, and has been silent for 15 days. It comes back, nobody tells them, and nothing is published. How long until each has 3 other peers, over 40 runs:

| Counted from | Lee's node | Kim's node |
| --- | --- | --- |
| **The round in which Lee's node reaches Bob's** | 3 hours, in every run | 9 to 27 hours |
| **Bob's return** | 9 to 27 hours: 6 to 24 until its own schedule tries him, then 3 | **27 hours in 33 runs, 51 in 7** |

So counted from the contact being reached, both recover within two days. Counted from a return nobody announced, Kim's node can take 3 hours longer than that. It asks Lee's node for referrals once a day, and in those 7 runs it had asked just before Lee's node had names to give. It sees no sign that Lee's list has changed. Asking more often would go on for good in a pair, for nothing. (The test's rounds are an hour apart, and a built node's 3 minutes, so a few of these hours are the test's.)

### A peer that no longer carries the community

Added 2026-12-22. Before it, a member who unsubscribed while their node stayed on was still pulled from for 14 days: in stage 5.6's worlds, 14,558 to 17,097 asks for each one who left, all answered with nothing ([the count](testing/p12-standing.md#batch-1-results-2026-12-20)).

Once Bob's last checked record is a day old, Kim's node asks him first for the community's founding record. Of the five things that can come back, only one says that he doesn't carry the community now:

| What comes back | What Kim's node makes of it |
| --- | --- |
| No connection, no answer in time, or an answer cut off before its end | He's out of reach: not picked again for an hour |
| Busy | He's busy: the endpoint's busy wait, and nothing held against him |
| **An answer that ends, without the founding record in it** | **He is *not carrying* the community, from that moment** |
| The founding record, and it passes its checks | He carries it: reachable for 14 days more |
| A founding record that fails its checks | Bad data: it isn't kept, and the pull goes on |

A node that left the community, one that is paused, by its owner or for room, and one that never subscribed all answer that same way. So Kim's node can't tell why he isn't carrying it.

**While Bob isn't carrying it,** he's picked for no pull, asked for no referral, file or profile, told no announcement, sent no introduction, and named in no referral. He stays on the list, and when it's full he's the first to make room. What Kim's node knows of his work stays as it was.

**He's asked again three times,** each time for the founding record alone:

- **When:** 1 day after that first answer, then 2 days after the first recheck that counts, then 4 days after the second.
- **What counts:** only the same answer, one that ends without the record. The third that counts takes him off the list, at least 7 days after the first answer unless he introduced himself meanwhile. He isn't shut out: a referral or an introduction can bring him back.
- **What doesn't:** no answer, a busy one, one cut off, and bad data. None of them moves the date. He's asked again an hour later, or after the busy wait, at most 3 times a UTC day.
- **If the record comes and passes its checks,** he's an ordinary peer again from that moment, and the count is back at zero. No work is credited for it: Kim's node had that record already.
- **Which place:** a round's third, after the potential peers due a try. Rechecks aren't among the node's 256 tries a day.
- **The 14 days still hold.** A peer not carrying the community that then stops answering goes 14 days after its last checked record.
- **If Kim adds him as a contact meanwhile,** he's asked at the next round, and his three rechecks start over.
- **If he introduces himself meanwhile,** his next recheck is due at once, and is otherwise the same recheck ([below](#a-member-back-from-a-pause)).

**A potential peer that answers without the founding record** is dropped at once and isn't taken as one again that UTC day, unless Kim adds it herself. It isn't shut out for 30 days.

**An author's node is still asked for her own posts' files** while it isn't carrying the community, last as always. It goes on serving them ([Holds and serving](#holds-and-serving)), and may have the only copy.

### A member back from a pause

Added 2026-12-22, with the rule above. A paused node answers as one that has left, so while Bob's subscription is paused his peers note him as not carrying the community, and after about 8 days he is on nobody's list. His own node keeps its peers through the pause. So when he resumes it can have 4 usable peers, or 60, and nobody that pulls from it. What he publishes travels only when another node pulls from his.

**While a subscription is paused, its node drops none of its peers for being quiet.** It asks nobody, so none of them could serve it. When the subscription resumes, each peer's last checked record counts as later by the length of the pause: a peer that was 3 days quiet at the pause is 3 days quiet at the resume. It is the same for the owner's pause and the node's pause for room. A subscription whose founding record went with a pause for room is checked again before it is active, and for its peers the pause ends when that check begins: the node asks them again from then, so one that serves nothing goes after the days it had left.

**After a resume, Bob's node:**
- asks each peer for the founding record first, at its first pull. One that left meanwhile is found as above;
- **introduces itself, for 24 hours, to each peer it pulls from, whatever the number of its usable peers,** until 4 nodes have taken it as a new lead. The limits for one peer hold: an hour apart, 7 a UTC day, and none for 24 hours once it was taken or known. An acknowledgement from before the resume doesn't hold one back;
- **does so after a pull that brought a record and after one that brought nothing new,** once that peer has served the founding record since the resume. A node that is only short of peers introduces itself after a pull that brought a record, or its first pull from a peer after a check, and no other. The difference is for a quiet community: there a peer has nothing new for Bob until someone publishes, so an introduction that was put off would not be sent again within the 24 hours. In a node test where every node had taken its 8 of the day when he resumed and nobody else published, his note reached nobody in 72 hours without this, and all four other nodes within 3 hours of the next UTC day with it;
- goes on with the same 24 hours after a restart. The count of 4 and the note of whom it told are in memory, and start again. Each peer it then pulls from is told once more. One that has it answers "known". Up to 4 more that didn't may take it, each using one of its 8 of the day: with six peers, 4 took him before a restart and the other 2 after. Never more nodes than it has peers, and none twice.

**What Kim's node does with his introduction** depends on what she has of him:

| Bob is | Her node |
| --- | --- |
| Not on her list | Takes him as a lead, tried first among her leads: one of her 8 a day. Answers "taken" |
| On her list, noted as not carrying | Makes his next recheck due now. Answers "known" |
| On her list otherwise | Nothing. Answers "known" |

**A recheck brought forward is the same recheck, made sooner.** It brings the founding record, and he's an ordinary peer again. Or it's answered without the record, and it counts as any recheck does. Or nothing comes, and it's made again an hour later, among the 3 attempts of the UTC day. So however many introductions a node sends while it is noted, Kim's node rechecks it at most 3 times a UTC day, and one that introduces itself while it isn't carrying the community is off her list after three such answers.

**Off her list, it is a lead, and that is another count.** An introduction she takes then uses one of her 8 of the day, and the try is one of her node's 256. A lead that answers without the founding record is dropped and not taken again that UTC day. So such a node gets one request a UTC day from hers, for as long as her 8 have room for it, and 4 at most on the day it leaves her list: three rechecks and one try.

**The 4 that took him are a limit on what he asks of others, not a sign that anyone pulls from him.** Neither answer shows that. The node tests judge it by delivery: a note Bob publishes after his return is held by every other node.

How long the first note he published on his return took, in one world of seven nodes that all knew each other, with a round an hour:

| His pause | Before 2026-12-22 | With a peer not carrying left alone, and nothing for his return | As built |
| --- | --- | --- | --- |
| 1, 2, 3, 4, 5 and 7 days | The first node within an hour | The first node after 5, 2, 9, 81, 57 and 10 hours | 4 days: the first within an hour, all six within 2 |
| 9 and 12 days | The first node within an hour | None in the 12 days watched | – |
| 15 days | The first node after 10 hours in one run, 13 in another | None in the 12 days watched | The first within an hour, all six within 2 |
| 18 days | None in the 12 days watched | – | The first within an hour, all six within 2 |

Before, a pause wore out the paused node's own list: 14 days after their last checked records it had no peer left. That a pause of 15 days still recovered was timing ([ADR 0047's amendment](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-22-a-peer-that-has-left-contacts-that-last-and-a-way-out-for-a-node-with-nobody-to-ask), part 2, item 8).

**Limits.**
- Nothing is sent after the 24 hours. A node that every peer still puts off then is overlooked.
- **A subscription checked again after a pause for room no longer holds the node's other communities up** (2026-12-22). Its peers are asked apart from the pull rounds, one at a time, each again no sooner than an hour later ([how a subscription is checked](#how-a-subscription-is-checked)). Before, every round began by asking each of them, and five silent peers at a 1-second wait made each round begin 5 seconds late.
- A subscription that was already paused when this was installed has no time of its pause. Its peers went on ageing, and it resumes with them as old as they are.
- A node that is still overlooked after its 24 hours has no further way back: that of [ADR 0047's amendment of 2026-12-21](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-21-peers-that-work-are-kept-and-an-overlooked-node-gets-back-in) isn't built.

### A pause while a round is under way

Added 2026-12-22. A round lists the node's active subscriptions once and then takes each in turn: its pulls, and after them the requests that go from the node's community media endpoint, the one its profile names. A pull read the subscription again before each request. The requests after it did not, so a pause that landed during a round stopped the pull and not what followed it.

Found with node tests in which Bob's one peer is an endpoint the test runs. It notes every request that reaches it and from which of Bob's endpoints, and holds one answer while Bob's owner pauses. Bob's node is waiting for that answer, so a request the peer notes after the pause was begun after it.

| Bob's owner pauses while | Reached the peer after the pause, before | As built |
| --- | --- | --- |
| a pull that has stored a record is at its last list | An introduction, an ask for referrals | Nothing |
| a pull that will store nothing is at its first list, Bob back from a pause | An introduction (since [the rule above](#a-member-back-from-a-pause); nothing before it) | Nothing |
| a pull's own connection is being made, a day after the peer last served | The request for the founding record, then an introduction and an ask for referrals | Nothing |
| the connection for the introduction is being made | An introduction, an ask for referrals | Nothing |
| the introduction is being answered | An ask for referrals | Nothing |
| the pull is at its last list, with a question about a new file, a request for profiles and an announcement waiting | All three, with an introduction and an ask for referrals | Nothing |
| another community is pulled, and this one's turn hasn't come | A request for profiles, an announcement | Nothing |

In each row a request for authors' profiles went too where one was due. The pulls themselves were from viewing endpoints before and are now; nothing here changes which endpoint a request goes from.

**As built, the subscription is read again before each request a round still has to send for it:** when the step begins, and once more when its connection is made. One that is paused sends nothing. So an introduction, an ask for referrals, a question about new posts' files, a request for profiles and an announcement all stop with the pause, as a pull's lists and fetches did.

**A pull that a pause stops says nothing about the peer.** What it stored before the pause is kept, and credited to the peer that served it. The peer is not noted as having served, and not as having failed. Before, a pause that landed while a list was on its way made Bob's node refuse its own next request, count the pull as failed and put the peer off for an hour; resumed a minute later it asked nobody. Now it pulls from that peer in the next round. No other peer is asked for that community in the round.

**A pause and a resume inside one pull end that pull too.** After a resume Bob's node asks a peer for the founding record first and introduces itself after that. A pull that began before the pause asked for no founding record. Without this it went on after the resume: it introduced Bob before any check, and a record it had stored, before the pause or after, made the next round skip the check. Now the next round begins with the founding record, and a record the old pull hadn't fetched comes then. The pull tells the two stretches apart by the time of the last resume, in milliseconds.

**An announcement the pause kept back is still owed.** The files of a paused community stay due, and go in the first round after the resume.

**What still goes, and what is left as it was:**
- **An answer already asked for is taken.** If a peer's answer to a fetch is on its way when the pause lands, the records in it are stored. One answer at most, a page of records.
- **The question whose work a peer's was on a day still goes for a paused community,** from a viewing endpoint, which names nobody. It settles credit for records the peer served before the pause, and a peer answers it for that day and the next only. ADR 0047 4.1 says a pause stops all of a community's network work, so this is a discrepancy. The maintainer kept it for now on 2026-12-22 and recorded it for a later review ([the acceptance](decisions/0047-community-subscriptions-and-hosting.md#accepted-2026-12-22)): stopping it lets that credit lapse.
- A pause in the moment a connection is being made, up to 20 seconds, leaves small traces of what wasn't sent: an ask for referrals counts as one of the day's 7 unsuccessful ones for that peer, the authors count as asked about, and the question about a new file as asked. Each is asked again after its usual wait.
- A pause while a round's announcements are going out stops those not yet sent, and their files aren't announced again. Peers find them by pulling.
- Not examined: file transfers under way, a membership withdrawal being delivered, and what a paused node answers to others. Serving reads the subscription with each request.

## Records

Records are [ADR 0045](decisions/0045-community-records-and-sync.md)'s: signed, checked on arrival, and pulled between subscribers over `osp/community/0`. Stage 4 adds where they come from and how much room they may take.

- **Pulls** go from a viewing endpoint, so the node answering can't tell whose pull it is. Scope by scope, deletes first, only what Kim's node lacks, at most 10 pages a peer a round.
- **One loop for every community.** No community gets its own worker. A different community goes first each round.
- **Records come before copies.** A checked record that doesn't fit lets copies go to make its room. So a node whose room is full of copies still sees new posts, and its owner can still post.
- **Essential records** are the founding record, deletes, the owner's own declarations, and anything another kept record depends on. A fifth of a community's share is their reserve, inside the share.
- **When records alone fill a community's room,** ordinary records are passed over and the community is marked behind. It catches up when room comes back. If an essential record finds no room, the community is out of date and shows nothing but its founding record until it has room and has caught up.
- **A community whose records were removed shows nothing until it has caught up,** so a removed delete can't let old content back in.
- **Removing records starts nobody's list over** (since 2026-12-25; [ADR 0049](decisions/0049-community-threads-and-replies.md#60f-sync-for-discussion), change 3). A record's place in a node's list comes from one counter that only goes up, so a removal leaves a gap, and a record taken back, or one the node may only serve from now, gets a later place. A peer's cursor stays right. Kim's own cursors for the community still start over when her node removes its records, so with room again it fetches what went.
- **A record can be kept with another without making it essential** (since 2026-12-25; [ADR 0049](decisions/0049-community-threads-and-replies.md#change-1-links-that-make-nothing-essential-2026-12-25), change 1). That's a second kind of link, for stage 6's replies and placements: what such a record names stays while it does, and goes after it when room is wanted. A voucher standing lets go while such a record names it stays as an ordinary record until that record goes. These make such links: a reply, with what it answers, its author's declaration and the vouchers it names; a receipt, with its placement and the vouchers it names; a placement, with the one it follows; a placement's withdrawal, with the placement; a thread's closure, with the reopening before it; and a reopening, with its closure.
- **Discussion is a scope of its own** (since 2026-12-25; [ADR 0049](decisions/0049-community-threads-and-replies.md#changes-5-to-7-sync-for-discussion-2026-12-25), changes 5 to 7). It's the sixth, pulled after content, and replies and reactions are what it holds. A node asks for discussion from a date on, and each line of the list says who wrote the record and when, so it passes by what it won't keep without fetching it. It reads the records above a reply in pages and stores them top down. A record that waits 20 minutes for something its peer didn't bring is passed in that peer's list and offered again by the next. None of this marks a community behind.
- **A community's history grows until it meets its share,** which is its bound: nothing trims records by age yet. Membership vouchers are most of the growth, about a third of a small subscriber's room after a week ([results](testing/p12-hosting.md#membership-vouchers-storage-2026-12-12)). At the bound, ordinary records are passed over, as above. If the essential records alone are over the share, the expired vouchers go, the oldest first, when that frees enough, and the owner is told the node keeps only recent membership history. When it doesn't free enough, the subscription is paused and its records are removed, the founding record kept if it fits. The node resumes it by itself once the community's share has a quarter more room than those essential records took. It resumes at most one a round and each at most once a day, and never one the owner paused ([ADR 0047, amended 2026-12-17](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-17-a-subscription-the-node-paused-for-room-resumes-once-room-returns)). Resumed, it catches up before it shows anything.
- **Two later stages let history go.** Before stage 7.3 the only anchor of membership is the founding record, so the whole chain of vouchers back to it is kept. Stage 7.3's certified roster anchors will let the voucher evidence older than an anchor go. Stage 12 trims by age.

## Holds and serving

- **A community hold** keeps a file for one community while a live record of that community names it. A file used by two communities is on disk once, with two holds.
- **The author's own files** sit under an own-post hold too. Turnover, a lower budget and the disk floor never take them; only the author's signed delete does. They don't use the community budget, and they stay when she pauses or unsubscribes.
- **A file imported to post** is its owner's from the import, under a *to post* hold that the same rules pass over ([ADR 0047, amended 2026-12-17](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-17-a-file-imported-to-post-is-its-owners-from-the-import)). When the note naming it is stored, the own-post hold takes its place. If no note takes it within a day, the hold goes, with the community's hold unless a live record uses the file.
- **What's served.** A node serves the files it holds for a community with an active subscription, to anyone who asks by hash. A paused or ended subscription's files stop being served at once.
- **Every asker is a stranger.** Fetches come from viewing endpoints, so a serving node can't tell a partner's or a follower's fetch from anyone's. They all share the half of its transfer places kept for strangers.
- **A private cache isn't hosting.** What a node keeps from private viewing is served to its owner's devices only. It's never announced, never named, and never answers a `have`.
- **An author's delete** releases the hold at once.

## What a node fetches

At most 2 community files at once on the whole node, the communities taking turns. In this order:

1. **Files the owner opened** that the node doesn't hold. Always first. She opens one by opening a post's photos or video in a community.
2. **New posts' files** it hasn't tried, each once. The authors with files waiting take turns, each author's newest first, and the turns carry on from round to round. So one author posting many files, or files nobody can send, takes one turn in as many as there are authors. Turns go by who signed the post, not by node.
3. **Files it tried and failed to fetch,** the one tried longest ago first. In every 4th round with failed files waiting, the first place after the opened files goes to one of them, so new posts arriving all the time don't starve it.
4. **A newcomer's first fill.** When a subscription becomes active, the node asks its peers once which of the community's older files they hold: at most 3 questions a round, each peer at most hourly, 256 files a question. A file counts once 3 peers were asked about it; before that it's unknown, not scarce. The node fetches the files fewest of those peers hold, in the room left free, taking no room from other copies. The fill ends when a file doesn't fit, when every file was asked about, or after 48 hours of the node's online time. It never starts again for that subscription. In a community whose posts are all still new, it asks nothing.

A file that was a new post's and was let go later comes back only if the owner opens it.

## Finding a source

Asking for a file is the download: a node that holds it starts sending, and one that doesn't says so at once.

**The order.** One fetch asks at most 8 sources, one at a time:

1. peers whose copy this node confirmed in the last 7 days (they sent it checked bytes of the file);
2. peers that claimed the file in the last 2 hours (a first-fill answer, or a yes about a file the owner opened);
3. peers that announced it in the last 24 hours, or said yes to a recovery question, at random among them;
4. the nodes of the file's authors, always last, whatever they announced or sent before.

For a new post's file no peer is asked at random: if no source is known, the file waits for an announcement or for recovery. That holds for every file of a post published in the last 7 days, one the owner opened included. For any other file (an older post's that the owner opened, or the first fill's), up to 3 peers nothing is known of are asked after those three kinds, before any author's node.

**A file is picked only when its fetch would have a source.** What picks a round's 2 files judges each file's sources as its fetch would offer them. For a new post's file that's the peers known to hold it and its authors' nodes, less an author's node waiting out a failed ask for the file or waited for as busy. A file with none is passed over without asking anyone or starting a wait, and its place goes to the next wanted file. It's picked again once a holder announces it, a question finds one, or its author's node may be asked again. Corrected 2026-12-18 ([ADR 0047's amendment](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-18-a-file-is-picked-only-when-its-fetch-would-have-a-source)): before, a peer nothing was known of counted as a source for such a file, so it took a place in every round and was fetched from nobody.

**Holders announce.** When a node comes to hold a new post's file, whole and checked, it tells up to 8 of its reachable peers once, leaving out those it knows hold it and those not carrying the community. An author's node tells up to 64 when she posts. Nothing else makes a node announce, and no announcement is passed on. Only new posts' files are announced: every subscriber's node fetches those on its own, so holding one says nothing of what its owner opened.

Taking an announcement:

| The receiving node | What it does |
| --- | --- |
| Doesn't know the sender as a reachable peer | Drops it. Announcing gives no way in. |
| Wants the file and lacks it | Keeps the sender as a source for 24 hours |
| Already holds the file | Keeps the sender as a source the same way, and does nothing else |
| Hasn't seen the post | Keeps the announcement up to an hour and pulls the sender's records in its next round |
| Doesn't want the file | Drops it |

**Recovery.** A node can miss every announcement of a file. When a wanted new post's file has no known source but its authors' nodes and peers not carrying the community, the node asks one of the peers it just pulled which of up to 8 such files it holds. The first time, it asks in the round the record came, before that round's fetches, so a peer that says yes is asked for the file at once and the author's node isn't. After that first question, a file is due again only 30 minutes after its record came. A peer is asked about a file at most 3 times, 2 hours apart. A peer that lacks the file notes the question for 2 hours, and if it comes to hold the file meanwhile, tells the asker first among its 8. A note never makes it fetch anything.

**Files the owner opened.** When the owner opens a file the node lacks and no peer but its authors' nodes is known to hold it, the node asks some of its reachable peers which of up to 8 such files they hold, after the round's pulls and before its fetches.
- **Only when it may fetch:** the subscription is active and the disk isn't under its floor, checked again before each question.
- **The questions:** at most 3 a community a round, the peers that answered a pull first. A peer is asked at most hourly; the first fill's questions use the same hourly turn.
- **Time:** at most 10 seconds a round for these questions on the whole node, every community's together. Making or waiting for the endpoint, connecting and the answers all count. A question still going then is cut short and counts as unanswered, and the files left wait for the next round, so the questions never hold up the fetches or the other communities for long.
- **Never asked:** a file's authors' nodes about that file; a peer about a file it said lately it doesn't hold; a file waiting out its own wait.
- **From where:** the viewing endpoint for opened files. The endpoint doesn't tie the question to the node, and that's all: timing and the relays can still link them ([below](#which-endpoint-does-what)).
- **A yes** is a claim, so the peer is asked for the file in that round, before the authors' nodes.
- **With no yes,** the authors' nodes send it, in that round too.
- **Counted:** who sent each opened file that came, its authors' nodes or another node, with the bytes each sent.

Added 2026-12-17 ([ADR 0047's amendment](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-17-holders-of-the-files-the-owner-opened)), after the run at 1,000 showed owners' opened files going to the author's node while their own peers held them. The maintainer accepted it the same day with five changes, made here. It merges with the cleanup, after copy counting and hosting notifications are removed.

**Reaching the author.** A post's signature names its author, and her signed profile names her node's media endpoint. Kim's node gets the profile from its peers, with the posts: after a round's pulls it asks one reachable peer about up to 16 authors whose profile it lacks. A node answers only a question from a bound community media endpoint, and only about someone with a live post in the community there. Posting in a community is consent to that, and to nothing wider. (Decided on 2026-12-24, and not built: [holding a public office there](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-24-holding-a-public-office-is-consent-to-have-ones-profile-passed-on-there) is consent as well, for as long as it's held.)

### Waits after a failed ask

Four waits, kept apart, so a file nobody can send costs little and a busy node isn't mistaken for a missing file.

| Wait | What starts it | How long | What ends it early |
| --- | --- | --- | --- |
| A source's, for one file | It said it doesn't hold the file, or couldn't be reached for it | 2 hours, then 4, then 8 | It claims or announces the file, sends a checked copy, or is named by the author's node. For an author's node: a newer post or profile of hers arrives |
| A file's own | A fetch in which some source was asked, none sent a checked byte and none was busy | 15 minutes, doubled each time up to 8 hours | Checked bytes of the file from a source not counted before |
| An endpoint's busy wait | It answered busy | 3 minutes, doubled up to 30 | Any answer that isn't busy |
| A file waiting for a busy source | A known source was left out only for its busy wait, and the fetch brought nothing | Until that busy wait ends | A new source of the file becoming known, at most 4 times a file in 24 hours |

Nothing in ordinary distribution doubts a node's honesty for saying it doesn't hold a file: it may have let its copy go, as it's free to.

**Short waits.** While a new post's file is known to exist from checked bytes of an earlier fetch that then failed, a peer's "not held" waits 15 minutes instead of 2 hours, 3 times at most. None began in any run with upload uncapped, or capped up to 100 subscribers. Capped at 250, 1 or 2 began in three runs of seven, and in the last run at 1,000, 488, most of them on the day 700 subscribers joined ([the counts](testing/p12-hosting.md#short-waits-in-the-last-runs-2026-12-18); corrected 2026-12-18: this said none had ever begun). They stay in the node (the maintainer, 2026-12-18).

## Which endpoint does what

| Activity | Sent from | What the other node learns |
| --- | --- | --- |
| Pulling records; the first fill's `have` | A viewing endpoint kept for that peer | That someone pulled. Not who. |
| Fetching a new post's file or a first-fill file | The same viewing endpoint its pulls to that node use | That the endpoint doing what every subscriber's node does took the file |
| Fetching a file the owner opened, and asking peers whether they hold one | A viewing endpoint for opened files, which nothing automatic uses | That someone took, or asked about, the file |
| Private viewing, without subscribing | A viewing endpoint of its own kind | As [ADR 0024](decisions/0024-watching-found-posts-without-your-identity.md) |
| `introduce`, `peers`, `announce`, recovery's `have`, `profiles` | The community media endpoint, with its binding | That this public identity's node subscribes, and what the message says |

- A node's community fetches hold at most 2 of its 4 viewing endpoints. If none is free in time, the source isn't tried and nothing counts against it.
- What an announcement or a recovery question reveals: that Kim's node subscribes and, at that moment, holds or lacks a new post's file. Keeping both to new posts' files keeps them from telling what she opened.
- None of it is anonymous. The relay sees one address behind all of a node's endpoints, and timing can suggest which endpoints are one node's.

## Room and turnover

**One budget** for all communities, shared out by need: each community wants its records, the files it holds and those it would fetch, capped by the owner's optional limit for it, and the budget is cut level from the top. A community wanting less than an even share keeps all it wants. Files count by hold: a file held for two communities counts in both shares and is on disk once.

**Room goes in this order,** highest first. Nothing lower takes room from anything higher, and nothing goes over the budget:

1. essential records;
2. the owner's own records;
3. the community's other records;
4. files the owner opened, up to half the room for media;
5. copies fetched automatically.

A community's discussion comes between 3 and 4 (since stage 6.2). It shares what's left after the records with the files, split at half ([ADR 0049](decisions/0049-community-threads-and-replies.md#60d-room-discussion-and-files), 6.0d).

**Files the owner opened take at most half the room for media,** in bytes. Past that, the ones opened least lately lose their place and become ordinary copies. Nothing is deleted then: they go only when room is needed. Opening one again gives it back its place.

**Turnover.** When a wanted file doesn't fit:

- The copies used least lately go first, the oldest first. Used means sent whole to another node or opened by the owner.
- Only the owner opening a copy protects it from a file wanted before that. A send to another node orders the copies but protects none.
- Copies go only as the wanted file's checked bytes arrive, never ahead of them. A fetch nobody sends lets nothing go.
- A transfer that stops keeps the part that came, counted in the budget. A part with no new bytes for 6 hours goes before any whole copy.
- There's no timer and no check: a copy stays while there's room, and nobody is asked before it goes.

**The owner's limits always hold.** A lowered budget or community limit is met at once. Below 2 GiB of free disk, community copies go at once and nothing is fetched until the disk is back over it. Community copies never push out the owner's own posts.

## Honesty

- **Only wrong bytes count against a node.** A source whose bytes fail the file's hash is no partner of that community for 30 days, its claims aren't taken for 7, and its work stops counting.
- **Not holding a file, being out of reach, being slow or being busy cost nothing.**
- **A claim or an announcement is a hint.** It chooses the order of sources. It's never counted, never passed on, and earns nothing.

## What standing reads from it

Stage 5 ([ADR 0048](decisions/0048-community-standing-and-sponsorship.md)) reads stage 4, and stage 4 grants nothing by itself.

- When a pull brings a record Kim's node lacked and it passes its checks, or a fetch completes a file it lacked, her node notes the serving endpoint's work for that day. A record counts once everything that came in the same answer has been checked, and only if none of it was refused (2026-12-30). It counts only if a recognized member's standing is behind it, and from when that's established: for most as it's stored, and for a voucher or a record that names some, such as a receipt or a sponsorship, once those are walked (2026-12-31, [ADR 0048](decisions/0048-community-standing-and-sponsorship.md#which-records-are-work)). In any case it's work of the day it came on. Her node then asks that endpoint `worker`, whose work it was. That's the only credit: asking, announcing, answering `have`, holding and notifying earn nothing.
- The partner record keeps who served Kim's node, by direction and day.
- Bad data in a community's file ends that endpoint's work eligibility with Kim's node for 30 days.
- Membership vouchers and the records standing is derived from are community records: they take room in the budget as records do.

### The budget asks, each part answers (reviewed 2026-12-25)

The budget and standing called into each other, and this document asked for a review of that before threads (stage 6) and governance (stage 7) add kinds of record that must also make room or give it up. The review was done with [ADR 0049](decisions/0049-community-threads-and-replies.md#change-4-the-budget-asks-each-part-answers-2026-12-25)'s change 4. It took the direction suggested here: the budget owns making room, and asks each part of a community's records what it can let go.

**The rule now.** Only the budget decides that room is wanted, and how much. It never picks what goes. It asks a part, and the part answers by its own rules. There are three questions.

1. **How many bytes do you hold, and in which part?** The store keeps this for every community as its records change: all its records' bytes, and the essential ones among them. Whatever a part holds is in those two numbers, so no part is asked again and no round adds records up to know them.
2. **What would you let go next?**
3. **Let go of this many bytes.**

Two parts answer today. **The community's ordinary records** give their deleted targets first, then the oldest, others' before the owner's, and hers not at all when the room is for a record of her own. **Standing** gives its expired vouchers, the oldest first. Stage 6.2's discussion is the third: newcomers' replies past their tenth, then the oldest replies nothing answers, never the owner's own. It's asked before the ordinary records, wherever they're asked.

**What the review looked at, and what became of each.**

| Where the two met | What was found | Now |
| --- | --- | --- |
| The round's fit let standing's oldest expired vouchers go when a community's essential records didn't fit its share | The budget called standing's own removal, and the rule "enough to fit, or nothing and the community is paused" sat inside standing | Changed. The budget asks standing what it would give, decides, and then asks it to let go. The rule is the budget's |
| A checked record that needs room removes ordinary records in its own transaction | It reached the removal directly, beside the round's fit | Changed. It asks the same part the round's fit asks |
| Standing removes vouchers by rules of its own: one its walk refused, one that lost its period to a lower ID, one that no voucher names 60 days after its date | These aren't for room. Nobody but standing can say when they apply | Kept as standing's own. The budget isn't asked and needn't be told: each community's byte totals are kept in the transaction of any change to its records, whoever makes it |
| The room each community has for records in a round is worked out once a round and held in memory | Between rounds, a removal by standing leaves it counting more than is held | Kept. Until the next round it may pass over a record that would have fit, or let an ordinary record go for an essential one when it needn't have. It was said here that it never lets a community go over. Stage 6.2 found that it could, by the bytes a record lacked when its room was taken, until the next round's fit: 4,632 bytes on a node with 200,000, in a test of a busy thread. Corrected there ([ADR 0049](decisions/0049-community-threads-and-replies.md#what-the-node-tests-corrected)) |
| A voucher comes in as an ordinary record and becomes essential when its walk finds it valid | So essential bytes grow without passing the gate, and the reserve of a fifth doesn't bound them | Kept, as ADR 0048 has it. The share bounds them: past it, the round's fit asks standing, and pauses the community if that isn't enough |
| The condition that says which records are essential reads standing's walk: its verdict and, since change 1, whether standing handed the voucher over | One condition in one place, and the kept totals follow it by triggers | Kept. A change to it needs a migration that makes the triggers again |
| The owner is told when a node keeps only recent membership history | The budget's report reads a date on the subscription, which standing sets when it gives vouchers up and a pause for room clears | Kept |
| A record with no room in the budget may take it from what other communities hold past their shares | It counts all of that as removable. Where part of it is essential the removal comes short, and the record is refused room until the round's fit has dealt with that community | Not changed. It corrects itself within a round, and nothing is lost or over the budget meanwhile |

**What a part does beside removing is its own to say.** The ordinary records start the node's own cursors for the community again, so with room they're fetched back. Standing doesn't: the node keeps only recent membership history from then. Discussion won't either: its horizon moves forward instead ([ADR 0049](decisions/0049-community-threads-and-replies.md#60c-what-a-node-keeps), 6.0c).

**Pausing a community for room, leaving one, and a former subscription's remains** aren't a part's to answer: they remove everything but what's named to stay, and stay the budget's own.

## The numbers in one place

The node's own values. Those marked provisional were starting values the runs were to choose; none has been changed by a run.

| What | Value |
| --- | --- |
| Round | every 3 minutes; at most 10 pages a peer |
| A check's ask for a founding record | 10 seconds, connecting and answering together; one at a time on the node |
| A new subscription's check | 10 minutes; 8 contacts in its life; a silent or busy one asked again after 3 minutes, 4 times at most; 4 checks at once |
| A check after a pause for room | no end but a record served; a silent peer asked again after an hour |
| A subscribe request's answer | within 20 seconds |
| Community files fetched at once, whole node | 2 |
| A post's files count as new | 7 days |
| Sources asked in one fetch | 8 (provisional) |
| Announcement fan-out | 8; the author's 64 |
| Announced files taken an hour | 32 a sender, 512 a community, 2,048 a node |
| Announced sources kept (24 hours each) | 16 a file, 2,048 a community, 8,192 a node |
| Unseen posts' announcements waiting (1 hour) | 8 a sender, 64 a community, 256 a node |
| Pulls brought forward an hour | 1 a sender, 4 a community, 16 a node |
| Recovery | 1 question a community a round, 8 files; a peer 3 times, 2 hours apart; notes 2 hours |
| Questions about files the owner opened | 3 a community a round, 8 files a question; a peer hourly, the first fill's turn; 10 seconds a round on the whole node (provisional) |
| A source's wait for a file | 2, 4, 8 hours |
| A file's own wait | 15 minutes to 8 hours (provisional) |
| Busy wait | 3 to 30 minutes |
| A stalled part | 6 hours (provisional) |
| First fill | 3 peers a file, 3 questions a round, 256 files a question, 48 online hours (provisional) |
| Strangers taken as leads: introductions and askers together | 8 a community a UTC day. An asker only while the node is short of leads |
| Potential peers | 32 a community, 1,024 a node; 3 tries a day apart; 256 tries a day, 8 kept for first tries |
| Reachable peers | 64 a community, 4,096 a node; 14 days |
| Rechecks of a peer not carrying the community | 1 day after the first such answer, then 2, then 4; 3 asks a UTC day at most |
| Introductions after a resume | For 24 hours, until 4 nodes took it; after any pull, with or without a record |
| The owner's contacts kept | 8 a community |
| Short of leads | no usable peer and no lead waiting: at once; 1 to 3 usable peers: after 2 hours of fewer than 4 |
| The owner told | no usable peer: once its tries are made; 1: after 2 hours of 1 or none; 2 or 3: nothing. A node still waiting for its first try holds it back for 30 minutes at most |
| Anchors taken | 2 a turn, 6 a community a UTC day; turns 2, 4, 8, 12, then 24 hours apart, each varied by a fifth; from 2 hours again after a day not short |
| Nodes worked with, as anchors | last work under 90 days ago |
| A node that answered that it doesn't carry the community | not taken as an anchor for 30 days, or until its owner adds it or it serves |
| What's kept of an anchor | 30 days from each of its two dates; cleared in every round |
| An unanswered ask repeated after a pull that brought nothing | by a node short of leads, of a peer that came to serve in the last 24 hours; within the retries below |
| Referrals | 8 an answer; 7 unsuccessful asks a peer a UTC day; 64 retries a UTC day |
| Strangers' connections at once | 32 |
| Community budget | 10 GiB unless set; disk floor 2 GiB |
| Opened files' share of the room for media | 50% |
| Former subscriptions kept | 100 |
| A pause for room ends | at a quarter more room than it needed; one a round, each once a day |

**No per-file upload limit.** A node sends a file as fast as its upload and its places allow. An earlier rule held a node to a set number of whole copies of one file an hour; the maintainer decided on 2026-12-13 that real nodes have none until measurements justify one, and every run since has run without it. The rule and its test setting were removed on 2026-12-18 ([below](#removed)).

## Removed

What was built for this stage and isn't in the node any more. Nothing is left compiled in and switched off. A test can still set a kept mechanism's numbers, such as how many sources a fetch asks or how long a wait lasts, and that's how those are tested.

**The design tried first.** Stage 4 was first built as scarcity first: every subscriber counted every file's copies and kept the scarce ones. The amendment of 2026-12-10 moved that purpose to stage 9b, and the maintainer approved the code's removal on 2026-12-16, for after stage 4.6's acceptance ([below](#consolidation-decisions)). Gone from the node:

- the timed survey of copies, the estimating piece checks and fetching the scarcest first;
- checked, delayed releases and the target of 3 confirmed copies;
- the scarcity variants B to E of [ADR 0051](decisions/0051-scarcity-investigate-copy-release.md), none chosen;
- the claim hold;
- the count of "files under the target" in the list of subscriptions;
- the note of whether each peer was reached lately, which only that design read.

**Reading a run's late-files section across the removal.** The simulator's late-files section says, for each file a subscriber lacked, whether it knew a holder and how many confirmed copies it knew of. In reports made before the removal, a peer the node couldn't reach in the last hour wasn't counted in either. In reports made after, a confirmed copy counts for its 7 days whether or not its holder was reached lately: the node still knows of it. So "a known holder" and the confirmed copies can read slightly higher in a new report than in an old one of the same world. Nothing a node does differs. The section wasn't redesigned (the maintainer, 2026-12-16).

What ordinary distribution also uses stayed: the record of doubted claims, piece checks, the evidence about each file's sources, and the node's online-time clock. The code as it was is kept under the tag `archive/pre-consolidation`, with the simulator worlds and tests that ran it, so the runs in [the results](testing/p12-hosting.md) that name its settings can be made again from there.

Stage 9b isn't committed to bringing any of it back: preservation's design is decided on its own when that stage comes (the maintainer, 2026-12-10; in the [build plan](42-p12-build-plan.md#stage-9b--community-preservation-added-2026-12-10-a-new-adr) since 2026-12-16).

**The per-file upload limit, and a holder's own first spread.** A node could be held to a set number of whole copies of one file an hour, answering busy past them, and with that limit a new holder could send up to 8 copies in its first hour. Real nodes had no such limit since 2026-12-13. Both were removed on 2026-12-18, after the run at 1,000 was reviewed ([the reading](#what-settles-each-conditional-removal)). What changes with them:

- The tests that set the limit to make a node answer busy now turn on a fault kept for tests: the node answers busy at once to a request for a whole community file. Each checks what it checked.
- A run's report no longer counts requests refused "as past the file's copies for the hour", or a holder's first spread. The simulator's switches for both are gone. A run saved with a limit still says which.

**The old download route.** Until 2026-12-14 a node fetched community files from its own media endpoint, whose binding its owner's public ID signed, so the node sending a file knew whose node asked. The correction moved those fetches to viewing endpoints, and the old route stayed behind a test setting as the control of the correction's cost. It was removed on 2026-12-18, at stage 4.6's acceptance ([the reading](#what-settles-each-conditional-removal)): no node can fetch a community's file from its media endpoint now. The simulator's switch for it is gone; a run saved on the old route still says so.

**The two controls for comparisons.** Two test settings turned a kept mechanism off so that a run could compare: holders not announcing (a new post's file was then asked of peers at random, as before 2026-12-13), and recovery's first question not brought forward (asked 30 minutes after the record came, as before 2026-12-15). Both were removed on 2026-12-18, at stage 4.6's acceptance ([the reading](#what-settles-each-conditional-removal)). Every node announces and recovers as [described above](#finding-a-source), and there's no setting for either. What changes with them:

- No build asks a peer it knows nothing of for a new post's file. Peers asked at random remain only for the other files: an older post's that the owner opened, and the first fill's.
- The tests written before holders announced counted on peers asked at random. Each keeps what it checks. Where a test needs Bob's node asked for a file it doesn't hold, Kim's node is given his claim, as an answer to `have` would bring it, or his announcement. Where a test needs a missed announcement, the node is out of reach on the simulated network while it goes. No second way of distributing stays in the node for them.
- The simulator's switches for both are gone. A run saved with either off still says so.

**The author's first spread** (a copy schedule and a share of her node's places for her newest files) was built on 2026-12-13 and removed on 2026-12-15: uncapped it changed nothing, and capped it traded delivery for her part.

**The author's help** (the author's node naming one checked holder to a node about to ask it for a new post's file, which asked that holder first) was built on 2026-12-14 and removed on 2026-12-17: "the predetermined retention criterion was not satisfied" (the maintainer; the criterion is [below](#what-settles-each-conditional-removal)). Its table of the `who_hosts` asked before an author's node goes by a forward migration.

**Hosting notifications** were built on 2026-12-10, before holders announced to each other, and removed with the author's help on 2026-12-17. A holder told the author's node, after a random wait of up to an hour, that it held one of her files; her node checked a piece of each announced copy and, when it answered busy for a file, named up to 3 checked holders to a node that asked `who_hosts`. With holders announcing, the one world that compared them showed no difference that they made, and the author's help was their remaining use. The protocol loses `hosting` and `who_hosts`, and their four tables go by a forward migration. They held the last piece checks in community distribution: none is made there now.

## Not in stage 4

| What | Where |
| --- | --- |
| The subscribe sheet, subscriptions and the budget in the app | Stage 4.7 ([Doc 44](44-p12-4-7-app-requirements.md)) |
| Real communities, founded by election; several administrators' nodes as a community's doors | Stage 9 |
| Keeping files after their authors leave; keepers; departures | Stage 9b |
| Posts placed in communities, replies, the app opening files | Stage 6, and built: [Doc 46](46-p12-6-6-app-requirements.md) |
| Saving a file on purpose | Stage 9b, [9b.9](42-p12-build-plan.md#stage-9b--community-preservation-added-2026-12-10-a-new-adr) (the maintainer, 2027-01-02). Not built |
| Someone who hasn't subscribed being given a source | The discovery stages |
| Trimming records by age | Stage 12 |
| Telling one machine's endpoints from independent copies; Sybil resistance in discovery | P15 |

## What is still open

As of 2026-12-18. None of it changes what's described above. Three kinds, kept apart: what stage 4.6's acceptance left missed or owed, the decisions on what the cleanup removes, and investigations put off.

### Stage 4.6 accepted, and what it leaves owed

- **Accepted by the maintainer on 2026-12-18,** with six named exceptions and a list of what's outstanding ([the acceptance](testing/p12-hosting.md#stage-46-accepted-2026-12-18)). Every mark stays as written: one missed stays missed, one deferred stays deferred, one inconclusive stays inconclusive. Acceptance doesn't waive the corrections approved before it, or what the alpha still requires.
- **The six exceptions,** in a line each: the founder's two marks; two late posts at 1,000, through storage turnover; six newcomers short of peers at 1,000; other authors delayed during an author's outage, with upload capped; one seed where the marks ask for two; and an active author's original lost once in the fault worlds. Each has its result, its cause as far as it's established and its correction in the acceptance.
- **Outstanding, not passed:** the fault scenarios of parts 3, 5 and 7, whose validation waits on a rerun that isn't scheduled; and the worlds of parts 2, 4 and 9 deferred below.
- **What the results rest on:** [the run at 1,000](testing/p12-hosting.md#the-last-run-at-1000-subscribers-2026-12-17), [parts 3, 5 and 7](testing/p12-hosting.md#parts-3-5-and-7-founders-gone-subscribers-telling-lies-leaving-and-coming-back-2026-12-16-and-17), [part 8's final fault results](testing/p12-hosting.md#part-8s-final-results-2026-12-17-and-18) and [the trial with 32 MiB files](testing/p12-hosting.md#the-trial-with-32-mib-files-2026-12-18).
- **Parts 2, 4, 6 and 9** are set against the node tests, with [the maintainer's dispositions](testing/p12-hosting.md#the-maintainers-dispositions-2026-12-16) of 2026-12-16: three short node tests asked for, and three worlds deferred (20 communities catching up at once, 60 posts at once, a catalogue of 20,000 files), each mark kept as not shown. Multi-community responsiveness and ordinary feed performance stay requirements before the alpha.
- **The founder's mark,** as accepted and unchanged: "From day 3, at most 10% of the records and file bytes subscribers receive each day come from Alice's node." Both halves stand.
  - Records: in the runs at 1,000 of 2026-12-10 to 13, her records were at most 1.0% of what subscribers received. The comparison at 100 and the scaling series report file bytes only.
  - File bytes: missed in every run of that comparison and of the scaling series, at 11 to 27%. From 100 to 250 subscribers her upload grew as fast as the community's or faster, so the aim that her part falls as the community grows isn't met at 250.
  - The last run at 1,000: records 1.2 to 1.3%, file bytes 11.7 to 16.4% on days 3 to 5, still missed. After a post's first hour, her copies nearly all went to nodes whose own peers held the file but which knew no holder other than her. The maintainer asked for a targeted correction (2026-12-17): before the author's node, a node asks a few established peers about a file its owner opened ([the decisions](testing/p12-hosting.md#the-maintainers-decisions-2026-12-17)). The mark isn't rewritten.
  - The cleanup's validation, at 100 and 250 subscribers with upload capped: her file bytes on the last day 15.8% and 15.9% at 100, 19.6% and 18.3% at 250, before and after the cleanup, still missed ([the validation](testing/p12-hosting.md#the-cleanups-validation-2026-12-19)). The correction cut the tries for opened files and her upload a little, but not her share.
  - **Still outstanding** (the maintainer, 2026-12-19): the cleanup made distribution cheaper; it didn't solve how an author's upload grows with the community. The mark's targets stay as written.
  - **A proposal that bears on it,** not decided: [newcomer-assisted distribution](#proposed-newcomer-assisted-distribution-2026-12-20-not-decided).
- **Newcomers short of peers.** After the correction of 2026-12-16, every newcomer found its peers in the two runs at 250, and 994 of 1,000 did in the run at 1,000. 5 of the 6 short had an introduction taken. A node test shows one way that happens by the rules: the contact's first try fails ([Peers](#peers)). No defect was found, so by the maintainer's decision of 2026-12-17 it's an outstanding limitation. The run's own cause isn't established. A proposal that bears on it, not decided: [newcomer-assisted distribution](#proposed-newcomer-assisted-distribution-2026-12-20-not-decided).
- **Decided on the run at 1,000** ([the maintainer, 2026-12-17](testing/p12-hosting.md#the-maintainers-decisions-2026-12-17)). The 2 late posts are a named exception, storage turnover, with no change to what's kept or let go. The first vouchers, 13 of 997, go into stage 5.6 and stage 6's review of participation, and with them the trial with 32 MiB files' membership results (the maintainer, 2026-12-18): who may become a member doesn't change. The correction for the founder's mark merged with the cleanup; its effect is read in the cleanup's validation, above.

### A node held to an isolated contact (a peer discovery defect, 2026-12-22)

**Recorded by the maintainer's decision of 2026-12-22 as an ordinary defect of peer discovery.** It is kept apart from [the 30-day absence defect](testing/resilience.md#1-a-node-back-from-30-days-away-takes-no-further-part), which stays in the resilience record. It isn't fixed yet, and no design is chosen.

**What it is.** A node that is online throughout can't recover when every node it knows is cut off from the rest. It learns new names in two ways: from its peers' referrals, and from peers that take its introduction and then try it. A peer with no peers of its own refers nobody. Today's rule sends introductions only to nodes it already knows, so it has nobody new to introduce itself to. Other nodes may go on pulling from it, but they pull from throwaway viewing endpoints ([Which endpoint does what](#which-endpoint-does-what)), so it can't tell who they are. Once its only contact is cut off, it stays as it is: it takes in only what that contact has and can't earn standing. It goes on serving whoever pulls from it.

**Where it showed: three times in stage 5.6, by two routes.** Every node was online throughout, except the two cut off in part 8.

- **A member coming back through a cut-off node** ([part 8, seed 701](testing/p12-standing.md#part-8-on-seed-701-members-back-through-a-cut-off-node)). The world picks a returning member's contact at random. Both members who came back drew one of the two nodes cut off by 30 days away: Philosophy-01 on day 75, through Philosophy-08, and Philosophy-02 on day 100, through Philosophy-09. To the run's end, each member's node pulled only from its contact. Philosophy-01's own node showed Philosophy-01 lapsed for 45 days while 14 other nodes showed a member. 15 nodes, its contact among them, pulled from it 687 times, and every record they asked for came. On seeds 501 and 601 the contacts were nodes in ordinary use, and the same return worked.
- **A newcomer whose contact never serves it** ([part 7's circle worlds](testing/p12-standing.md#batch-1-results-2026-12-20), every seed). The world picks a newcomer's contact at random from every node subscribed. Every ordinary newcomer that drew a circle node, which serves only the circle, never earned standing: 3 on seed 501, 3 on seed 601 and 2 on seed 701, the same in both circle worlds of a seed. Each asked its contact, got nothing, and knew no other node.
- **Harm and effort.** A newcomer or returning member who meets the community through one broken, cut-off or hostile node stays outside it for as long as it runs. They see their own standing lapse, and can't do the work that earns it. Keeping someone out this way takes one node that is their contact and serves them nothing. Mallory can't forge anything this way. She can only shut the person out, and only if she is the one contact they have.

**Related findings.**
- [A newcomer whose first try failed](testing/p12-hosting.md#a-newcomer-whose-first-try-failed-2026-12-17): an outstanding limitation ([Peers](#peers)), with about 36 hours to its first referrals.
- [The six newcomers short of peers at 1,000](testing/p12-hosting.md#stage-46-accepted-2026-12-18): stage 4.6's third exception. Two of them were still nobody's peer 76 hours on, and the cause isn't established.
- [Peer turnover](testing/p12-hosting.md#newcomers-let-in-pushed-out-and-no-way-back): at 250 subscribers, nodes on almost nobody's list, of which 3 of 505 became members. What such a node's owner publishes isn't heard either: 22 of 50 notes weren't, in [eight days of today's rules](testing/p12-hosting.md#todays-rules-at-250-for-eight-days-variant-a-2026-12-25) (2026-12-25). [Stage 6.5's world at 250](testing/p12-threads.md#each-miss-and-its-cause) shows it for talk: after five days 79 of 251 nodes couldn't be heard by everyone. Most of what their owners reacted with reached nobody, and so did something one of them took back (2027-01-02).

**The peer-retention amendment** ([ADR 0047, 2026-12-21](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-21-peers-that-work-are-kept-and-an-overlooked-node-gets-back-in)) is approved as a design and isn't in force. It wouldn't close this case as it stands:
- Its way back in introduces a node again to the peers it knows, its contact first. A node whose only known peer is cut off still has nobody new to reach.
- Its open places fill from introductions and referrals, which such a node never receives.
- It names a cut-off group as what it can't see.

The fix is to be designed with that amendment, and is handed to review with it, including what viewing endpoints may and mustn't reveal. Nothing is built yet. The [community doors of stage 9](#settled-for-later-stages) are a later way in.

**Read again, and a design accepted (2026-12-22).** The review asked for above was made on the code and the saved results, with nothing run. It changes how this defect is described, and nothing above is rewritten.

- **It is three cases.** A node that never subscribed, because its one contact answered that it doesn't have the community. A node that subscribed through a contact with no peers of its own. And a node that was working and lost every peer.
- **The circle worlds' newcomers are the first case.** They never held a subscription: the check of the founding record ended at the contact's first answer, nothing was left on the node, and the harness recorded them as joined ([the reading](testing/p12-standing.md#the-circle-worlds-newcomers-read-again-2026-12-22)). Their contacts weren't cut off. So the sentences above that have them take in what the contact has, and go on serving, describe only the two members of seed 701.
- **Seed 701's two returning members are the second case,** as described above.
- **The third case** is the node back from 30 days away, which stays in [the resilience record](testing/resilience.md#1-a-node-back-from-30-days-away-takes-no-further-part).
- **A member who leaves is still asked for 14 days,** as [noted on 2026-12-20](testing/p12-standing.md#batch-1-results-2026-12-20) and left for the backlog. The review counted it again and proposes its rule with the rest.
- **The design** for all of it is [ADR 0047's amendment of 2026-12-22](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-22-a-peer-that-has-left-contacts-that-last-and-a-way-out-for-a-node-with-nobody-to-ask): a subscription checked through several contacts, contacts that last, a node short of leads trying them and its partners of before, the owner told when nothing can be done, and a peer that no longer carries the community left alone. The maintainer accepted it on 2026-12-22. Only the last of these is built; the rest isn't in force.
- **Built since:** the check through several contacts ([how a subscription is checked](#how-a-subscription-is-checked), 2026-12-22), and the contacts that last, the tries of them and of the nodes worked with, and the owner's notice ([a node short of leads](#a-node-short-of-leads), 2026-12-23). The second case is shown closed by a node test, with a member back after 15 days. The third is shown for a node whose clock moves 30 days on: it tries a contact in its first round. The scenario that judges that return stays the resilience record's.
- **Seen in a small world since** ([2026-12-23](testing/p12-hosting.md#contacts-and-anchors-the-small-world-before-and-after-2026-12-23)): a member back through a node that knows nobody had 3 other peers after 2.2 hours, through nodes hers had worked with. Without parts 4 and 5 she had none in the 108 hours left. What it leaves is the contact itself, next.

### An isolated contact receives no posts (2026-12-23, for the peer-retention work)

**Recorded at the maintainer's request, for [the peer-retention work](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-21-peers-that-work-are-kept-and-an-overlooked-node-gets-back-in).** **Fixed for the prototype on 2026-12-24,** by [an asker taken as a lead](#a-node-short-of-leads). What follows is as it was recorded, before the fix.

**What it is:** the other side of the defect above. There, Vera's node is stuck, because the one contact it has knows nobody. Since parts 4 and 5 hers finds others. Her contact's still doesn't.

1. Iris's node holds the community and knows no other node.
2. Vera subscribes through it. Her node then finds others by another way, and names Iris's to them, as a peer that serves it.
3. Each of them tries Iris's node, gets the founding record, lists it, and goes on pulling from it.
4. None of them lets it know that they are there. So it has nobody to pull from, and Iris gets no posts for as long as that lasts.

**Where it showed:** in [the small world of 2026-12-23](testing/p12-hosting.md#contacts-and-anchors-the-small-world-before-and-after-2026-12-23), with every node online. At the end 18 nodes listed Iris's node, and it held none of the 69 posts written while it was there. Igor's and Ida's were on 18 lists too, and held none of 36. No introduction had reached any of the three. Without parts 4 and 5 the same came of Iris's and Igor's. Ida's got one introduction there, from Quinn's node, which was as cut off as itself, and no posts.

**Why, by the rules as they are:**
- **Nobody introduces itself to it.** A node does that only while it has fewer than 4 usable peers, and only after a pull that brought a record. The nodes that were given Iris's name had their peers already. Vera's was still short, but all it can get from Iris's is the founding record, once a day, and by the second day it had its peers too. Rosa's and Quinn's were short as well when they came back. But a node that once had its peers first waits until it has been short of them for an hour, and by the next day's founding record they had theirs.
- **Nobody names anyone to it.** Only a node's own peers do, and it has none.
- **It can't tell who pulls from it.** Pulls come from viewing endpoints, so that nobody can.
- **It's asked by nodes it could know, and makes nothing of it.** Each of the 18 asks it for names about once a day, from the community media endpoint, which shows whose node it is. It answers with an empty list, as the asker isn't a peer of its own, and notes nobody: only an introduction does that.
- **It has nothing of its own to try.** Its owner gave it no contact, and it has worked with nobody.

**What the owner sees.** Since parts 4 and 5: "Not receiving this community", within 3 minutes, with *Add a contact*. A contact she adds is tried in the next round. Before, she was told nothing. If she does nothing, she gets no posts and can't do the work that earns standing. Nothing false reaches her.

**Where it would come up:** at a node that holds a community and has lost every peer, once someone names it as their contact.

**What the amendment of 2026-12-21 would do for it, as approved.** Read from its text, not tested:
- **Its way back in doesn't reach it.** That is for a node that few others count: it introduces itself again to peers that don't count it. Iris's has no peer to introduce itself to. The 18 that list it are each on 17 lists themselves, so by that rule none of them is short, and none would introduce itself to it.
- **Its open places would stay empty there.** They fill from introductions and referrals, and neither comes.
- **Its comparison wouldn't show it.** The mark for who is included counts the lists a node is on, and Iris's is on 18. A run must also count the nodes with nobody to pull from, and the posts each node holds. The small world's harness reads both.

**The rule that fixes it, accepted for the prototype on 2026-12-24.** It is in [ADR 0047's amendment of 2026-12-23](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-23-a-node-asked-for-names-may-take-the-asker-as-a-lead-and-what-the-comparison-must-also-count). In short:
- **Iris's node takes a node that asks it for names as a lead,** while it is short of leads. The request comes from the asker's community media endpoint, as an introduction does, so nothing is read from a viewing endpoint. The asker gets the empty answer it got before.
- **It is a lead and no more:** counted in the 8 strangers a day, tried as any lead, with no place, credit or standing. Nothing is kept about an asker that isn't taken.
- **The comparison will also count** the nodes with nobody to pull from, the posts each node receives, and whether a node's own post is heard.

**Built** in [#611](https://github.com/Jayotis/open-social-p2p/pull/611). In its node test Iris's node holds a post within the hour in which another node first lists it. Without the rule it holds none 72 hours on, with 6 nodes pulling from it.

### Some minutes offline can leave a small community silent for an hour (2026-12-24, for the public alpha)

**Recorded at the maintainer's request on 2026-12-25, to be investigated before the public alpha.** No correction is chosen or authorized.

**What it is.** A peer that didn't answer isn't asked again for an hour ([Peers](#peers)). Kim's node keeps to that also when it was her own connection that was down: every peer it tried in those minutes counts as one that didn't answer. It tries at most 9 a round for each community. So where it knows no more than about 9, some minutes offline can leave it nobody to ask for the rest of the hour.

**Where it showed:** with four nodes, while stage 5.7's device check was prepared. Three of them were off for 6 minutes, which is the same to Kim's node as being offline itself. All five of her communities came back an hour after the three did. A post Bob wrote in that hour was on Cora's node after 20 seconds, and on Kim's after 39 minutes.

**Seen again on a phone, 2026-12-25,** during stage 5.7's device check. One step switches off the two nodes that Kim's pulls Birds from, in turn: Cora's for half a minute, Bob's for 5 minutes, then Cora's for 4. Her node asked each of them while it was off. Bob's was back at 18:06:22 and Cora's at 18:10:08. After that nobody did anything, and both communities came back by themselves:

| Community | Who else carries it | Didn't answer | Could be asked again from | Arrived again | Nobody to ask for |
| --- | --- | --- | --- | --- | --- |
| Walks | Bob | 18:02:00 | 19:02:00 | 19:04:23 | 62 minutes |
| Birds | Bob and Cora | Bob's 18:06:21, Cora's 18:10:02 | 19:06:21, Bob's | 19:07:28, from Bob's | 57 minutes |

The last minutes are the wait for her node's next round. When each arrived again was read every 10 seconds. The warning for Birds went from the page she had open. Activity and notifications said nothing of it, as they wait for 2 hours. The same step that morning had left Walks and Bees with nobody to ask from about 10:46 to 11:47.

**What that adds:** her own connection needn't drop, and the others needn't all be off at once. One of Birds' two was on at almost every moment. It's enough that each is off for some minutes within the same hour, as when both restart for an update.

**What it costs.** Nothing was lost: the posts come late. Until then the community's page says that her node has no node to pull it from, and offers *Add a contact*. A contact she adds is asked in the next round, unless it's a peer her node has just tried: that one waits out its hour.

**Not only small communities, by the rules.** With 64 peers and a round every 3 minutes, 25 minutes or more offline would use up a full list the same way. That isn't measured.

**What to find out:**
- How a node can tell that its own connection was down. A round in which nobody at all answers is one sign.
- Whether it should then leave those tries out of the hour's wait. That is proposed, not decided. What must stay is that a peer that is really gone isn't asked every round.
- How often and for how long home connections drop, on real nodes.

### A first post could wait a day where nothing was published yet (2026-12-25, corrected 2026-12-26)

**Corrected on 2026-12-26** ([ADR 0047](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-26-the-founding-record-a-check-brought-counts-as-served)). It was recorded at the maintainer's request on 2026-12-25, to be resolved before [stage 6.1](42-p12-build-plan.md#stage-6--threads-and-nested-replies-docs-25-36-adr-0049) enables placements. A placement counts only with two receipts dated within 24 hours of it, and this wait could use those hours up. Part of it is left, below.

**What it was.** Kim subscribes, through Alice's node, to a community that holds only its founding record. Kim's node introduced itself only after a pull that brought a checked record ([Peers](#peers)). The founding record came with the subscription's check, which isn't a pull. Nothing else was published, so no pull brought a record until the founding record was asked for again a day later. Until then no node knew of Kim's, and nobody pulled what she posted.

**Where it showed.** During stage 5.7's device check, on real nodes:
- With two nodes, five rounds after Kim posted, Alice's node didn't have the post and knew of nobody. Then Alice posted. Kim's node had Alice's post after 15 seconds, and Alice's had Kim's a minute later.
- In another community nothing was published for a day. The node Kim had subscribed through first knew of hers 24 hours and 2 minutes after she subscribed.

An earlier sign fits it: in a small simulated community on 2026-12-17 ([#522](https://github.com/Jayotis/open-social-p2p/pull/522)), a founder who hadn't posted still had no peer a day after founding, and had one within six minutes more.

**What corrects it.** The first pull after a check in which a peer served the founding record counts as one that brought it. So Kim's node introduces itself in its first round, as where something is published. No limit changes. In the node test `community_first_post`, Alice's node has Kim's post after one round of each, and so has a third node that pulls from Alice's.

**What is left, and what it means for 6.1** ([placements and receipts](decisions/0049-community-threads-and-replies.md#61-placements-and-receipts)). Read from the rules, as nothing of 6.1 is built.

- **More than 8 subscribers through one node in a day.** Alice's node takes 8 introductions a community a UTC day, and names nobody to those it puts off. In the node test `community_first_day` twelve subscribe through hers at once. With a round an hour, she has the first eight's posts after 1 to 8 hours and the other four's after 33 to 36. If one of the four places a post meanwhile, it can't get two receipts in time. Her node may place it again when the 24 hours are over. It isn't lost, but it counts a day late or more. The limit is the same for any community, new or old, and [stage 9 takes it up](decisions/0047-community-subscriptions-and-hosting.md#decided-a-popular-door-goes-to-stage-9).
- **Alone in a community, Alice has no witness.** Sponsoring a post and recognizing a Writer wait until her node has read a peer's membership list, and a witness must have read a peer's lists in the last hour. She has a peer to read them from once the first subscriber has introduced itself, no longer a day after. ADR 0049 doesn't say whether placing a post waits for that as well.
- **Who isn't affected.** Someone who replies, or places a post with a sponsorship, has pulled a record to do it, so their node has introduced itself.

**To settle with 6.1:** whether a placement should wait until a peer has taken the node's introduction, so that its 24 hours don't begin before anyone can hear of it.

**Settled with 6.1's draft on 2026-12-26** ([ADR 0049](decisions/0049-community-threads-and-replies.md#decided-when-a-placement-is-signed)). An accepted introduction isn't a sign that anyone pulls, so it's the wrong thing to wait for. Instead the author's node holds the placement, unsigned, until some node has read the community's list of posts from it in the last 24 hours, and signs it then. So a placement by someone not yet heard waits, where it would have failed after a day. Alone in a community, Alice's request waits too, for a peer's membership list as well as for a reader.

### Discovery isn't read from a node built before discussion (2026-12-25, to resolve before the discovery scope gains records)

**Recorded at the maintainer's request on 2026-12-25. It harms nothing today: no kind of record sits in the discovery scope.** It must be resolved before any stage puts one there.

**What it is.** A pull reads a community's scopes in a fixed order: administration, moderation, membership, content, discussion, discovery. Discussion was added for stage 6 ([ADR 0049](decisions/0049-community-threads-and-replies.md#changes-5-to-7-sync-for-discussion-2026-12-25), changes 5 to 7). A node built before that can't read a request for discussion and ends the connection on it. The pulling node takes that as the end of the pull, not as a failure, so long as that peer has never answered for discussion. Without that, every pull from an older node would count as failed after the peer had served all it has, and the peer would be set aside for an hour each time.

**The limitation.** Discovery comes after discussion. So Kim's node, on the new build, never asks Bob's node, on the older one, for discovery. If discovery held records, Kim's node wouldn't get them from Bob's, with no failure shown.

**Who isn't affected.** Two nodes on the new build. A node on the older build that pulls from a newer one: it asks for the five scopes it knows and is answered as before.

**What to settle, before discovery gains records.** One of these:

- No node of the older build is left on the network. Before any public release that's a matter of updating the nodes that exist.
- Discovery moves ahead of discussion in the order of a pull. No reply needs a discovery record to be checked. Whether a discovery record will need discussion depends on the kinds put there, and none is defined. It would change [ADR 0049](decisions/0049-community-threads-and-replies.md#60f-sync-for-discussion), 6.0f, which places discussion "before discovery".
- The pulling node opens a second connection for the scopes after discussion.

**Held by:** `a_peer_built_before_stage_6_is_pulled_as_it_was` (`tests/community_discussion_sync.rs`) shows the pull ending without a failure. Nothing tests discovery from such a peer: there is nothing to list.

### Proposed: newcomer-assisted distribution (2026-12-20, not decided)

Recorded at the maintainer's request, beside the founder's mark and newcomers short of peers (above).

**Its aim:** each subscriber that joins soon becomes a source the others hear of. Rising demand then brings rising capacity, and nothing more is asked of the author's node.

**What it holds up:** nothing. It isn't built, and nothing of it is decided. It holds up neither the prototype nor stage 5.6's series, whose binary stays pinned.

**What the saved results say** ([the investigation](testing/p12-hosting.md#newcomer-assisted-distribution-what-the-saved-results-say-2026-12-20)):

- **Newcomers already catch up from established nodes.** At 1,000, on the day 700 joined, 9.4% of what newcomers fetched came from Alice's node.
- **Alice's part is a post's first hour.** From 100 to 250 subscribers, the share of subscribers that fetched each of her posts from her in its first hour rose from 28–29% to 34–35%.
- **Announcements are dropped more as the community grows.** Over the same step, the share of announcements dropped because the receiver doesn't count the sender as its peer rose from 33% to 70%. It was 65% at 1,000.
  - **Why it happens:** Kim's reachable peers are the nodes she pulled from. A pull doesn't say who made it, so Bob, whom she pulled from, counts her back only if she introduced herself to him or he happened to pull from her too.
  - **Not established:** whether this is why Alice's part grows.

**The proposal: two steps.** The second comes only if the first leaves newcomers unheard.

1. **Tell first the peers that listen.** Kim's node already learns which of its reachable peers count it as theirs. A peer could do any of these only because it counts Kim's node:
   - announce to it;
   - introduce itself to it;
   - answer its ask for referrals with referrals.

   When Kim's node comes to hold a new post's file, it fills its 8 places in this order:
   1. the peers it noted asking about that file, as now;
   2. peers known to count it, at random among them;
   3. any places left, at random, as now.

   **What doesn't change:**
   - The wire.
   - The node told.
   - Whom a node fetches from or serves. One-way service stays normal.
   - The author's node announcing her own post. It keeps its 64 as they are: if more of those were heard, more nodes would likely fetch from her early.

   **For Kim, as a newcomer:**
   - She introduced herself to Bob, her contact, so Bob knows she listens, and his announcements reach her early.
   - Hers reach him.
   - When Bob fetches from her a file he lacked, his node credits her work.
2. **Newcomers counted both ways.** In its first week in a community, Kim's node keeps introducing itself until 4 of its reachable peers are known to count it. Today it stops once it has 4 usable peers. The per-peer limits stay as they are, and so do every node's 8 introductions a community a day.

**Considered and not proposed:**

- **Taking an announcement from a node the receiver doesn't count, as a hint.** Only established peers' announcements count. That way, a node must serve checked records before it can steer anyone's fetches ([ADR 0047, 2026-12-13, part 1](decisions/0047-community-subscriptions-and-hosting.md#part-1-unknown-senders-announcements-are-dropped)).
- **A list of what established nodes hold, sent to a newcomer.** Its catch-up already comes more than 90% from them.
- **Places kept for a node's newest peers.** Step 1 already puts a newcomer that introduced itself among the few peers its contact tells first. Going further would favour being new rather than doing the work.
- **Anything about standing.** Credit stays work asked for, lacked and checked. Who may become a member doesn't change ([the maintainer, 2026-12-18](testing/p12-hosting.md#stage-46-accepted-2026-12-18)). Distribution can bring members' fetches to a newcomer; it can't make members want more.

**Harm and attacker effort:**

- **Step 1.** To be among those a node tells first, Mallory's node must be its reachable peer, serving it checked records, and must announce or introduce itself to it.
  - **What she can do:** a node that takes the places and never serves wastes them, as it does today when it's picked at random.
  - **At scale:** a crowd of such nodes could take most of a node's places. If a run shows that, 2 places would stay at random.
  - **What leaks:** nothing new. What a node tells is that it holds a new post's file, which every subscriber fetches anyway.
- **Step 2.** More introductions in newcomers' first week compete for the 8 each node takes a day. That competition is what turned newcomers away on [2026-12-13](testing/p12-hosting.md#the-small-worlds-with-holders-announcing-2026-12-13), so it is measured against the newcomers' mark before anything else. A newcomer's media endpoint also becomes known to a few more nodes ([what others can learn](#peers)).

**How it would be judged,** once a run is authorized: small worlds first, then 100 and 250 subscribers on the cleanup's validation's seed, against its saved runs.

- **Marked:**
  - the founder's mark as written, with Alice's copies of a post in its first hour;
  - other authors' posts reaching 95%;
  - newcomers with 3 peers within a day, which must not get worse;
  - failed asks a subscriber a day.
- **Reported, not marked:**
  - announcements dropped as from a node the receiver doesn't count;
  - newcomers' credited work;
  - pairs working together on 3 UTC days;
  - the curve of membership.

**For the maintainer to decide:**

- whether to take it forward;
- whether it waits for the end of stage 5.6's series. It can't change the series, whose binary is pinned, but it would change distribution on main;
- whether step 2 comes with step 1, or only after step 1's result.

**The maintainer's decision (2026-12-20):**

- **Step 1 is investigated on its own.** Step 2 waits until step 1's effect is understood.
- **Some places stay random,** so the peers told keep varying and the same established nodes aren't favoured again and again. As built for the comparison, 2 of the 8.
- **The signs that a peer takes announcements are bounded and expire.** As built: 2 days from the last sign, only from the node's own peers, at most 4,096 on the node.
- **The implementation and its tests are kept apart from stage 5.6's series.** The series isn't interrupted, and its binary stays pinned.
- **A before-and-after comparison runs once the series allows it,** measuring:
  - announcements taken and dropped;
  - the author's upload, above all in each post's first hour;
  - the time copies take to spread;
  - how upload work is shared among subscribers;
  - newcomers' peers and their chances to earn membership;
  - failed asks and protocol overhead.
- **The comparison is to determine whether dropped announcements actually cause the author's upload problem.**
- **No author-centric holder tracking comes back, and no new protocol message,** unless the evidence shows a need.
- **The production change merges only after the measured results.**

**How the comparison is read,** fixed before it runs:

- **Two builds of the simulator:** main, and main with step 1. They run the cleanup's validation world: seed 7, 100 and 250 subscribers, upload capped. The two builds run at once, one at each size, on the same cores, so both get the same load.
- **Its reading:**
  - If step 1 cuts the announcements dropped and Alice's first-hour copies a post fall with them, dropped announcements are a cause, and the size of the fall says how much of one.
  - If the drops fall and her copies don't, they aren't the cause.
  - If the drops barely fall, the comparison doesn't answer the question, and that is what's reported.
- **The marks are unchanged.** Each comparison is one run a side, so a difference of a few files or minutes is within what two runs differ by.

**The result (2026-12-21): the question isn't answered** ([the comparison](testing/p12-hosting.md#newcomer-assisted-distribution-step-1-before-and-after-2026-12-21)). Step 1 barely cut the announcements dropped, from 70% to 65% at 250 subscribers and from 34% to 30% at 100. Alice's first-hour copies a post went from 84 to 79 and from 30 to 27. Its signs go stale: at 250 a node replaces its whole list of peers about twice a day, while a sign is trusted for two days. #590 stays an open draft, not merged (the maintainer, 2026-12-21).

**What came of it: [peer turnover](testing/p12-hosting.md#peer-turnover-what-the-saved-results-say-2026-12-21)** (2026-12-21, from saved results, at the maintainer's request). A full list of peers pushes out peers that work, within about 7 to 9 hours at 250 subscribers. About four nodes in ten there end up on almost nobody's list, with no way back, and almost none of them become members. Dropped announcements don't look like the main cause of Alice's part. Approved as a design on 2026-12-21, and built only as drafts: keep proven peers beside a rotating part for discovery, together with a way back in for a node few others list ([the amendment](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-21-peers-that-work-are-kept-and-an-overlooked-node-gets-back-in)). This document describes it only once it's in the code. Of its comparison, today's rules [ran first](testing/p12-hosting.md#todays-rules-at-250-for-eight-days-variant-a-2026-12-25), to 2026-12-25: at the end 110 of 250 subscribers couldn't be heard. Both parts together [ran the day after](testing/p12-hosting.md#kept-peers-and-a-way-back-in-at-250-for-eight-days-variant-d-2026-12-26), to 2026-12-26: at the end all 250 could be heard, and every mark was met. Neither part has run alone, and none of it is in force.

### Consolidation decisions

Stage 4.6 closes with a smaller implementation, not another investigation. The maintainer's decisions of 2026-12-16 on what goes, with those of 2026-12-17 and 18 on the conditional rows. Nothing was removed before the remaining results were reviewed and stage 4.6 was accepted, on 2026-12-18.

| What | Decision | Waits on |
| --- | --- | --- |
| The [design tried first](#removed): the survey of copies, estimating checks, scarcest first, checked releases, the scarcity variants, the claim hold | Removed. What ordinary distribution also uses stays: the record of doubted claims, piece checks, the evidence about each file's sources, and the node's online-time clock. The count of "files under the target" in the subscription list goes with it. | Settled: removed after the acceptance of 2026-12-18 |
| The per-file upload limit, and a holder's own first spread | **Removed** (the maintainer, 2026-12-18). The run at 1,000 showed no need for a per-file limit ([below](#what-settles-each-conditional-removal)). The tests that used the limit only to make a node busy keep what they check, by a fault kept for tests ([above](#removed)). | Settled |
| The controls for comparisons: holders not announcing, recovery's first question not brought forward, fetching from the media endpoint | **Removed** (the maintainer, 2026-12-18; [above](#removed)), now that the results they compared are accepted. Tests that need a missing announcement get it as a fault, not as a second architecture. The old download route, the less private one, isn't kept. | Settled |
| The author's help | **Removed** (the maintainer, 2026-12-17): "the predetermined retention criterion was not satisfied". It was to stay only for a meaningful operational benefit, one that justified what it adds in protocol, database, verification and privacy ([below](#what-settles-each-conditional-removal)). | Settled |
| Hosting notifications | **Removed** with the author's help (the maintainer, 2026-12-17). They weren't kept for stage 9b's sake. The piece check itself stays in the node; nothing in community distribution makes one now ([above](#removed)). | Settled |
| Short waits | **Kept** (the maintainer, 2026-12-18). The last runs didn't confirm that none ever begins: 488 began in the run at 1,000 ([below](#what-settles-each-conditional-removal)). They stay as built, with their settings of 15 minutes and 3 a file, and so do the [four waits](#waits-after-a-failed-ask). | Settled |
| Counters kept for finished experiments | Removed. Detailed instrumentation for simulations moves behind a test-only feature. A node keeps small, local diagnostics for troubleshooting: connectivity, synchronization, storage pressure, busy conditions, invalid data, transfers and failed background tasks. No telemetry, no public rankings, no reading histories. | Each with the removal it follows |
| Test settings that nothing sets | Become constants where what they govern stays. One, written for standing's measured run (stage 5.6), stays until that run. (Kept after it, with that run's other settings: [stage 5's closing review](45-p12-5-7-membership-interface.md#stage-5s-closing-review).) | The first removal |

The plan is settled but for the conditional rows, and its scope isn't widened.

**Not in this cleanup:** follower and community distribution stay two paths; the tables of evidence and the four waits aren't merged; and the relation between the budget and standing isn't redesigned ([above](#what-standing-reads-from-it)). It was reviewed on 2026-12-25, with stage 6's foundations ([The budget asks, each part answers](#the-budget-asks-each-part-answers-reviewed-2026-12-25)).

**How it's done.**

- **A tag** keeps the code before the cleanup, with the reports, seeds, settings and protocol samples the results rest on.
- **Each removal is its own reviewable change,** with the full tests.
- **Tables go by forward migrations,** each on its own after the code that used it, and never as part of squashing the migration history.
- **An upgrade from a populated database of before is tested:** subscriptions, own-post holds, standing evidence and vouchers. The database is made at the tag, by the tagged code.
- **The saved results stay readable.**
- **The released binary is checked in CI,** built with the simulation features off: it sets up its database, starts its background workers, and answers a basic request from a client.
- **Sizes are measured the same way at the tag and after the cleanup,** by one script: production code, tests, the simulator, database tables, protocol messages and experimental settings, each reported on its own.
- **One bounded validation closes it:** a world at 100 subscribers and one at 250, on seeds already run on the tagged code, and the lab's real nodes. The run at 1,000 isn't repeated unless a material regression specifically calls for it.
  - It also validates the [questions about files the owner opened](#finding-a-source). It reads them from the downloads: of the opened files that came, how many and how many bytes their authors' nodes sent, and other subscribers' nodes, each node counting as the files come. The share isn't inferred from posts' ages. The tagged code didn't count this, so the validation reports the share as measured. Beside the tagged runs it compares the author's upload, and the opened files' failed asks and delays.

**The cleanup as measured (2026-12-19).** Everything in the table above is merged, each removal as its own change with main's tests run after it. Migrations 1 to 88 are byte for byte those of the tag; the six new ones follow in order (three that drop the removed designs' tables, one that drops a column, one that adds a column for a subscription paused for room, and the tag index).

| | At the tag | After the cleanup |
| --- | --- | --- |
| Production code, lines | 81,020 | 78,000 |
| Test code, lines | 54,884 | 53,695 |
| The simulator, lines | 50,830 | 47,000 |
| Database tables (of them the communities') | 157 (59) | 148 (50) |
| Database columns | 687 | 650 |
| Community protocol requests | 11 | 9 |
| The simulator's settings in the node (of them the communities') | 73 (24) | 57 (9) |
| The node's release binary, bytes | 60,677,160 | 60,190,912 |
| Main's tests, minutes of all jobs together (one run each) | 149 | 134 |

A line counts if it isn't blank and isn't only a comment. The bounded validation at 100 and 250 subscribers is [in the hosting results](testing/p12-hosting.md#the-cleanups-validation-2026-12-19): distribution works as it did, at less cost in asking; membership comes a few hours later at both sizes, for a cause not established. The maintainer accepted the validation on 2026-12-19 and carried the membership difference into stage 5.6 as a measured finding ([the reading](testing/p12-hosting.md#the-maintainers-reading-2026-12-19)). The lab's real nodes were then updated, each from a checked backup: [every node kept what it held](testing/p12-hosting.md#the-labs-real-nodes-2026-12-19).

#### What settles each conditional removal

Set on 2026-12-16, before the results they wait on were read, so that reviewing those results is a reading and not another investigation. The maintainer decides each; these say what the decision is read from.

| What | It goes | It stays |
| --- | --- | --- |
| The per-file upload limit, and a holder's own first spread | Unless the next column applies. A mark missed for another cause doesn't keep it. | Only if the run at 1,000 misses a delivery mark and the cause is traced to copies of one file taking a node's places while other new files wait |
| Holders not announcing; recovery's first question not brought forward | When the run at 1,000's results are accepted. They served comparisons already written up, and nothing awaited argues for a control. A test-only way to lose a node's announcements stays, as a fault: recovery exists for it. | No |
| Fetching from the media endpoint (the old route) | At acceptance. The cost it was kept to explain is an [investigation put off](#investigations-put-off). | Only if the maintainer wants that cost traced before the cleanup, and then for that alone |
| The author's help | Unless the next column applies. Counted as marginal, and not enough alone: a few points off the author's part, posts spreading sooner inside a mark already met, or fewer failed asks. | Only if, on both further seeds at 250 with upload capped, it either turns a mark missed as built into one met, or lowers the author's node's upload by at least a quarter. And no mark is worse with it, capped or not. |
| Hosting notifications | With the author's help. Their other use, naming holders after a busy answer, is what holders announcing replaced. | Only with the author's help, as its input |
| Short waits | If none began in the run at 1,000 or in part 8's final fault runs, and no other rule reads their count | If one began. The maintainer then decides on what it did. |

What the author's help adds, to be justified: two protocol messages, five tables, a piece check of each announced copy on the author's node, and every subscriber's node telling each author's node, under its public identity, which of her files it holds.

**The per-file upload limit, read on 2026-12-18: it goes, with a holder's own first spread.** The run at 1,000 missed its delivery mark: 57 of 59 posts were held by 95% within 6 hours. Both late posts had passed 95% in their first hour and were then let go by subscribers who had just joined, which is storage turnover. Nothing in the run traced the miss to copies of one file taking a node's places while other new files waited, so the row's second column doesn't apply ([the run](testing/p12-hosting.md#the-last-run-at-1000-subscribers-2026-12-17)). The maintainer's decision, with stage 4.6's acceptance: remove both.

**The old route, read on 2026-12-18: it goes.** The maintainer accepted stage 4.6 without asking for the route's cost to be traced first, so the row's second column doesn't apply. That cost stays an [investigation put off](#investigations-put-off).

**The two controls, read on 2026-12-18: they go.** Their row waited on the run at 1,000's results being accepted, and the maintainer accepted them with stage 4.6. The comparisons they served are written up, and the code that made them is under the tag `archive/pre-consolidation`.

**Short waits, read on 2026-12-18: they stay.** The row's second column applies. In the run at 1,000, with upload capped, 488 began: 400 on the day 700 subscribers joined, 85 the day after, 3 the day after that. In the capped runs at 250, 1 or 2 began in three of seven. None began in part 8's six final cases, or in any uncapped run ([the counts](testing/p12-hosting.md#short-waits-in-the-last-runs-2026-12-18)). What they did wasn't counted: a run records that a short wait began, not whether the earlier question that followed brought the file sooner. The maintainer's decision, on that reading: keep them. Nothing about them changes, and no further run is made for them.

### Investigations put off

Neither held up acceptance, and neither holds up the cleanup.

- **The route's small cost under an upload cap:** about 2 more failed asks a subscriber a day through viewing endpoints. Its cause isn't established. The old route went on 2026-12-18, so the two can't be run side by side any more: the comparison is [the saved runs](testing/p12-hosting.md) of 2026-12-14 and 15.
- **Why the author's part stops falling between 100 and 250 subscribers.** The copies show that it does; why asking her node last doesn't spread a post's first half hour better isn't traced. A lead from the saved results (2026-12-20): over that step, the announcements dropped as from a node the receiver doesn't count rose from 33% to 70% ([the investigation](testing/p12-hosting.md#announcements-dropped-more-as-the-community-grows)). It isn't established as the cause.

### Settled, for later stages

- **A community's doors (stage 9).** Decided 2026-12-16: a community's public descriptor names several contact endpoints of its administrators' nodes, each with its own allowance of introductions and no authority ([ADR 0047](decisions/0047-community-subscriptions-and-hosting.md#decided-a-popular-door-goes-to-stage-9), [Doc 42, 9.1](42-p12-build-plan.md#stage-9--founding-docs-21-e-22-adr-0052)). Nothing of it is built in stage 4, and it isn't an open question of this stage.
- **Preservation (stage 9b)** isn't committed to reusing the copy-counting code. Its spec decides how keepers are checked, on its own merits.
- **The app (stage 4.7)** was built after stage 4.6's acceptance and the cleanup, against the interfaces that remain, and accepted for the prototype on 2026-12-23 ([Doc 44](44-p12-4-7-app-requirements.md#stage-47-accepted-for-the-prototype-2026-12-23)).

## Where the history is

| For | Read |
| --- | --- |
| Why each rule is as it is, what was tried and what wasn't chosen | [ADR 0047](decisions/0047-community-subscriptions-and-hosting.md), with a [guide](decisions/0047-community-subscriptions-and-hosting.md#how-to-read-this-record) to which of its parts still hold |
| The scarcity variants | [ADR 0051](decisions/0051-scarcity-investigate-copy-release.md) |
| Marks, runs and results, misses included | [The hosting results](testing/p12-hosting.md) |
| The product scope and the technical direction it started from | [Doc 23](23-p12-3-subscriptions-synchronization-and-hosting.md), [Doc 34](34-p12-technical-subscriptions-sync-and-hosting.md) |
| The order of stages | [Doc 42](42-p12-build-plan.md) |
