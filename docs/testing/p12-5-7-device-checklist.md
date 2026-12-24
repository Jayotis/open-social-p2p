# Device checklist: membership in the app (stage 5.7), and what 4.7 left open

**Status:** prepared on 2026-12-24, nothing on it checked yet. It covers what [Doc 45](../45-p12-5-7-membership-interface.md#still-to-be-seen-on-a-device) says is still to be seen on a device, and those of [Doc 44](../44-p12-4-7-app-requirements.md)'s open conditions that can be caused now. The two pull requests of stage 5.7 stay drafts until it's done. Each cause below was read from the code, and hasn't been tried.

**What preparing it changed.** Doc 44 says that a community can't be made to pause for room on a device, because the smallest limit is 1 MB. That's true of the budget. A community's own limit may be 0, on the phone too, and that pauses it. Three of 4.7's open rows follow from there, and so does one of the conditions it had put off.

## What it needs

- **A test build** of `osp` with `--features osp-cli/community-fixtures`, and of the app, both from the head of the app's pull request ([#619](https://github.com/Jayotis/open-social-p2p/pull/619)). On the phones, a copy beside the everyday app.
- **Four temporary nodes:** Kim's, Bob's, Cora's and Lee's. Never an everyday node: a release can't read a test community's records.
- **Two phones:** one paired with Kim's node, one with Bob's. The Front Page switched on under You → Advanced details, and notifications allowed.
- **Four communities,** three made on Bob's node and one on Lee's. `osp --json status` shows each node's identity and media endpoint in full. A phone's code for a community is its ID, a space, and the media endpoint of a node that carries it.

```sh
# Gardeners: all four are members, and Bob is its founder
osp community fixture --name Gardeners --member BOB --member KIM --member CORA --member LEE --founder BOB
# Birds: Kim isn't named
osp community fixture --name Birds --member BOB --member CORA --member LEE --founder BOB
# Walks, for step 34: Bob and Kim alone, so her leaving can't be confirmed by 3
osp community fixture --name Walks --member BOB --member KIM
# On Cora's and Lee's nodes:
osp community subscribe GARDENERS --from BOBS_MEDIA_ENDPOINT
# Bees, on Lee's node: Lee alone. Nobody posts in it, so on the first day the nodes that carry it don't introduce themselves
osp community fixture --name Bees --member LEE
# On Bob's node:
osp community subscribe BEES --from LEES_MEDIA_ENDPOINT
```

After each step, compare the phone with `osp community list` on the same node. A round comes every 3 minutes, so "within a round" means that.

## The first day

### Where she stands

| # | Do | See |
| --- | --- | --- |
| 1 | Kim's phone: subscribe to Gardeners with Bob's code | "Checking your membership…" for up to a round. Then "You're a Reader in Gardeners. Your membership renews on its own while your node keeps helping." In the list, "You're a Reader" |
| 2 | Bob's phone: open Gardeners | "You're a Founder in Gardeners…", and *Suggested Writers* |
| 3 | Kim's phone: subscribe to Birds with Bob's code. To Walks too, for step 34 | "You're not a member of Birds yet. Membership comes on its own, when your node has helped other members and they've vouched for you." In Walks she's a Reader |
| 4 | Kim's phone, Gardeners: turn vouching off, then on. Open *How membership works* | Off, it adds "Off: your node's earlier vouches count until they run out." `osp community list` says vouching off, then on |

### An offer to be a Writer

| # | Do | See |
| --- | --- | --- |
| 5 | Kim's app in the background. On Bob's node, before he posts anything: `osp community recognize GARDENERS KIM` | Within a round or two, a notification and the same line in Activity: "A moderator recognized you as a Writer in Gardeners. Accept?" The offer is first on the page, with what a Writer may do and until when it's open |
| 6 | On Bob's node: `osp community note GARDENERS "The beans are up"` | A round or two later the same offer begins "Bob recognized you" |
| 7 | Accept it on the page | "You're a Writer in Gardeners…". Activity: "You accepted being a Writer in Gardeners" |
| 8 | Tap *Unsubscribe*, read the question, and cancel it | It says that leaving is public, and "It also ends your being a Writer: if you rejoin, it's as a Reader." |
| 9 | *Stop being a Writer* | It asks first. Then she's a Reader again |
| 10 | On Cora's node: `osp community nominate GARDENERS KIM` | Bob's phone, once: "Someone was suggested as a Writer in Gardeners". Tapping it opens *Suggested Writers*: "No name (…)", "A member suggested them" |
| 11 | The same on Lee's node | "More than one member suggested them", never how many. No second entry |
| 12 | On Kim's node: `osp community note GARDENERS "Hello"` | A round or two later Bob's list has her name |
| 13 | Bob's phone: *Recognize* | It asks first, and says it's public and can't be taken back. Then "Offered: they can accept until …". Kim is told of it. **Leave this offer open for step 21** |

### Room, and nobody to pull it from (from 4.7)

| # | Do | See |
| --- | --- | --- |
| 14 | Kim's phone, Gardeners → Advanced → *Limit this community*: 0 | "Paused", and "Paused: its posts and records need more room than its share", with what to do. Within a round, Activity: "Gardeners isn't arriving any more", "It needs more room than its share of your community budget." |
| 15 | *No limit*. **Don't tap *Resume*** | Within a round it resumes by itself, and its posts and her membership are back. The node does this once a day for each community, so later steps use *Resume* |
| 16 | On Bob's, Cora's and Lee's nodes: `osp community pause GARDENERS`. On the phone: limit 0, *No limit*, *Resume* | "Not receiving this community. Your node has no node to pull it from. The 3 it tried didn't answer, or aren't serving it.", with *Add a contact* right under it. (Fewer than 3, if her node hadn't met them all.) While it asks: "Catching up", and that her node let go of the records for room |
| 17 | On Bob's node: `osp community resume GARDENERS`. On the phone: *Add a contact*, with Bob's code | It's asked at once, and the community is back. The notice goes. Then resume it on Cora's and Lee's nodes |

