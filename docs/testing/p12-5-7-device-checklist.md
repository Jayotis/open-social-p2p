# Device checklist: membership in the app (stage 5.7), and what 4.7 left open

**Status:** done on two phones, 2026-12-25 to 28. All 34 steps showed what they say. [The results](#results) are at the end, with [what was corrected on the way](#corrected-on-the-way) and [what was found, and corrected after it](#found-and-corrected-after-the-check). **[A shorter check](#after-the-corrections) of those corrections, with main brought in, was done on 2027-01-01:** five of its six steps showed what they say, and the sixth can't be seen on these nodes. It covers what [Doc 45](../45-p12-5-7-membership-interface.md) had left to be seen on a device, and those of [Doc 44](../44-p12-4-7-app-requirements.md)'s open conditions that could be caused now. The two pull requests of stage 5.7 stay drafts until they've been reviewed.

**Tried on the nodes alone, 2026-12-24.** Four nodes on one computer went through every step but 8 and 18, which are the phone's alone, with a command for each tap. Several causes and waits below were corrected from that. So was stage 5.7 itself: Activity said that a community isn't arriving any more within minutes, and it was to say so after hours. None of that was a check of the app, so every step was still to be done on phones.

**What preparing it changed.** Doc 44 says that a community can't be made to pause for room on a device, because the smallest limit is 1 MB. That's true of the budget. A community's own limit may be 0, on the phone too, and that pauses it. Three of 4.7's open rows follow from there, and so does one of the conditions it had put off.

## What it needs

- **A test build** of `osp` with `--features osp-cli/community-fixtures`, and of the app, both from the head of the app's pull request ([#619](https://github.com/Jayotis/open-social-p2p/pull/619)). On the phones, a copy beside the everyday app.
- **Four temporary nodes:** Kim's, Bob's, Cora's and Lee's. Never an everyday node: a release can't read a test community's records. Tor is off on all four, since it needs the right date. Without Tor a node carries communities only with `enabled = true` under `[endpoints]` in its `config.toml`.
- **One relay they all share, from the first day:** `iroh-relay --dev`, which needs no certificate, so none runs out when the clocks go ahead. Each node is set up with `--relay` and any `--relay-token`: a pairing code names the node's relay only when there's a token. The relay can listen on its own machine alone, with `ssh -R` taking it to the other machines and `adb reverse` to the phones.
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

After each step, compare the phone with `osp community list` on the same node. A round comes every 3 minutes, so "within a round" means that. A notification comes later than its entry in Activity: with the app off the screen, the phone asks its node about every 15 minutes, and less often while it sleeps.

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
| 5 | Kim's app in the background. On Bob's node, before he posts anything: `osp community recognize GARDENERS KIM`. Leave the app closed until the notification comes | "A moderator recognized you as a Writer in Gardeners. Accept?", as a notification and then in Activity. The offer is first on the page, with what a Writer may do and until when it's open |
| 6 | On Bob's node: `osp community note GARDENERS "The beans are up"` | A round or two later the same offer begins "Bob recognized you" |
| 7 | Accept it on the page | "You're a Writer in Gardeners…". Activity: "You accepted being a Writer in Gardeners" |
| 8 | Tap *Unsubscribe*, read the question, and cancel it | It says that leaving is public, and "It also ends your being a Writer: if you rejoin, it's as a Reader." |
| 9 | *Stop being a Writer* | It asks first. Then she's a Reader again |
| 10 | Two rounds after step 9, or Bob's list still has her as offered. On Cora's node: `osp community nominate GARDENERS KIM` | Bob's phone, in Activity, once: "Someone was suggested as a Writer in Gardeners". Tapping it opens *Suggested Writers*: "No name (…)", "A member suggested them" |
| 11 | The same on Lee's node | "More than one member suggested them", never how many. No second entry |
| 12 | Stop Cora's and Lee's nodes. On Kim's: `osp community note GARDENERS "Hello"` | A round or two later Bob's list has her name. Then start the two again. (Bob's node asks one node at a time for a name, and asks again only after an hour. With the two off, it asks Kim's.) |
| 13 | Bob's phone: *Recognize* | It asks first, and says it's public and can't be taken back. Then "Offered: they can accept until …". Kim is told of it. **Leave this offer open for step 21** |

### Room, and nobody to pull it from (from 4.7)

| # | Do | See |
| --- | --- | --- |
| 14 | Kim's phone, Gardeners → Advanced → *Limit this community*: 0 | "Paused", and "Paused: its posts and records need more room than its share. It resumes by itself when there's room.", with what to do for room sooner. Within a round, Activity: "3deb9f5ec6 isn't arriving any more", with the start of this community's own code, and "It needs more room than its share of your community budget." The name went with the records |
| 15 | *No limit*. **Don't tap *Resume*** | Within a round it resumes by itself, and its posts and her membership are back. The node does this once a day for each community, so later steps use *Resume* |
| 16 | On Bob's, Cora's and Lee's nodes: `osp community pause GARDENERS`. On the phone: limit 0, *No limit*, *Resume* | "Not receiving this community. Your node has no node to pull it from. The 1 it tried didn't answer, or isn't serving it.", with *Add a contact* right under it. (More than 1, if her node has met others there by now.) It comes at once: step 29 is where "Catching up" can be seen |
| 17 | On Bob's node: `osp community resume GARDENERS`. On the phone: *Add a contact*, with Bob's code | It's asked at once, and the community is back. The notice goes. Then resume it on Cora's and Lee's nodes, and add their codes too. (Her node sends her leaving to the nodes it knows there, and step 21 needs 3 of them.) |

### The phone and the node lose each other (from 4.7)

| # | Do | See |
| --- | --- | --- |
| 18 | Tap *Pause* on Gardeners, and leave the question open. Stop Kim's node, wait half a minute, and confirm | "Not changed: Your phone can't reach your node right now." With the node back, Gardeners is still active |
| 19 | A *Cancel* that comes too late. Make another test community on Bob's node. Subscribe to it with the code of a node that's off. Then add Bob's on Kim's node, not on the phone: `osp community contact COMMUNITY BOBS_MEDIA_ENDPOINT`. Repeat `osp community check COMMUNITY` there, and tap *Cancel* the moment it says subscribed | "Too late to cancel: a node had just sent this community, so you're subscribed. To leave, use Unsubscribe." The phone reads every 3 seconds, and right after she adds a code herself. So it may take more than one try |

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
| 29 | Stop Bob's node, the only one Kim's has for Birds. Birds: limit 0, *No limit*, *Resume* | "Catching up" for some seconds, then "Nobody answered just now; still trying". Start Bob's node again: the community is back about an hour after *Resume*, as her node asks one that didn't answer again after an hour |

Step 24 takes a community only Lee's node had served her. In Birds her node would go back to Bob's by itself, as one it had worked with, and the warning wouldn't come.

## Later days

| # | When | Do | See |
| --- | --- | --- | --- |
| 30 | A day after step 20 | Nothing | "You're a Reader in Gardeners…" again. Activity doesn't mention it |
| 31 | A day after step 14 or later | Stop the three other nodes for a good 2 hours. Kim's stays on, and isn't restarted: that starts the 2 hours again | On the page within minutes: "Not receiving this community…", with *Add a contact*. After 2 hours, in Activity and as a notification: "Gardeners isn't arriving any more", "Your node has no node to pull it from. You can add a contact." The same for each other community she's subscribed to. It's told once a day at most for each, which is why it needs another day |
| 32 | On 3 days, not necessarily in a row, counted by UTC | Kim's node has to bring Bob's and Cora's nodes something each lacks. Once, before the first day: subscribe Cora's node to Birds, and on hers and Bob's, `osp community contact BIRDS KIMS_MEDIA_ENDPOINT`. Then each day: stop Cora's node, and post a note in Birds on Bob's. Once Kim's node has it, stop Bob's and start Cora's. Once hers has it, post a note there. Once Kim's has that, stop Cora's and start Bob's | Within a day of the third, as Bob's and Cora's nodes each vouch once a day, at an hour of their own: "You're a member of Birds now", in Activity and as a notification, and "You're a Reader in Birds…". On Bob's phone, *Suggested Writers* in Birds: "Their node helped yours". Nothing on the way there says how far along she is. **Expected for about an hour after each day's part:** Birds says "Not receiving this community. Your node has no node to pull it from. The 2 it tried didn't answer, or aren't serving it." Walks, which only Bob's node carries, says so too ("The 1 it tried…"). Her node asked each of them while it was off, and asks one that didn't answer again only after an hour ([why](../45-p12-5-7-membership-interface.md#a-few-minutes-without-a-connection-found-2026-12-24)). The warning goes by itself, with no contact added, and neither Activity nor a notification mentions it. If it's still there an hour and a quarter after the day's part, that's a fault to look into |

Do 31 on the second day, after that day's part of 32. When the others have been off, her node may ask none of them for up to an hour after they're back ([why](../45-p12-5-7-membership-interface.md#a-few-minutes-without-a-connection-found-2026-12-24)). So make Kim a Writer again for step 33 before it.

## With the lab's clock set ahead

These take a month or more. No computer's or phone's clock is changed: `libfaketime` gives each of the four nodes a later date, the same for all four, and leaves their timers alone.

```sh
# Each node, and each osp command to it: 45 days ahead
LD_PRELOAD=./libfaketime.so.1 FAKETIME=+3888000 FAKETIME_DONT_FAKE_MONOTONIC=1 osp daemon
```

The phones keep the right date, so the days they name lie ahead, and have their year. The clocks only go forward. On the nodes alone both steps went as written, 45 and 76 days ahead. By the later date the certificate of the service that nodes publish their addresses with has run out, and they can't renew them there. They still found each other by the addresses published before. So do both steps on a day when the four have also run with the right date.

| # | Do | See |
| --- | --- | --- |
| 33 | With the right date, before step 31: on Bob's node `osp community recognize GARDENERS KIM`, and she accepts. Then all four nodes' clocks to 45 days after the communities were made | "Your membership lapsed on …. It comes back on its own when your node has helped other members again." To a Writer: "You'll be a Writer again when it does." To Bob: "You're still a Founder, and can act as one again when it does." |
| 34 | Kim leaves Walks, and Bob's node, the only other one there, confirms it within a round. Then stop the three other nodes, and she leaves Gardeners. All four nodes' clocks 31 days further | Within a round, Activity, of Walks: "Fewer than 3 nodes confirmed your leaving of Walks", "It did reach the community. There's nothing you need to do." Of Gardeners: "Your leaving of Gardeners couldn't be delivered", "No other node confirmed it in 30 days. It'll go out if you subscribe again." The list of communities she left says the same of each |

## On every screen

- No score, rank, count of vouches, progress bar, or "2 of 3 days".
- Somebody without a name is "A moderator", "Someone" or "No name (…)". Nobody is guessed at.
- With the Front Page switched off, no community shows, and none of these entries shows or counts in the bell.

## What still can't be seen on a device

| Condition | Why | What covers it |
| --- | --- | --- |
| "Out of date: it needs more room to stay up to date" | It comes only when a deletion arrives and finds no room. When the check was made, no screen or command deleted a post in a community. Stage 6.3 has brought that since, and it wasn't tried | `community_budget.rs`, app tests |
| "Keeps only recent membership history" | It needs more than 1 MB of records a community can't do without, with vouches older than 30 days among them: a large community, months old | `community_budget.rs`, app tests |
| "Your earlier leaving isn't settled…" | It needs a membership record she signed on another machine, which this node never got. An identity lives on one node today | The node's tests of the outbox, app tests |
| Restricted | Stage 10. No command makes it | App tests |
| Any of this on an iPhone | The checks are on Android | App tests |

An app from before #605 has no *Cancel* of its own ([Doc 43](../43-p12-community-distribution-as-built.md#how-a-subscription-is-checked)). Seeing that takes building such an app, and isn't on this list.

## Results

**2026-12-25 to 28, on two phones:** Kim's a Pixel 4 XL with Android 16, Bob's a Pixel 3 XL with Android 12. The four nodes ran on three computers, and they and the phones met through one relay of the test's own. Times are from the tap or command to what was seen.

| Steps | As written? | Worth saying |
| --- | --- | --- |
| 1 to 4 | Yes | From "Checking your membership…" to where she stands took 2 min 40 s |
| 5 | Yes | The offer was on her node after 4 minutes. The notification came 6 minutes after that, with the app closed |
| 6 | Yes | Bob's name came 2 min 18 s after his post, on the page left open |
| 7 | Yes | The page said so at once. Activity, which she had come from, went on saying "Accept?" until she pulled it down: [corrected](#corrected-on-the-way) |
| 8 to 13 | Yes | |
| 14 | Yes | "Catching up" stood under "Paused", and the sentence that it resumes by itself was missing: corrected |
| 15 | Yes | The node resumed it in its next round, and everything was back in the one after. Step 13's offer was told a second time: corrected |
| 16 to 19 | Yes | 19 at the first try |
| 20 and 21 | Yes | The third confirmation came after 7 minutes, not an hour, as none of the three had been asked while it was off |
| 22 and 23 | Yes | Both notices went 2 minutes after *Resume* |
| 24 and 25 | Yes | |
| 26 | Yes | Said of Walks too, which only Bob's node carries |
| 27 | Yes | Gone 3 minutes after the code was given, in the node's next round |
| 28 | Yes | In Walks, so that Bees' two hours went on |
| 29 | Yes | "Catching up" for 11 seconds. The community was back by itself an hour after *Resume* |
| The Front Page off, then on | Yes | Off, the bell didn't count an entry of the communities and Activity said "Nothing yet". On again, the entry was there |
| 30 | Yes | A Reader again within a round of the time her page had named. No entry, no notification |
| 31 | Yes | The page said so within 5 minutes. The entries came 2 h 5 min after the three nodes went off, one for each of the five communities, and one notification for all of them 3 minutes later. The nodes stayed off for over 3 hours, not 2, by a mistake in the script that watched. Each entry went by itself when its community arrived again, the last about an hour later |
| 32 | Yes | On the third day by UTC, 3 minutes after the second node's vouch. The notification came 7 minutes after the entry, with the app closed. Bob's *Suggested Writers* has her, with "Their node helped yours" |
| 33 | Yes | 45 days ahead, at once. Both pages had been left open, and changed by themselves. A lapsed founder's page has no *Suggested Writers*. Nothing of a lapse in Activity, as decided |
| 34 | Yes | Walks was confirmed by Bob's node 78 seconds after she left. 76 days ahead, both were given up within a round. Activity and the list say of each what's written, and so did the notification, one for the two, with the app closed. (Android had been holding that check back for 6 minutes, so it was started by command.) |

**The code.** Steps 1 to 25, 28 and the Front Page's were done with this branch at 6a9d8c6, and 26, 27 and the end of 29 with the corrected app on the phones (59ee981). From step 32's first day on, the nodes ran 59ee981 and the phones a0f0474. Since then main has been merged into the branch twice: on 2026-12-26 with [#632](https://github.com/Jayotis/open-social-p2p/pull/632), and on 2027-01-01 with stage 6. No build with either has been on a phone.

### Corrected on the way

Four in the app ([#619](https://github.com/Jayotis/open-social-p2p/pull/619)) and one in the node ([#618](https://github.com/Jayotis/open-social-p2p/pull/618)), each with a test, and each then seen corrected on a phone:

- **Activity kept the old words** after she had dealt with an entry on its page and gone back. It's read again now.
- **A paused community said "Catching up"** under "Paused".
- **In the list, a paused community said "Checking your membership…"**, while its page rightly says that it can't be checked.
- **The page of a community paused for want of room** didn't say that it resumes by itself when there's room.
- **An offer still open was told a second time** after a pause for want of room (the node).

### Found, and corrected after the check

None of these kept a step from showing what it should. On 2026-12-28 the maintainer asked for the first three to be corrected before any merge. They were on 2027-01-01, each with a test that fails without it.

| What was seen | Step | Now |
| --- | --- | --- |
| **Activity left open went stale.** When the app came back from the background with Activity on the screen, the page wasn't read again. Two days later Kim's still listed four communities as not arriving, though all four had been back since that afternoon, and it didn't say that she had become a member. Its notification stayed as well. Pulling the page down put it right | 32 | It's read again. What she sees then is marked read, and Activity's notification goes, no other. If that read fails nothing goes, and it's made once more when her node answers |
| **"You're a member here" to somebody who isn't one now.** The question before she unsubscribes began so also when her membership had lapsed. That leaving is public was right, since she had been a member | 34 | "You've been a member here, so leaving is public". A Writer whose membership lapsed reads "You won't be a Writer again either: if you rejoin, it's as a Reader." |
| **A long lapse read as never.** Kim's membership of Birds rested on two vouches. A node lets go of a vouch 60 days after its date, unless another's proof needs it ([ADR 0048](../decisions/0048-community-standing-and-sponsorship.md)). At 45 days her page said that her membership had lapsed. At 76 it said "You're not a member of Birds yet", though she had been one | 34 | "Your membership lapsed, and your node no longer has the date." ([Doc 45](../45-p12-5-7-membership-interface.md#corrected-after-the-device-check-2027-01-01) says how her node knows, and has a wrong date that was corrected with it) |
| **"Subscribed today" the morning after.** The page counted periods of 24 hours, not dates | 30 | It counts dates. That was corrected on 2026-12-26 already ([#631](https://github.com/Jayotis/open-social-p2p/pull/631)), and the build on the phones was older. This page called it open until 2027-01-01 |

And one that is as designed, but reads oddly: Bob made a community that no other node carries any more. He's told that it "isn't arriving any more", and that he can add a contact. His node has all of it.

## After the corrections

**Done on 2027-01-01,** with [the results](#results-of-the-shorter-check) below. These show the corrections on a build with main in it, and what else the two merges could have touched: where she stands, leaving publicly, Activity's notification, and the warning that her own node can't be reached. The 34 steps aren't repeated, unless one of these goes otherwise. The nodes are those of the check, at the later date of step 34.

| # | Do | See |
| --- | --- | --- |
| 35 | On Bob's node, make a test community with Kim as a member and Bob as its founder. Kim's phone: subscribe to it. Tap *Unsubscribe*, read the question, and cancel it | "You're a Reader in …". The question: "You're a member here, so leaving is public" |
| 36 | Kim's phone: open Activity, and put the app in the background with it open. On Bob's node, recognize her there. Wait for the notification, and bring the app back by its icon, not by the notification | The offer is in the page, without pulling it down. The notification is gone |
| 37 | Put the app in the background again, with Activity open. Stop Kim's node, and wait for "Can't reach your node": two of the phone's checks, so about half an hour. Bring the app back by its icon. Then start her node | "Couldn't load your activity", over what was there, and the warning stays. With the node back, the page is read by itself within a minute, and the warning goes |
| 38 | Birds on Kim's phone, where her membership lapsed more than a month before | "Your membership lapsed, and your node no longer has the date. It comes back on its own when your node has helped other members again." In the list, "Your membership lapsed" |
| 39 | There, *Unsubscribe*, and confirm | "You've been a member here, so leaving is public". Then Birds is under *Communities you left* |
| 40 | The morning after step 35, that community's page | "Subscribed yesterday" |

### Results of the shorter check

On 2027-01-01, on the same two phones and the same four nodes, 76 days ahead of the phones. Both sides were built from this branch at 9d61032, with main of that morning in it.

| # | Seen |
| --- | --- |
| 35 | As it says. Before the node had settled her membership, the question said "You've been a member here", which promises nothing |
| 36 | As it says. The notification came 11 minutes after Bob recognized her |
| 37 | As it says. The warning came 30 minutes after her node was stopped. With the node back, the page was read and the warning went within 28 seconds |
| 38 | As it says, and the same in the list for Quiet, where her membership had lapsed too |
| 39 | As it says. Under *Communities you left*: "No other node has confirmed your leaving yet. Your node goes on sending it." |
| 40 | **Can't be seen here.** The phone counts days by its own calendar, and the nodes' date is 76 days ahead of it. So a community she subscribes to now says "Subscribed today" for that long. Two tests of the app cover the next morning |

Nothing had to be corrected.
