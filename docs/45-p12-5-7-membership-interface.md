# P12 stage 5.7: membership in the app

**Status:** Built on 2026-12-24 in two pull requests, the node's part ([#618](https://github.com/Jayotis/open-social-p2p/pull/618)) and the app's ([#619](https://github.com/Jayotis/open-social-p2p/pull/619)). On the same day the maintainer accepted [how the open points were read](#read-this-way-accepted-2026-12-24) and decided [the question about names](#names-decided-2026-12-24) and [what's said of a small community's leaving](#a-small-communitys-leaving-decided-2026-12-24). It was [checked on two phones](#seen-on-two-phones-2026-12-25-to-28) from 2026-12-25 to 28, and [what that found was corrected](#corrected-after-the-device-check-2027-01-01) by 2027-01-01. The same day the maintainer asked for it to be finished and merged, with [stage 6.6](46-p12-6-6-app-requirements.md), whose screens stand beside these. It carries out [ADR 0048 §5.7](decisions/0048-community-standing-and-sponsorship.md#57-app) and what [Doc 44](44-p12-4-7-app-requirements.md#not-in-47) left for this stage. This document says what was built, how the open points of the design were read, and what the end of stage 5 looks like.

## What it is

Kim's node already works out who is a member of a community, and why (ADR 0048 §5.1–5.5). Stage 5.7 tells her where she stands, in plain words, and gives her the few decisions that are hers:

- to accept an offer to be a Writer, or to stop being one;
- whether her node vouches for others;
- if she's a moderator, to offer a Reader to be a Writer.

It sits behind the Front Page switch in Advanced, with the rest of communities. No rule of standing changes, and nodes send each other nothing new.

## What she reads

**On a community's page,** under *Membership*:

| Kim | Her page says |
| --- | --- |
| A member | "You're a Reader in Gardeners. Your membership renews on its own while your node keeps helping." The same for a Writer, Moderator or Founder |
| Lapsed | "Your membership lapsed on 3 March. It comes back on its own when your node has helped other members again." To a Writer it adds that she'll be one again when it does, and to a Founder that she's still one and can act as one then |
| Lapsed so long ago that her node no longer has the date | "Your membership lapsed, and your node no longer has the date." Then the same as above |
| Left, and a member again soon | "You left on 3 March, and coming back takes at least 24 hours. You'll be a member again from 09:00 tomorrow." |
| Left, with nothing yet to come back on | "You left on 3 March, so you're not a member now. Your membership comes back on its own when your node has helped other members again." |
| Restricted | "Your membership in Gardeners is restricted, so you can't act as a member there now. You're still subscribed." |
| Not known yet | "Checking your membership…" |
| Never a member | "You're not a member of Gardeners yet. Membership comes on its own, when your node has helped other members and they've vouched for you." |

- **"Not a member" is said only when it's known.** Until the community's records and her own are on her node, it says it's checking: a missing voucher looks the same as none.
- **The hour is given only if she'll be a member then,** by what her node holds now.
- **A paused community** has its own words. Her node helps nobody there, so nothing renews or comes back until she resumes it.
- ***How membership works*,** folded, says how it's earned, that a vouch lasts 30 days and nodes renew them by themselves, and what others can see.

**In the list of subscriptions** each has one line of the same, and says when an offer waits for her.

**The vouching switch:** "Vouch for members whose nodes help yours. Your vouches are public; what your node received stays private." Off, it adds that her node's earlier vouches count until they run out.

**An offer to be a Writer** comes first on the page: "Bob recognized you as a Writer in Gardeners. Accept?" Under it: what a Writer may do, that accepting is public, that she can stop at any time, and until when it's open. She refuses by leaving it.

***Stop being a Writer*** asks first, and says that she'll be a Reader, that it's public, and that only a new offer makes her a Writer again.

***Suggested Writers*,** for a moderator or founder: Readers whom members suggested, and Readers whose nodes helped hers, each with why. *Recognize* asks first, and says that it's public and can't be taken back. The list is her own node's and goes to nobody.

**Leaving.** The question before she unsubscribes says when leaving is public. To a member: "You're a member here, so leaving is public". To somebody who has been one and isn't now, as when her membership lapsed: "You've been a member here, so leaving is public". It adds that it also ends her being a Writer, Moderator or Founder, if she is one. A Writer whose membership lapsed isn't one now, so to her it says "You won't be a Writer again either: if you rejoin, it's as a Reader." A community she left stays on the list until 3 other nodes have confirmed her leaving. Her node sends it for 30 days at most, and a small community may not have 3 others. So the list tells a leaving nobody confirmed from one that somebody did:

| Confirmed by | While her node sends it | After 30 days |
| --- | --- | --- |
| No other node | "No other node has confirmed your leaving yet. Your node goes on sending it." | "Your leaving couldn't be delivered: no other node confirmed it in 30 days. It'll go out if you subscribe again." |
| 1 or 2 nodes | "Your leaving has reached the community. Your node goes on sending it until 3 nodes have confirmed it, for 30 days at most." | "Your leaving reached the community, though fewer than 3 nodes confirmed it in 30 days. There's nothing you need to do." |

## What Activity tells her

Each once, in Activity and in the phone's notification, in the same words. Tapping one opens where it's dealt with: the community's page, *Suggested Writers*, or the list of subscriptions.

| Entry | Who is told, and when |
| --- | --- |
| "Bob recognized you as a Writer in Gardeners. Accept?" | Kim, while the offer is open and there's something in it for her. Accepted, it says so |
| "Lee was suggested as a Writer in Gardeners" | Somebody with an office there, once in 30 days for each person suggested. It says when a moderator has recognized them |
| "You're a member of Gardeners now" | Kim, the first time. Not a founding member, and not when a membership comes back. It isn't shown while she isn't a member |
| "Gardeners isn't arriving any more", and why | Kim, when her node has no room for it, or has had no node to pull it from for 2 hours, and she hadn't paused it. Once a day at most, and it goes when it's over. Its page says so at once |
| "Your leaving of Gardeners couldn't be delivered" | Kim, when no other node confirmed it in 30 days |
| "Fewer than 3 nodes confirmed your leaving of Gardeners" | Kim, when 1 or 2 did in 30 days. It adds that it did reach the community |

**The page is read again when she comes back to it,** from a page it opened, or to the app with Activity on the screen. What she sees then is marked read, and Activity's notification goes. That one alone: the warning that her own node can't be reached stays for as long as that's so ([ADR 0006](decisions/0006-desktop-first-always-on-node.md#amendment-2026-12-26-the-owner-is-warned-when-her-node-cant-be-reached)).

Renewing, lapsing, coming back, vouching, hosting and syncing are silent. They show where she looks for them. Someone she has blocked isn't named in Activity, and the community's page still has what they did there. With the Front Page switched off, none of these entries shows or counts in the bell.

## What no screen shows

No score, count, rank or progress: not how many vouch for her, when their vouches run out, how much her node served, or how many suggested someone. Her node's answer has none of it but the last, which the app reads as "a member" or "more than one member". A test goes through every state's words for such a thing, and each new screen is checked for it.

## What the phone gets from the node

What was missing is in the last column. The app and its node are the same project's, so nothing here touches the protocol between nodes. No migration was needed.

| Need | On the node before | Added |
| --- | --- | --- |
| Where she stands | Worked out, and told to no app | With each subscription: her standing, since when (while her node has the date), the hour after a leaving, what she is, the vouching switch, and the open offers |
| The vouching switch | A request | The app's way to it |
| Accept an offer, stop being a Writer, recognize someone | Requests (5.4b) | The app's way to them |
| Whom she might recognize | A request (5.4b) | Their names where the node has them, and until when an offer to them is open |
| What she left | Kept, and told to nobody | With the subscriptions, each that others may not know of yet |
| Activity | Nothing about communities | The five entries. They're given only to an app that asks for them, and counted apart, because an older app can't read a page with a kind it doesn't know |
| Something a newer node says | The whole answer couldn't be read | It's read as unknown, and the app asks her to update |

**What it costs the node.** Each round reads the community's short list of peers and a few rows by their keys, as much in an old community as in a new one ([ADR 0052](decisions/0052-rounds-dont-read-history.md)). Where she stands is read when she looks.

## Three defects found on the way

- **An offer outlived her leaving.** Bob offers Kim to be a Writer, she leaves publicly before answering, and comes back. Her node still showed the offer. Accepting it made her nothing, since leaving ends a recognition for good, and Bob was refused a new offer for 14 days. Now the offer ends when she leaves, and Bob can make another once she's a Reader again.
- **A community's name was shown as its founder wrote it,** with any characters that act on a terminal or turn text around. It's cleaned on the node now, as people's names are.
- **An offer was told a second time after a pause for room.** Kim's node lets go of a community's records when they don't fit its share. It took an offer among them for gone, and with the records back, for a new one. Her phone told her twice. Now the entry waits until the community is back. The device check showed it.

The device check also showed four faults of the app's, corrected in #619 while it went on: [the results](testing/p12-5-7-device-checklist.md#corrected-on-the-way) list them.

## Corrected after the device check, 2027-01-01

The check found four more things, none of which kept a step from showing what it should. The maintainer asked for them to be corrected before any merge, and one had been already. [The results](testing/p12-5-7-device-checklist.md#found-and-corrected-after-the-check) say where each was seen.

- **Activity left open went stale.** It wasn't read again when the app came back with it on the screen. After two days it still listed what was long over. Now it is, as [above](#what-activity-tells-her). Nothing is marked read for a read that failed, or whose answer came after she had left again.
- **The question before leaving called somebody a member who isn't one now.** It tells the two apart since, [as above](#what-she-reads).
- **A long lapse read as never** (#618). Her node lets go of a vouch 60 days after its date, and with the vouches went all that showed she had been a member. It had kept a note of when it last saw her one ([ADR 0048, 5.3c](decisions/0048-community-standing-and-sponsorship.md#decided-while-building)), which is why her leaving stayed public. What she's told goes by that note now.
  - **No date is made up.** The note's own isn't told: a node that was off when the membership ran out noted an earlier one. And a date before the note isn't told any more. Somebody who stayed a member by vouches after their founding membership ended was told that older end, once the vouches had gone.
  - **No rule changed.** Vouches go as before. Standing, offers, and what leaving takes are what they were.
- **"Subscribed today" the morning after** had been corrected on 2026-12-26 ([#631](https://github.com/Jayotis/open-social-p2p/pull/631)). The build on the phones was older.

## For the maintainer

### Names, decided 2026-12-24

A name travels in a person's signed profile, which also names their node. By the rule of 2026-12-10, posting in a community is consent to have one's profile passed on there, and to nobody else. So if Bob moderates Gardeners and has never posted in it, his offer reaches Kim as "A moderator recognized you as a Writer". A Reader who never posted is "No name (8a88e3dd74)" in Bob's list. Nobody is guessed at.

**The maintainer decided:** "Holding public office, including being a Founder, should require consent to distribute the officeholder's profile within that community, explicitly disclosed before accepting office. Recognizing a Writer is covered by that office. Ordinary membership, nomination and vouching confer no such consent." And then: "Confirm that Writer status is not public office. Profile-sharing consent is required while holding office and ends when that office ends, including resignation, removal or expiry, subject to any independent basis for sharing."

- **It's for the governance stages,** which bring the offices one accepts: [ADR 0047's amendment](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-24-holding-a-public-office-is-consent-to-have-ones-profile-passed-on-there).
- **Stage 5.7 keeps its words for somebody without a name.** Nobody has accepted an office yet: a test community's founders are named by whoever makes it, and were told nothing.
- **[Stage 7.2](42-p12-build-plan.md#stage-7--governance-history-and-certification-docs-32-33-adr-0050)'s prerequisite stays open for ordinary members.** Votes need the profile of a member who never posted, and membership isn't consent to pass it on.

### A small community's leaving, decided 2026-12-24

Preparing the device checklist showed it. Kim leaves a community of three people. Bob's and Cora's nodes both confirm it, so everyone there knows. Her node asks for 3 confirmations, and after 30 days it would have told her that her leaving couldn't be delivered.

**The maintainer decided:** "For small-community withdrawals, retain the existing delivery objective. Correct the wording to distinguish incomplete confirmation from failed delivery. Do not change the network rules." Her node does as before, and she reads [the words above](#what-she-reads).

### A few minutes without a connection, found 2026-12-24

**It can leave a small community silent for an hour.** A node that didn't answer isn't asked again for an hour ([ADR 0047, 4.2](decisions/0047-community-subscriptions-and-hosting.md#42-community-peers-and-partners)). Kim's node keeps to that also when it was her own connection that dropped. In a round it tries at most 9 nodes for each community. So where it knows no more than about 9, some minutes offline can leave it nobody to ask for the rest of the hour.

Measured with four nodes. The three others were off for 6 minutes, which is the same to Kim's node as being offline itself. All five of her communities came back an hour after they did. A post Bob wrote in that hour was on Cora's node after 20 seconds, and on Kim's after 39 minutes. Nothing was lost. Until then each community's page says that her node has no node to pull it from. In one case it said something else, on 2026-12-25: a community that had been paused for want of room, whose only other node was asked while it was off. Its page said "Nobody answered just now; still trying" for 20 minutes, in which nobody was asked.

This is a rule of stage 4, not of 5.7, and nothing about it was changed. The maintainer had it recorded on 2026-12-25 for investigation before the public alpha ([Doc 43](43-p12-community-distribution-as-built.md#some-minutes-offline-can-leave-a-small-community-silent-for-an-hour-2026-12-24-for-the-public-alpha)). No correction is authorized yet.

### Read this way, accepted 2026-12-24

The maintainer accepted all six for the prototype.

- **"Activity entries for subscriptions"** (Doc 44) wasn't defined. It was read as the last two entries above: what stops without her doing, and needs her.
- **Suggestions are told to the moderators,** not to the person suggested. §5.7 says only that nominations appear in Activity.
- **Lapsing and coming back** show on the page and the list, not in Activity.
- ***Stop being a Writer*** isn't in §5.7. The node could do it since 5.4b, and an offer that says she can stop needs somewhere to.
- **If her own node loses its connection for hours,** each community she subscribes to gets an entry that it isn't arriving. As first built it did so within minutes: corrected the same day, to 2 hours.
- **A leaving her node gave up on** stays on the list until she subscribes to that community again, whichever of the two it says.

## Not in 5.7

| What | Where it goes |
| --- | --- |
| A node shared by several people: which communities count for whom, and the day a change takes effect | With the shared node itself. A node has one owner today, and several are [deferred](decisions/0048-community-standing-and-sponsorship.md#decided-while-building) with every requirement kept |
| Suggesting somebody from the app | Stage 6.6, where there's somebody to pick: [on a name in a thread](46-p12-6-6-app-requirements.md#what-came-with-stage-57-2027-01-01), since 2027-01-01 |
| Moderators other than founders | Stage 7.4 |
| Why a membership is restricted, and appeals | Stage 10 |
| Who the members are, and who vouched for whom | No screen shows it yet. The records are public |

## Seen on two phones, 2026-12-25 to 28

The app's tests cover each state and message from fixed answers, also at a phone's size with large text. The node's tests cover what it answers and when it tells her. Then all 34 steps of [the checklist](testing/p12-5-7-device-checklist.md) were done on two Android phones, with four temporary nodes, and showed what they say they should ([the results](testing/p12-5-7-device-checklist.md#results)):

- **On the first day:** everything under [what she reads](#what-she-reads) but lapsing, and her offers, suggestions and leaving in Activity.
- **On later days:** a membership that came back after 24 hours, a community that didn't arrive any more, and "You're a member of Birds now" after 3 days of help.
- **With the lab's clock set ahead:** a lapse, and two leavings given up after 30 days.

**Not seen on a device:** a restricted membership (stage 10), and any of it on an iPhone.

**What was checked is the code before [#632](https://github.com/Jayotis/open-social-p2p/pull/632).** Main has been merged in since: with the warning that her own node can't be reached, and on 2027-01-01 with stage 6. The corrections above came after the check as well. [A shorter check](testing/p12-5-7-device-checklist.md#after-the-corrections) of all that was done the same day, on the same phones and nodes: the corrections, where she stands, leaving publicly, Activity's notification, and the warning with Activity open. [Each showed what it should](testing/p12-5-7-device-checklist.md#results-of-the-shorter-check), but for "Subscribed yesterday", which can't be seen on nodes whose date is ahead of the phone's.

## Stage 5's exit

[Doc 42](42-p12-build-plan.md#stage-5--standing-and-sponsorship-docs-24-35-adr-0048) asks for the rows of [Doc 24](24-p12-4-layered-standing-and-sponsorship.md#p124g--abuse-resistance-simulation-and-validation)'s table that don't need elections. Each, with what shows it. The parts are those of [the measured run](testing/p12-standing.md), accepted for the prototype on 2026-12-22; its inconclusive results stay inconclusive.

| Doc 24 | What shows it |
| --- | --- |
| Technical-only work, two established members, a text-only community | `community_work.rs`: three days of records served make a voucher. Part 1: every newcomer to the quiet, text-only community became a member, on three seeds |
| A circle of new identities; one issuer twice | `standing.rs`, `community_walk.rs`. Part 7: none of a circle of 10 was a member by day 120, on three seeds |
| Extra vouchers; an issuer who loses standing | `standing.rs`, `community_walk.rs`: an honest voucher runs to its expiry. Part 8: no standing ended early |
| Renewal, lapse, outage, leaving and rejoining | `community_vouching.rs`, `community_leaving.rs`, `community_rejoining.rs`. Part 8. **Open:** a node back from 30 days away takes no further part ([resilience, finding 1](testing/resilience.md#1-a-node-back-from-30-days-away-takes-no-further-part)) |
| A founder's standing lapsing | `community_standing.rs`: the office stays, and can't be used until the membership is back |
| A sponsored newcomer with the moderators offline | `sponsorship.rs`, `community_sponsorship.rs`: the sponsorship is checked from its own evidence. Placing the thread is stage 6 |
| Spam sponsorship | Part 12, reported. Whether to bound it on arrival is decided before stage 6 enables placements |
| A Writer who stops posting | Nothing about posting is read for Writer. `writer.rs`, `community_standing.rs`: it comes back with the membership. Part 10's lapse and return was inconclusive |
| Nominations, automatic promotion, suggestions | `community_standing.rs`, `community_writer.rs`. Part 10: nominations alone made no Writer. Now in the app |
| Records out of order or missing | `community_walk.rs`, `community_standing.rs`. Part 9: no two nodes with the same evidence differed, on three seeds |
| Fake identities, dishonest members | Measured, not prevented: parts 3, 4, 7 and 12 |
| Quiet communities, scale, churn, privacy | Parts 1, 8 and 11. **Open:** membership in a community of hundreds or more ([outstanding](testing/p12-standing.md#outstanding-recorded-not-passed)) |
| Membership changing during an election | Stage 8 |

## Stage 5's closing review

Every stage ends with a short look for duplicated mechanisms, finished experiments, unneeded settings, dependencies between domains, and production code that only tests use.

**Fixed with this stage:**

- **Two ways to ask for the offers to be a Writer.** They come with the membership now, which left the older request to the command line and the simulator. It's gone. `osp community list` shows each offer with the ID that accepts it, in place of `osp community offers`.
- **The standing event log** of the measured run was in every release, switched off. A release leaves it out now. Tests and the simulator have it as before.

**Kept, and why:**

- **The eight other settings written for the measured run:** whom a dishonest node names, what it serves, and the like. A release has them at their normal values and can't change them. The simulator and the tests still use them, and standing is to be measured again once stage 6 has real posts. Leaving such settings out of releases altogether is one change for every stage's, not for this one alone. Two of stage 4's would go with it: nothing sets `serve_share` or `stranger_places` since the worlds that used them were removed.
- **Requests with no screen yet:** nominating somebody, and sponsoring. Stage 6 brings their screens. (It has: [Doc 46](46-p12-6-6-app-requirements.md#as-built).)

**Dependencies.** Stage 5's own tables are read and written by its own modules, except where records come in and where the budget decides what to keep (`community.rs`, `community_budget.rs`).