### The phone and the node lose each other (from 4.7)

| # | Do | See |
| --- | --- | --- |
| 18 | Tap *Pause* on Gardeners, and leave the question open. Stop Kim's node, wait half a minute, and confirm | "Not changed: Your phone can't reach your node right now." With the node back, Gardeners is still active |
| 19 | A *Cancel* that comes too late. Make another test community on Bob's node. Subscribe to it with the code of a node that's off, then add Bob's code. On Kim's node, repeat `osp community check COMMUNITY` twice a second, and tap *Cancel* the moment it says subscribed | "Too late to cancel: a node had just sent this community, so you're subscribed. To leave, use Unsubscribe." The phone reads every 3 seconds, so it may take more than one try |

### Leaving

| # | Do | See |
| --- | --- | --- |
| 20 | Stop Bob's, Cora's and Lee's nodes. Kim: *Unsubscribe* from Gardeners | The question says it's public. Then, under *Communities you left*: "No other node has confirmed your leaving yet. Your node goes on sending it." |
| 21 | Start the three nodes, and wait about an hour: her node tries again then, one node a round. Once Gardeners is gone from *Communities you left*, subscribe again with Bob's code | From the first confirmation to the third, a few minutes: "Your leaving has reached the community. Your node goes on sending it until 3 nodes have confirmed it, for 30 days at most." Subscribed again: "You left on 24 December, and coming back takes at least 24 hours. You'll be a member again from 14:05 tomorrow." The offer of step 13 is gone, from Activity too |
| 22 | Limit 0 | Beside "Paused": "Your own membership records aren't all back on this node", and that there's nothing to do but wait. (From 4.7: one of the two conditions for membership records.) |
| 23 | *No limit*, *Resume* | Both go, within a round or two |

### Too few nodes (added to 4.7 on 2026-12-23)

| # | Do | See |
| --- | --- | --- |
| 24 | Kim: subscribe to Bees with Lee's code, then unsubscribe. On Lee's node: `osp community pause BEES`. Kim: subscribe again with the same code, and stay on the page | No word of a public leaving, as she isn't a member. The second time it's active at once, as her node kept the founding record. Within two rounds: "Not receiving this community. Your node has no node to pull it from. The 1 it tried didn't answer, or isn't serving it.", and *Add a contact* |
| 25 | *Add a contact*, with Bob's code | The warning goes, within a round |
| 26 | Two hours after step 24 | "Receiving this community from 1 node only. Your node has found no other for 2 hours." |
| 27 | On Cora's node: `osp community subscribe BEES --from BOBS_MEDIA_ENDPOINT`. On the phone, add Cora's code and leave the page open | The notice goes by itself |
| 28 | The contacts, under *Advanced*: remove one, and give it again with the code the question showed | It goes from the list, and comes back |
| 29 | Stop Bob's node, the only one Kim's has for Birds. Birds: limit 0, *No limit*, *Resume* | "Catching up" for some seconds, then "Nobody answered just now; still trying". Start it: the community is back within the hour |

Step 24 takes a community only Lee's node had served her. In Birds her node would go back to Bob's by itself, as one it had worked with, and the warning wouldn't come.

## Later days

| # | When | Do | See |
| --- | --- | --- | --- |
| 30 | A day after step 20 | Nothing | "You're a Reader in Gardeners…" again. Activity doesn't mention it |
| 31 | A day after step 14 or later | Stop the three other nodes, and leave Kim's on | Within minutes, and 3 hours at most, in Activity and as a notification: "Gardeners isn't arriving any more", "Your node has no node to pull it from. You can add a contact." It's told once a day at most, which is why it needs another day |
| 32 | On 3 days, not necessarily in a row, counted by UTC | Kim's node has to bring Bob's and Cora's nodes something each lacks. Once, before the first day: subscribe Cora's node to Birds, and on hers and Bob's, `osp community contact BIRDS KIMS_MEDIA_ENDPOINT`. Then each day: stop Cora's node, and post a note in Birds on Bob's. Once Kim's node has it, stop Bob's and start Cora's. Once hers has it, post a note there. Once Kim's has that, stop Cora's and start Bob's | Within a day of the third, as Bob's and Cora's nodes each vouch once a day, at an hour of their own: "You're a member of Birds now", in Activity and as a notification, and "You're a Reader in Birds…". On Bob's phone, *Suggested Writers* in Birds: "Their node helped yours". Nothing on the way there says how far along she is |

## With the lab's clock set ahead

These take a month or more. All four nodes have to run with their clocks ahead by the same time, on machines used for nothing else. That hasn't been tried: a relay's certificate may have run out on the later date, so the phones and nodes should then share a local network.

| # | Do | See |
| --- | --- | --- |
| 33 | By the nodes' clocks, 45 days after the communities were made | "Your membership lapsed on …. It comes back on its own when your node has helped other members again." To a Writer: "You'll be a Writer again when it does." To Bob: "You're still a Founder, and can act as one again when it does." |
| 34 | Kim leaves Walks, and Bob's node, the only other one there, confirms it. She leaves Gardeners with the three other nodes off. 30 days pass | Activity, of Walks: "Fewer than 3 nodes confirmed your leaving of Walks", "It did reach the community. There's nothing you need to do." Of Gardeners: "Your leaving of Gardeners couldn't be delivered", "No other node confirmed it in 30 days. It'll go out if you subscribe again." The list of communities she left says the same of each |

## On every screen

- No score, rank, count of vouches, progress bar, or "2 of 3 days".
- Somebody without a name is "A moderator", "Someone" or "No name (…)". Nobody is guessed at.
- With the Front Page switched off, no community shows, and none of these entries shows or counts in the bell.

## What still can't be seen on a device

| Condition | Why | What covers it |
| --- | --- | --- |
| "Out of date: it needs more room to stay up to date" | It comes only when a deletion arrives and finds no room. No screen or command deletes a post in a community yet: stage 6.3 brings it | `community_budget.rs`, app tests |
| "Keeps only recent membership history" | It needs more than 1 MB of records a community can't do without, with vouches older than 30 days among them: a large community, months old | `community_budget.rs`, app tests |
| "Your earlier leaving isn't settled…" | It needs a membership record she signed on another machine, which this node never got. An identity lives on one node today | The node's tests of the outbox, app tests |
| Restricted | Stage 10. No command makes it | App tests |
| Any of this on an iPhone | The checks are on Android | App tests |

An app from before #605 has no *Cancel* of its own ([Doc 43](../43-p12-community-distribution-as-built.md#how-a-subscription-is-checked)). Seeing that takes building such an app, and isn't on this list.

## Results

To be filled in: the date, the two phones, the commit, and for each step whether it was as written, with what was seen where it wasn't.
