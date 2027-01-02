# ADR 0047: Community subscriptions and hosting

**Status:** Accepted (2026-12-02). The maintainer took the five leanings in [Choices](#choices-for-the-maintainer) and asked for the changes listed [there](#the-maintainers-review-2026-12-02), made in this version, then accepted it with two details for building. Amended 2026-12-04: leaving recognized membership is public ([4.1](#41-subscriptions)). Amended 2026-12-07: an unsuccessful ask for referrals is retried ([4.2](#42-community-peers-and-partners)), and a file's sources are picked by what the node knows of each copy ([4.4](#44-scarcity-first)). The spec for stage 4 of the [P12 build plan](../42-p12-build-plan.md#stage-4--subscriptions-and-community-hosting-docs-23-34-adr-0047). It carries out [Doc 23](../23-p12-3-subscriptions-synchronization-and-hosting.md)'s parts A, B, D, E and F and decisions 11–18 of [Doc 34](../34-p12-technical-subscriptions-sync-and-hosting.md), on [ADR 0045](0045-community-records-and-sync.md)'s records and sync, [ADR 0023](0023-followers-keep-working-together.md)'s partners and [ADR 0026](0026-help-distribute.md)'s holds. Code follows in parts 4.1–4.7, one PR each. **Amended 2026-12-10, and accepted the same day:** [ordinary distribution in stage 4, preservation later](#amendment-2026-12-10-ordinary-distribution-now-preservation-later). It changes stage 4's aims and scope. The maintainer answered its three choices, an outside review added who can be named as a holder, how Kim reaches the author, the first fill's bounds and the measured run's new marks, and the maintainer accepted it with [these clarifications](#the-maintainers-acceptance-2026-12-10). **Amended again the same day, and accepted:** part E's [hosting notifications](#hosting-notifications), and the corrections of the maintainer's [second review](#the-maintainers-second-review-2026-12-10), with the clarifications listed there. **Amended 2026-12-11, and decided the same day:** [records before copies, the owner first, and a file's own wait](#amendment-2026-12-11-records-before-copies-the-owner-first-and-a-files-own-wait), from part 8's small world and part 1's run. The maintainer answered its four choices [there](#the-maintainers-answers-2026-12-11). **Amended 2026-12-12, as the maintainer decided:** [authors in turn, and a busy source left out](#amendment-2026-12-12-authors-in-turn-and-a-busy-source-left-out), from the trace of part 8's troll at 100 subscribers. **Amended again 2026-12-12, as the maintainer decided:** [a bound on the files the owner opened](#amendment-2026-12-12-a-bound-on-the-files-the-owner-opened), from part 8's measured run. **Amended 2026-12-13, and decided the same day:** [holders announce, inside the community](#amendment-2026-12-13-holders-announce-inside-the-community), from part 1's runs after the bound. The maintainer answered its five choices, with qualifications, [there](#the-maintainers-answers-2026-12-13), and [clarified](#the-maintainers-clarifications-2026-12-13) two points for building. **Amended again 2026-12-13, and decided the same day:** [the author last, and holders found sooner](#amendment-2026-12-13-second-the-author-last-and-holders-found-sooner), from the small worlds of holders announcing. The maintainer answered its five choices and clarified how it's built and judged [there](#the-maintainers-answers-2026-12-13-second). **Amended 2026-12-15, as the maintainer decided:** [the author's first spread removed, peer recovery kept](#amendment-2026-12-15-the-authors-first-spread-removed-peer-recovery-kept), from the comparison at 100 subscribers. **Amended 2026-12-16, and accepted the same day:** [a newcomer's way in](#amendment-2026-12-16-a-newcomers-way-in), from the scaling series at 250 subscribers, with the corrections of the maintainer's review. Entry through popular contacts goes to stage 9's descriptors, the administrators' nodes ([there](#decided-a-popular-door-goes-to-stage-9)). **Amended 2026-12-17, and accepted the same day with five changes:** [holders of the files the owner opened](#amendment-2026-12-17-holders-of-the-files-the-owner-opened), from the questions on the last run at 1,000 subscribers. It merges with the cleanup, in the consolidation sequence. **Amended 2026-12-17, as the maintainer approved:** [a file imported to post is its owner's from the import](#amendment-2026-12-17-a-file-imported-to-post-is-its-owners-from-the-import), a correction of a defect the fault runs showed. **Amended 2026-12-17, as the maintainer approved:** [a subscription the node paused for room resumes once room returns](#amendment-2026-12-17-a-subscription-the-node-paused-for-room-resumes-once-room-returns), a correction of a defect the fault runs showed. **Stage 4.6, the measured run, was accepted by the maintainer on 2026-12-18,** with six named exceptions and a list of what is still owed; every missed, deferred and inconclusive mark stays as written ([the acceptance](../testing/p12-hosting.md#stage-46-accepted-2026-12-18)). The cleanup followed it. **Amended 2026-12-21, approved as a design and not in force:** [peers that work are kept, and an overlooked node gets back in](#amendment-2026-12-21-peers-that-work-are-kept-and-an-overlooked-node-gets-back-in). **Amended 2026-12-22, and accepted the same day:** [a peer that has left, contacts that last, and a way out for a node with nobody to ask](#amendment-2026-12-22-a-peer-that-has-left-contacts-that-last-and-a-way-out-for-a-node-with-nobody-to-ask). It revises the amendment of 2026-12-21 in seven places. Its parts 2 to 5 are built and merged (corrected 2026-12-23: this said proposed and not in force). **Amended 2026-12-23, and accepted:** [a node asked for names may take the asker as a lead, and what the comparison must also count](#amendment-2026-12-23-a-node-asked-for-names-may-take-the-asker-as-a-lead-and-what-the-comparison-must-also-count), the design review made before the amendment of 2026-12-21 is built. The maintainer accepted its five choices the same day, for the measured comparison, and its rule for the prototype on 2026-12-24 ([the acceptance](#the-asker-rule-accepted-for-the-prototype-2026-12-24)). The rule is in force since [#611](https://github.com/Jayotis/open-social-p2p/pull/611). **Amended 2026-12-24, as the maintainer decided:** [holding a public office is consent to have one's profile passed on there](#amendment-2026-12-24-holding-a-public-office-is-consent-to-have-ones-profile-passed-on-there), for the stages that bring offices. **How stage 4 works today, in one place:** [Doc 43](../43-p12-community-distribution-as-built.md). Which parts of this record still hold is listed [next](#how-to-read-this-record).

## How to read this record

Added 2026-12-16. Nothing below this section is rewritten.

This record holds the decision of 2026-12-02 and its amendments, the newest first, each kept as it was written. That keeps the history. It also means a rule can be stated in one part and changed in three later ones, so this record is a poor place to learn how stage 4 works today.

- **How stage 4 works today** is in [Doc 43](../43-p12-community-distribution-as-built.md): one description, checked against the code, corrected when the code changes.
- **What was decided, when and why** stays here. A change to stage 4's rules is still an amendment here first.
- **What the runs showed** stays in [the hosting results](../testing/p12-hosting.md).
- **What the cleanup after stage 4.6 removed** was decided in [Doc 43](../43-p12-community-distribution-as-built.md#consolidation-decisions) (the maintainer, 2026-12-16 and 2026-12-18) and is described [there](../43-p12-community-distribution-as-built.md#removed). Nothing went before stage 4.6 was accepted, and each part removed is marked below.

The table says what holds today of each part. *In force* means the code on main does it. No part is left in the code and switched off: what only a test setting reached went with the cleanup.

| Part | What it decided | Today |
| --- | --- | --- |
| [2026-12-26: the founding record a check brought counts as served](#amendment-2026-12-26-the-founding-record-a-check-brought-counts-as-served) | A new subscriber's node introduces itself and asks for names in its first round, also where nothing is published yet. No limit changes | In force since [#630](https://github.com/Jayotis/open-social-p2p/pull/630) |
| [2026-12-24: holding a public office is consent to have one's profile passed on there](#amendment-2026-12-24-holding-a-public-office-is-consent-to-have-ones-profile-passed-on-there) | A Founder's or Moderator's profile may be passed on in their community for as long as they hold the office, as an author's is. They're told so before they accept it. Being a Writer isn't an office | Decided. **Not built:** stages 7.4, 8.6 and 9.4 bring the offices one accepts |
| [2026-12-23: a node asked for names may take the asker as a lead, and what the comparison must also count](#amendment-2026-12-23-a-node-asked-for-names-may-take-the-asker-as-a-lead-and-what-the-comparison-must-also-count) | A node short of leads takes a node that asks it for names as an ordinary lead, counted in the 8 strangers a day, with no answer changed. Five points settled for building the amendment of 2026-12-21. Three more things its comparison counts: nodes with nobody to pull from, posts received, posts heard | **Accepted.** The rule for the prototype on 2026-12-24, after its small world ([the acceptance](#the-asker-rule-accepted-for-the-prototype-2026-12-24)), and in force since [#611](https://github.com/Jayotis/open-social-p2p/pull/611). The five points and the three counts on 2026-12-23, for the comparison. How posts received are counted was [revised on 2026-12-25](#posts-received-counted-on-the-regular-authors-posts-2026-12-25), on the results of the first variant |
| [2026-12-22: a peer that has left, contacts that last, and a way out for a node with nobody to ask](#amendment-2026-12-22-a-peer-that-has-left-contacts-that-last-and-a-way-out-for-a-node-with-nobody-to-ask) | Seven corrections to the amendment of 2026-12-21. A peer that answers without the founding record is left alone and dropped after three more checks. A subscriber back from a pause keeps its peers and introduces itself for a day. A subscription is checked through several contacts. The owner's contacts last, and a node short of leads tries them and its partners of before. The owner is told when nothing can be done | **Accepted 2026-12-22,** with its starting values as proposed. Part 2 is built ([#603](https://github.com/Jayotis/open-social-p2p/pull/603)), part 3 with its contact scheduler ([at the node](#part-3-built-at-the-node-2026-12-22), [in the app](#part-3-built-in-the-app-2026-12-22)), and parts 4 and 5 ([at the node](#parts-4-and-5-built-at-the-node-2026-12-23), [in the app](#parts-4-and-5-built-in-the-app-2026-12-23)), accepted for the prototype on 2026-12-23 ([the acceptance](#parts-4-and-5-accepted-for-the-prototype-2026-12-23)). Nothing else |
| [2026-12-21: peers that work are kept, and an overlooked node gets back in](#amendment-2026-12-21-peers-that-work-are-kept-and-an-overlooked-node-gets-back-in) | Kept and open places in the list of peers. Reliability, usefulness and quality kept apart. Introductions sent again, with growing waits, by a node few others count | **Approved as a design 2026-12-21, not in force.** Both parts are built as drafts, not merged. It takes effect only if its measured comparison supports it, and its numbers are starting values until then. Of that comparison, variant A, today's rules, [ran on 2026-12-24 and 25](../testing/p12-hosting.md#todays-rules-at-250-for-eight-days-variant-a-2026-12-25). Variant D, both parts, [ran on 2026-12-25 and 26](../testing/p12-hosting.md#kept-peers-and-a-way-back-in-at-250-for-eight-days-variant-d-2026-12-26) and met every mark. **On 2027-01-02 the maintainer authorized both parts together,** without running B and C, [on conditions](#both-parts-together-the-maintainers-decision-2027-01-02) |
| [2026-12-18: a file is picked only when its fetch would have a source](#amendment-2026-12-18-a-file-is-picked-only-when-its-fetch-would-have-a-source) | What picks a round's files judges a new post's sources as its fetch does: only peers known to hold it and its authors' nodes count. No new wait | In force since the cleanup of 2026-12-18 |
| [2026-12-17: holders of the files the owner opened](#amendment-2026-12-17-holders-of-the-files-the-owner-opened) | Before a file the owner opened goes to its authors' nodes, a few established peers are asked whether they hold it, from the viewing endpoint for opened files | In force since the cleanup of 2026-12-18, with the five changes the maintainer asked for |
| [2026-12-17: a file imported to post](#amendment-2026-12-17-a-file-imported-to-post-is-its-owners-from-the-import) | A file its owner imports to post is hers from the import. One never posted is let go after a day. | In force |
| [2026-12-17: a pause for room ends when room returns](#amendment-2026-12-17-a-subscription-the-node-paused-for-room-resumes-once-room-returns) | The node resumes a subscription it paused for room once its share has a quarter more room than it needed, at most once a day each. Never the owner's pause. | In force |
| [2026-12-16: a newcomer's way in](#amendment-2026-12-16-a-newcomers-way-in) | Introductions and the owner's contacts are tried first, with 8 tries a day kept for them. Retries count by the UTC day. Popular doors go to stage 9. | In force |
| [2026-12-15: the author's first spread removed, peer recovery kept](#amendment-2026-12-15-the-authors-first-spread-removed-peer-recovery-kept) | The first spread's code is taken out. Recovery's first question comes at once. The author's help stays an experiment. | In force |
| [2026-12-13, second](#amendment-2026-12-13-second-the-author-last-and-holders-found-sooner), parts 1 and 2 | Announcements from unknown senders are dropped. The authors' nodes are asked last. | In force |
| The same, parts 3 and 6 | Simulated worlds without routine outages, and with finite upload | In force, for testing |
| The same, [part 4](#part-4-recovery-sooner-a-variant-peer-recovery) | Peer recovery | In force since 2026-12-15. The setting that turned it off, kept as a control, was removed on 2026-12-18 |
| The same, [part 5](#part-5-the-authors-help-a-variant-part-e-as-an-experiment) | The author's help | Removed 2026-12-17: the retention criterion set beforehand wasn't met ([Doc 43](../43-p12-community-distribution-as-built.md#removed)) |
| The same, [the route](#as-built-the-route-community-files-are-fetched-by-2026-12-14) (2026-12-14) | Community files are fetched from viewing endpoints | In force. Its small cost under an upload cap is unexplained. The old route, kept as a control, was removed on 2026-12-18 |
| [2026-12-13: holders announce](#amendment-2026-12-13-holders-announce-inside-the-community) | Holders tell their peers once. Recovery questions and notes. The limits on announcements. | In force, but for the three rows below. The setting that turned announcing off, kept as a control, was removed on 2026-12-18 ([Doc 43](../43-p12-community-distribution-as-built.md#removed)) |
| The same, item 6 | An unknown sender's announcement counts as an introduction | Superseded the same day: dropped (second amendment, part 1) |
| The same, item 4, [as built](#as-built-the-authors-first-spread-2026-12-13) | The author's first spread | Removed 2026-12-15 |
| The same, item 5, [as built](#as-built-a-holders-own-first-spread-a-variant-2026-12-13) | A holder's own first spread | Removed 2026-12-18, with the per-file limit |
| [The decision on the first spread](#the-maintainers-decision-on-the-first-spread-2026-12-13) (2026-12-13) | No limit of 3 copies an hour on real nodes until measurements justify one | In force: nodes have no per-file limit. The setting for tests was removed on 2026-12-18 ([Doc 43](../43-p12-community-distribution-as-built.md#removed)) |
| [2026-12-12: a bound on the files the owner opened](#amendment-2026-12-12-a-bound-on-the-files-the-owner-opened) | Opened files take at most half the room for media | In force |
| [2026-12-12: authors in turn, and a busy source left out](#amendment-2026-12-12-authors-in-turn-and-a-busy-source-left-out) | New posts' authors take turns. A file whose source was left out as busy waits for that source. | In force |
| [2026-12-11: records before copies, the owner first, and a file's own wait](#amendment-2026-12-11-records-before-copies-the-owner-first-and-a-files-own-wait) | The order of room. Only the owner opening a copy protects it. Copies go as checked bytes arrive. A file's own wait. Short waits. | In force. Short waits began only with upload capped, at 250 and 1,000 subscribers, and stay (the maintainer, 2026-12-18; [the counts](../testing/p12-hosting.md#short-waits-in-the-last-runs-2026-12-18)) |
| [2026-12-10: ordinary distribution now, preservation later](#amendment-2026-12-10-ordinary-distribution-now-preservation-later) | Stage 4's aims and scope: ordinary distribution. Copy counting moves to the preservation stage. | In force as the frame, but for the rows below |
| The same, item 2 | The author's node sends at most a set number of copies of one file an hour | Superseded 2026-12-13: no per-file limit |
| The same, item 4 | Sources in order: confirmed, claimed, a few peers at random, then the author's node | Changed 2026-12-13: announced sources come after claimed ones, and a new post's file is asked of no peer at random |
| The same, item 7 | A copy used since the wanted file was posted isn't let go for it | Changed 2026-12-11: only the owner opening it protects it |
| The same, [hosting notifications](#hosting-notifications) | Subscribers tell the author's node what they hold, and a busy author's node names holders | Removed 2026-12-17, with the author's help ([Doc 43](../43-p12-community-distribution-as-built.md#removed)) |
| The same, [the preservation stage](#the-preservation-stage) | What stage 9b is to decide | Not built. It isn't committed to bringing copy counting back |
| [4.1 Subscriptions](#41-subscriptions) | States, declarations, leaving | In force, as amended 2026-12-04 |
| [4.2 Community peers and partners](#42-community-peers-and-partners) | Potential and reachable peers, partners, referrals, introductions, busy peers | In force, as amended 2026-12-07, 2026-12-16 and 2026-12-26 |
| [4.3 Community holds](#43-community-holds) | Holds, and what's served | In force |
| [4.4 Scarcity first](#44-scarcity-first) | Every subscriber counts copies, fetches the scarcest first and checks before letting go | Superseded for stage 4 on 2026-12-10. The code is off. Picking sources by what's known of each copy, and bad data's penalty, stay |
| [4.5 One budget](#45-one-budget) | One budget, level shares, records within it, the disk floor | In force, as amended 2026-12-11, 2026-12-12 and 2026-12-17. Letting go "the scarcest last" is superseded: the least recently used go first |
| [4.6 The measured run](#46-the-measured-run) | The run and its marks | Marks amended 2026-12-10. Not yet accepted |
| [4.7 The app](#47-the-app) | The subscribe sheet, subscriptions and the budget in the app | Built on 2026-12-19, accepted for the prototype on 2026-12-23 ([the acceptance](../44-p12-4-7-app-requirements.md#stage-47-accepted-for-the-prototype-2026-12-23)). Its wording on releases and "files under the target" is superseded. Its requirements are [Doc 44](../44-p12-4-7-app-requirements.md)'s, accepted 2026-12-16 |

## Amendment (2027-01-01): a profile goes with a reply only if its author said so

**Decided by the maintainer on 2027-01-01,** in the review of [Doc 46](../46-p12-6-6-app-requirements.md): "explicit consent to distribute a profile, with disclosure of what the profile contains. Reacting alone must not silently authorize distribution." It extends the rule of 2026-12-10 ([reaching the author](#amendment-2026-12-10-ordinary-distribution-now-preservation-later), item 5), by which only people with a post in a community have their profile passed on there. That rule stays: posting is consent, and the app says what goes along before someone's first post in a community. [Built](#as-built-2027-01-01) for replies and reactions on the same day.

**What a profile holds,** and what the app names before it asks: the name and picture, the text and links its owner put on it, the home nodes it names, and how those are reached (ADRs 0024 and 0032).

**The yes is in what the person signs.** A reply or a reaction carries `profile: true` if its author agreed for that community ([ADR 0049, 6.2](0049-community-threads-and-replies.md#62-replies)). One without it means no. So every node reads the same answer from a record it holds. A node that has someone's profile for another reason, as their follower does, never takes that as leave to pass it on here.

| What a node holds of someone in the community | May it pass their profile on there? |
| --- | --- |
| A live post | Yes, as before |
| No live post. Their newest reply says yes, and one that says yes is live | Yes |
| No live post, and their newest reply doesn't say yes | No |
| Nothing live | No |

- **Live** is held, and not taken back by its author.
- **The newest** is the one with the latest signed date, and of two with the same date one that doesn't say yes. It counts when its author has taken it back, too: taking back a no isn't a yes. And it counts when the node let it go for room while it still holds an older yes (corrected on 2027-01-01, before any of it was merged: at first only live replies counted, so somebody who turned it off, reacted, and took the reaction back was passed on again).
- **Asking, answering and checking** are as in item 5: from the community's media endpoint with its binding, 16 people to a question, kept apart from followed people's profiles and out of every list and search. Authors of posts come first in a question, since files are reached through their profiles.
- **A node keeps at most 500 repliers' profiles for a community** (provisional): members' first, then those a member's node vouched for, then newcomers', and in each group those who wrote last. Free identities can each have a profile, and none of them may push out an author's or a member's.
- **The profile goes when its last reason does.**

**Taking it back.** The owner can change the answer at any time. Their node then gives the profile to nobody there on account of a reply, and what they write from then on doesn't carry the yes. It gives it only while their answer there is yes: an owner who left and came back hasn't given one, though their old replies came back with them. Another node stops passing it on, and drops its copy, once it holds something they wrote since, or nothing of theirs that said yes.

#### As built (2027-01-01)

`db/community_writing.rs` has the rule, `community_authors.rs` the questions and answers. Three things were settled on the way:

- **The peer that's asked is the one that handed over the reply, or the post.** Before, it was one picked at random, and after an ask in vain the next was an hour away. On the first lab community, of four nodes, all three readers' nodes asked somebody who didn't have Kim's profile, and nobody asked hers. The one that handed something over asked the node it had it from in its turn, back to the writer's own, so it has the profile as a rule. It costs no more questions than before. Which peer it was is kept in memory: after a restart it's one at random again. Of several people due at once the first decides, in the order they're asked about: authors, then members, then the rest. Going by who handed over the most would let a node that brings new identities every round be asked every time.
- **A reply is dated after its author's last one there,** so that what they said last is the newest. It could be older: an answer to a reply dated nine minutes ahead is dated ahead with it.
- **A profile of more than 16 KB isn't kept** (provisional). One with all its parts takes a few thousand bytes. An object may be 128 KB, and 500 free identities could fill 64 MB for each community.
- **The owner's "no" counts on their own node at once,** whatever their last reply still says.
- **Another node stops passing the profile on, and showing the name, with the reply** that no longer says yes. Its copy goes in the next round.
- **A name is shown only in the community that gave it.** Somebody who posted in Night Sky and only reacts in Gardeners is their ID in Gardeners, also to a node that has their profile from Night Sky. Whoever follows or found them knows the name anyway and sees it. The app's question says so: "People who know you already, as those who follow you, see your name either way."

**Corrected on 2027-01-01: a post is one that stands.** Since stage 6.1 the rule of 2026-12-10 was carried out too widely. A node took everything in the `content` part of a community's records for a post of whoever signed it. That part has receipts, by which a member's node says that it saw somebody else's post and which it signs by itself, and it has sponsorships. So the profile of a member who had never posted could be passed on there. It also went on being passed on after its owner took the last post out. Now only a post counts that is placed there and still kept beside its placement ([ADR 0049, 6.3](0049-community-threads-and-replies.md#63-deletion-withdrawal-and-closing)). A profile that came any other way goes in the next round. No release has communities, so nobody's profile went anywhere by it. A test of stage 6.6's lists found it: Kim, who had only answered, had her name on Jimmy's node.

**Corrected on 2027-01-01, with [Doc 46's](../46-p12-6-6-app-requirements.md#step-4-links-and-looking-first-2027-01-01) step 4: the question doesn't tell what the owner opened.** It names the asking node, by its public ID's signature on the binding. A look at an older thread, or for a reply a link names, goes from an endpoint nobody can tie to that node ([ADR 0049, 6.4](0049-community-threads-and-replies.md#64-reading)). As first built, the peer that had just given an unknown endpoint Jimmy's old reply was asked within a round who Jimmy is, and so it learned whose look it was. Two rules keep them apart now:

- **The peers a look asked aren't asked about the authors of what it brought,** for a day, or until something of theirs comes by itself. It's kept in memory. After a restart a peer is picked at random, and it may be one of those.
- **Nobody is asked about somebody whose only yes on the node is older than what the node keeps by itself.** Every peer knows since when a node keeps replies, because it's part of the question for its list. So each of them could tell that the owner had opened that thread. Such people show by the start of their ID, unless the owner knows them otherwise.

No release has communities, so nothing was told by it. A fresh reading of step 4 found it.

**Limits.** A node that gets neither keeps what it has, and no rule reaches a copy somebody made. Nodes that hold different replies of one person can answer differently for a while. In `profiles`, the question and its answer are as they were: an older node gives the profiles of people with posts, and nobody else's.

## Amendment (2026-12-26): the founding record a check brought counts as served

**Authorized by the maintainer on 2026-12-26,** after the wait it ends was seen on real nodes. [Doc 43](../43-p12-community-distribution-as-built.md#a-first-post-could-wait-a-day-where-nothing-was-published-yet-2026-12-25-corrected-2026-12-26) has the case, and what is left of it for stage 6.1.

### What was wrong (first post)

A node introduces itself to a peer, and asks it for names, after a pull from it that brought a checked record. A new subscription starts with a check, which asks for the founding record alone ([2026-12-22](#part-2-a-peer-that-no-longer-carries-the-community)). A check isn't a pull.

So where nothing else is published, no pull brings a record until the founding record is asked for again, a day later. Until then no node knows of the new subscriber's. Nobody pulls from a node they don't know, so what its owner posts reaches nobody.

Seen on 2026-12-26: Kim's node subscribed to Walks through Bob's, where nothing was published, and nothing was for a day. Bob's node first knew of hers after 24 hours and 2 minutes.

### The rule (first post)

**The first pull from a peer after a check in which it served the founding record counts as served,** if the peer answers it to its end. It counts even when it brings nothing new. What follows is what follows any served pull.

- **"First" means that the node has never asked that peer for names.** That is already noted beside the peer in the database, so a restart in between changes nothing. An ask always follows, so it holds once at most. A peer that left the list and came back counts as never asked only once the last ask of it is a day old.
- **It covers one more case:** a peer that was busy when its first ask was due. That ask is still to be made, and is made after the next pull the peer answers, whatever the pull brings.
- **Nothing is added:** no message, number, setting or column.

### The limits stay as they are

| Limit | With this amendment |
| --- | --- |
| Who introduces itself | A node with fewer than 4 usable peers, or in the day after a pause. No other |
| How often, to one peer | At most 7 times a UTC day, an hour apart, and not for 24 hours to a peer that took it. Only this first pull is new: any further introduction follows a pull that brought a record, as before |
| How many a node takes | 8 strangers a community a UTC day, askers included, in 32 places |
| Asks for names | One a peer a day and 6 retries, 64 retries a node. A node names nobody to one it hasn't pulled from |
| From which endpoint | Both go from the community media endpoint, the one that names the node, as always. Checks and pulls go from viewing endpoints. Nothing goes from the media endpoint during a check |
| A contact that didn't serve the founding record | It is told nothing. It sees requests for that record alone, from viewing endpoints |

**What a peer learns, and when.** Alice's node learns that Kim's carries Walks. It learns that from the same message, in the same round, as in any community where something is published. In a silent one it learns it up to a day sooner than before. So Kim no longer has a day in which she can subscribe to a silent community and leave it again unnoticed. She never had that anywhere else.

### What it doesn't solve (first post)

- **The ninth subscriber through one node in a day.** Alice's node takes 8 and puts off the rest, and it names nobody to those. In `community_first_day` twelve subscribe through her node at the same time, and all post. With a round an hour, she has the first eight's posts after 1 to 8 hours, and the other four's after 33 to 36. Without this amendment it took 25 to 32 hours and 57 to 60. That limit is the same at any node many subscribe through, and [goes to stage 9](#decided-a-popular-door-goes-to-stage-9).
- **A file can come later than its post.** A post's file comes from its author's node at first, which her profile names. A node that lacks the profile asks one peer, at random, and asks again an hour later at the earliest. A new subscriber's node can't have the profile, and is a peer sooner now. So in a new community's first hours that question can miss, as it can wherever newcomers have introduced themselves. The post itself isn't held up.

### Tests (first post)

| Test | What it shows |
| --- | --- |
| `community_first_post` | Kim and Bob subscribe through Alice's node, and Kim posts first. After one round of each node, Alice's and Bob's have the post. Also when Kim's node restarts between the check and its first round. Both fail without the amendment |
| `community_first_post_limits` | What Kim's node sends, seen by a peer that puts her off and names nobody: during the check nothing from the media endpoint; in the first round one introduction and one ask, the same as in a community with a post in it; in 9 rounds an hour apart no second introduction, and 6 repeated asks |
| `community_first_day` | Twelve subscribers: 8 taken that UTC day, no more, and the rest the next |
| `a_peer_is_never_asked_until_its_first_ask` | When a pull counts as the first, and that an ask always follows |

Four earlier tests changed, none of them in what it demands:

- **`community_asker_lead`** needs a node to which nobody has introduced itself. Vera subscribed through that node, and now introduces herself to it. She subscribes through one of the five instead, and is given that node once hers has its 4 peers. The [description of 2026-12-23](#tests-at-a-node-askers) has her first way in.
- **`community_short_waits` and `community_file_wait`** need Alice's profile on Bob's node. With newcomers known sooner, his question for it can go to one of them. It did in 16 of 38 runs of the two, and those 16 were the ones that failed. Alice now posts a note before the newcomers subscribe, so he has it.
- **`community_leads_quiet`** said that three nodes in a silent community take until the second day to know each other. They now take 4 rounds, and the test asks for it by the seventh.

## Amendment (2026-12-24): holding a public office is consent to have one's profile passed on there

**Decided by the maintainer on 2026-12-24,** from the question [stage 5.7](../45-p12-5-7-membership-interface.md#names-decided-2026-12-24) raised. It adds to the rule of 2026-12-10 ([reaching the author](#amendment-2026-12-10-ordinary-distribution-now-preservation-later), item 5 of stage 4's ordinary distribution). It's for the governance stages to build. No code changes now.

**The question.** A name travels in a person's signed profile, and the profile also names their node. Posting in a community is consent to have it passed on to that community's participating nodes, and to nobody else. Suppose Bob moderates Gardeners and never posted there. He offers Kim to be a Writer, and all her node can say is "A moderator recognized you as a Writer in Gardeners".

**The decision,** in the maintainer's words: "Holding public office, including being a Founder, should require consent to distribute the officeholder's profile within that community, explicitly disclosed before accepting office. Recognizing a Writer is covered by that office. Ordinary membership, nomination and vouching confer no such consent."

| What somebody does in a community | May their profile be passed on there? |
| --- | --- |
| Posts | Yes, since 2026-12-10 |
| Holds a public office: Founder or Moderator | Yes, for as long as they hold it. The office requires it, and they're told before they accept |
| Recognizes somebody as a Writer | Yes, by the office that lets them. Nothing more is asked |
| Is a Writer, is a member, nominates somebody, vouches | No |

- **To whom hasn't changed:** the community's participating nodes, and nobody else. `discoverable` still governs directories and listings alone.
- **Told before accepting.** Whatever asks Bob to accept an office says first that his profile, which names his node, will be passed on to the community's nodes, and that the office requires it. He can then accept or decline. That holds for every way into an office: a promotion to Moderator ([ADR 0050, 7.4](0050-governance-revisions-and-certification.md#74-first-use-promoting-a-moderator)), a founder's election (stage 8.6) and the founding itself (stage 9.4).

**Completed the same day,** again in the maintainer's words: "Confirm that Writer status is not public office. Profile-sharing consent is required while holding office and ends when that office ends, including resignation, removal or expiry, subject to any independent basis for sharing."

- **Being a Writer isn't an office.** These records use the word for Founders and Moderators, and a Writer is recognized by one. So a Writer who never posted is as any other member here.
- **It can't be kept back while holding the office,** since the office requires it.
- **It ends when the office does,** whichever way: Bob resigns, he's removed, or his office expires. Leaving the community ends it too, as that ends any office ([ADR 0048, "Rejoining"](0048-community-standing-and-sponsorship.md#53-derived-standing)). A lapse of his membership doesn't: he keeps the office meanwhile ("Office while lapsed", in the same section).
- **Another reason to pass it on stands by itself.** If Bob has posted in Gardeners, his profile goes on being passed on there as any author's is.

**Until then.** Nobody has accepted an office yet. A test community's founders are named by whoever makes it, and were told nothing. So stage 5.7 keeps its words for somebody without a name: "A moderator", and "No name" with the start of their key.

**For those stages' specs, and not decided here:**

- How a node knows that somebody holds an office and accepted it on these terms. The acceptance that a certified revision binds would show both.
- How it learns that the office has ended, and what it does with the copy it has. An author's profile goes once no post of theirs is live in the community, and the same would do here.

**What it doesn't settle.** Stage 7.2's votes go to the nodes of ordinary members too, and some of them never posted. How their nodes are found [stays open](../42-p12-build-plan.md#stage-7--governance-history-and-certification-docs-32-33-adr-0050).

## Amendment (2026-12-23): a node asked for names may take the asker as a lead, and what the comparison must also count

**Status: accepted by the maintainer.** Its five choices on 2026-12-23, for the measured comparison. Its rule for the prototype on 2026-12-24, after the small world it had to pass ([the acceptance](#the-asker-rule-accepted-for-the-prototype-2026-12-24)). The rule is in force since [#611](https://github.com/Jayotis/open-social-p2p/pull/611), and [Doc 43](../43-p12-community-distribution-as-built.md#a-node-short-of-leads) describes it as built. The amendment of 2026-12-21 isn't in force: its comparison comes first. It is the design review the maintainer asked for before [the amendment of 2026-12-21](#amendment-2026-12-21-peers-that-work-are-kept-and-an-overlooked-node-gets-back-in) is built. It does three things:

- **It answers the question the maintainer put:** can a request for names, from a community media endpoint, give a node with nobody to pull from a bounded lead? Yes, by [one rule](#the-rule-an-asker-as-a-lead) that changes no message and reads nothing from a viewing endpoint. It closes [the isolated contact that receives no posts](../43-p12-community-distribution-as-built.md#an-isolated-contact-receives-no-posts-2026-12-23-for-the-peer-retention-work).
- **It reads the amendment of 2026-12-21, with corrections A to G, against the code as it stands** ([below](#the-amendment-of-2026-12-21-read-against-todays-code)). That amendment's rules stay as approved. Five points are settled for building it.
- **It adds three things the comparison must count** ([below](#what-the-comparison-must-also-count)): the nodes with nobody to pull from, the posts each node receives, and whether a node's own post is heard.

Every number here is a starting value. #590 and #602 are untouched. What was asked of the maintainer is listed [further down](#choices-for-the-maintainer-2026-12-23), with the answer.

**The rule is built** in [#611](https://github.com/Jayotis/open-social-p2p/pull/611), with [its node tests](#tests-at-a-node-askers). They show an isolated contact receiving a post within the hour in which another node first lists it, and receiving nothing in 72 hours without the rule. Both parts of the amendment of 2026-12-21 are built as drafts, [#613](https://github.com/Jayotis/open-social-p2p/pull/613) and [#614](https://github.com/Jayotis/open-social-p2p/pull/614), and neither merges before the comparison.

### Why (askers)

**Two nodes can be cut off in opposite ways.**

| | Who pulls from it | Whom it pulls from | What reaches it | Its answer |
| --- | --- | --- | --- | --- |
| **An overlooked node** | Nobody, or almost | Its own peers, up to 64 | Every post. Its own aren't heard, and it does no work | The amendment of 2026-12-21, part 2: it introduces itself again |
| **An isolated contact** | Many: 18 in the small world | Nobody | Nothing | None yet. This amendment |

Iris's node holds a community and knows no other node. Vera subscribes through it, finds others by another way, and names Iris's to them. In [the small world of 2026-12-23](../testing/p12-hosting.md#contacts-and-anchors-the-small-world-before-and-after-2026-12-23), 18 nodes ended up pulling from Iris's node, and it held none of the 69 posts written meanwhile. The same came of Igor's and Ida's.

**Each of those 18 tells Iris's node who it is, about once a day, and Iris's node makes nothing of it.** After a pull that brought a record, a node asks the peer for names: other nodes that carry the community. This is §4.2's request for referrals. It goes from its community media endpoint, because the answer depends on who asks. Iris's node answers with an empty list, since the asker isn't on its own list, and notes nothing.

The amendment of 2026-12-21 doesn't reach this case. Its way back in is for a node that has peers and that few count. Iris's has no peer to introduce itself to, and the 18 each have their peers, so none of them introduces itself to it.

### What the code does today (askers)

Read on main at c154748.

| Fact | Where |
| --- | --- |
| A request for names, `peers`, is sent from the community media endpoint, on the connection an introduction is sent on. If both are due, the introduction goes first | `ask_referrals_of` |
| It is sent only to a reachable peer: the first time right after the pull that made it one, then after a pull that brought a record, once a day once it has named someone. At most 7 unanswered asks of one peer a UTC day, an hour apart, and 64 repeats on the node | `take_referral_turn` |
| A node sends an introduction only while it has fewer than 4 usable peers, or for a day after a pause. A node that has its peers asks for names and doesn't introduce itself | `introduction_due` |
| The node asked reads which endpoint asked. It names up to 8 peers if the asker is a reachable peer of its own, and nobody otherwise. Nothing about the asker is kept either way | `answer_community_unmeasured`, `referrals_for` |
| An introduction, `introduce`, from an endpoint that isn't on the list makes it a lead, if the subscription is active, it isn't shut out, fewer than 8 came that UTC day and one of the 32 places for leads is free | `add_introduction`, `take_potential` |
| Pulls, tries of leads and file transfers come from viewing endpoints: keys made for the purpose, which nobody can tie to a node. A viewing endpoint accepts no connection | `connect_viewing`, `viewing_endpoint` |
| A node's media endpoint takes 32 connections from strangers at once, and the community protocol a set number of requests at once. Past either, the answer is busy | `strangers.rs`, `CommunityProtocol::accept` |
| A node is short of leads with no usable peer and no lead waiting for its first try, or with 1 to 3 usable peers for 2 hours and no such lead. This is kept in the database, and can be read at any moment | `short_now` |
| A lead that serves the founding record becomes a reachable peer. The same pull then brings every record the node lacks, and the node introduces itself and asks for names on one connection | `pull_community_once` |

### The rule: an asker as a lead

**1. When.** Bob's node asks Iris's node for names in a community. Iris's node takes Bob's as a lead if all of these hold:

- its subscription is active;
- it is short of leads at that moment, as [part 4 of 2026-12-22](#part-4-leads-that-dont-come-from-peers) defines it. So it has fewer than 4 usable peers, and no lead still waits for its first try;
- Bob's node isn't on its list, as a peer or as a lead;
- Bob's node isn't shut out: its tries didn't run out in the last 30 days, and it didn't answer that day without the founding record;
- fewer than 8 strangers were taken in that UTC day, for that community. An introduction and an asker count alike, in the one count that exists;
- one of the 32 places for leads is free. An asker takes nobody's place.

**2. What it is then.** A lead like one a referral brought, and nothing more:
- it gets 3 tries a day apart, out of the node's 256 a day, and is shut out for 30 days if none is answered;
- it isn't tried ahead of other leads, and the 8 tries a day kept for introductions and the owner's contacts aren't for it;
- a try is a pull of the founding record from a viewing endpoint, as every try is. Only if Bob's node serves that record, and it passes the checks, is it a peer.

**3. The answer doesn't change.** Bob's node gets the empty list it gets today. It isn't told that it was taken, and no message, field or answer is added.

**4. One at a time, and only while needed.** Once an asker waits for its try, the node isn't short of leads, so the next asker isn't taken. That follows from the definition and needs no rule of its own. With 4 usable peers the node takes none.

**5. Nothing is kept about an asker that isn't taken:** no row, no count and no time. An asker that is taken has the row any lead has.

**What follows, by the rules that exist.** Each step is in the code today, and [a node test](#tests-at-a-node-askers) shows them together:

1. Bob's node lists Iris's, and asks it for names in the same minute. Iris's node, with no peer, is short at once and takes Bob's as a lead.
2. In its next round, 3 minutes later on a built node, it tries Bob's. Bob's serves the founding record, and the same pull brings every post Bob's node holds.
3. Having fewer than 4 peers, it introduces itself to Bob's node, which answers "known", and asks it for names. Iris's node is on Bob's list, so Bob's names up to 8.
4. Those are tried as any leads. With 4 usable peers Iris's node stops introducing itself and takes no more askers.

So one asker is enough, and it is the first one. In the test Iris's node took 1 asker in every run, and had 4 peers three rounds later. In a community of up to 65 subscribers, where lists aren't full, each node that lists Iris's asks it about once a day. In a larger one, see [the reading below](#the-amendment-of-2026-12-21-read-against-todays-code), point 2.

### What an asker gets, and what it doesn't

| | |
| --- | --- |
| **Trust** | None. Nothing Bob's node says is believed. It must serve a founding record that passes the checks, as any lead must |
| **A place** | None. A lead holds no place among the peers. One that serves gets the place any new peer gets, and under the amendment of 2026-12-21 that is an open place, for a day |
| **Priority** | None. It isn't tried first, displaces nobody, and is named to nobody until it is a peer |
| **Credit** | None. The try asks for a record the node holds. Asking for names and being asked credit nothing, as today. Once Bob's node is a peer, a record it serves that Iris's node lacked is credited as any peer's work, by [ADR 0048](0048-community-standing-and-sponsorship.md#51-community-work)'s rule as written |
| **Standing** | None, either way. The rule doesn't read whether Bob is a member, and being taken says nothing of him |

### Viewing endpoints stay as they are

The rule of 2026-12-22 stays whole: **a node keeps, counts and acts on nothing about who pulls from it.**

- **A request for names isn't a pull.** It is one of the few things a node sends under its community media endpoint, the endpoint that says whose node it is, because the node asked has to know who asks. An introduction is another. The rule reads that endpoint, at the moment of the request, and nothing else.
- **Nothing is read from a viewing endpoint.** Pulls, tries, questions about files and transfers come from viewing endpoints, and none of them makes a lead. A node pulled from a thousand times by nodes that never ask it for names has the list it had.
- **Nothing ties a pull to an asker.** Bob's node pulls from a viewing endpoint and asks from its media endpoint a moment later. A node could guess from the timing today. This rule doesn't look at it, doesn't need it, and keeps nothing that would help.
- **What Bob's node may notice.** A pull of the founding record from a viewing endpoint, which could be anyone's. Later perhaps an introduction from Iris's node, which tells him that it has fewer than 4 peers. Any node with fewer than 4 peers tells that to each new peer today.
- **No place, address, relay or region** is read or kept, and nothing about a person.

### The limits, one by one

| Limit that exists | With the rule |
| --- | --- |
| 32 connections from strangers at once, and the community protocol's requests at once | Unchanged. The request is one that arrives today, answered as today |
| 8 strangers taken in a community a UTC day | Unchanged: askers are counted in it |
| 32 leads a community, 1,024 on the node | Unchanged. A full table turns an asker away |
| 3 tries a lead, a day apart, and 256 tries a day on the node | Unchanged. An asker's tries come out of the 256, as any lead's do |
| 30 days shut out after 3 unanswered tries | Unchanged |
| An asker's own asks: 7 of a peer a UTC day, an hour apart, 64 repeats on the node | Unchanged. Nobody is made to ask more, and the rule sends nothing |
| Introductions sent: under 4 usable peers, an hour apart, 7 to a peer a day | Unchanged |
| 64 peers a community, 4,096 on the node | Unchanged |

**What is added to the traffic:** for a node that is short of leads, the tries of the askers it takes, each a pull of the founding record, and what any node does with a new peer. It takes no more strangers a day than the 8 it could take already. For a node that has its peers: nothing.

### Harm and attacker effort (askers)

| What Mallory tries | Effort | What she gets | Against today |
| --- | --- | --- | --- |
| **Ask an isolated node for names from her own nodes, to become its peers** | One endpoint each, serving the real founding record | Her nodes are that node's peers. With 4 of them it isn't short and takes no other asker. It sees the community through her: posts delayed or withheld, nothing false | The same as she gets today by introducing herself, at any node, short or not. The node was receiving nothing. The check against a closed group, for the alpha, is what would catch it |
| **Ask from endpoints that never answer, to use up the day's 8** | 8 new keys a day, which cost nothing | That node takes no honest asker that day, and spends up to 24 of its 256 tries a day on hers, 3 each | For that node it is today again: no way in but its owner's. It lasts as long as she keeps it up |
| **Ask, to learn whether a node is short** | One endpoint | If her node serves, an introduction from that node may follow: it has fewer than 4 peers | She learns the same today by introducing herself |
| **Ask as Bob's node, to have Bob's tried** | Bob's endpoint key | Nothing without it. The connection proves the key | – |
| **Ask a node that has its peers** | Any | Nothing. Her ask is answered as today, and nothing is kept | – |
| **List subscribers** | – | Nothing new. No answer changes | – |

**What others learn:** nothing new. A node that is short tries one more node, from a viewing endpoint.

### Not chosen (askers)

- **Every node introduces itself once to each new peer.** It would reach Iris's node too. But it is a message from every node for every new peer, about 120 a node a day at 250 subscribers today, against the 8 a receiver takes. The rule here sends nothing, and acts only at the node that has the need.
- **A list of recent askers, to draw one from.** It would keep who asked, on every node, for something the next ask gives anyway.
- **Naming peers to an asker that isn't on the list.** It would tell strangers who a node's peers are.
- **Taking a lead from a pull, or from a question about a file.** Those come from viewing endpoints. See [above](#viewing-endpoints-stay-as-they-are).
- **Taking askers at a node that has its peers.** It has no need, and it would make asking a second way to be let in.
- **A count of its own for askers,** beside the 8 introductions. Two counts let in more strangers a day than the 8 that are let in now, and add a number.
- **Only for a node with no usable peer at all.** A pair that know only each other, as Ida's node and Quinn's did before parts 4 and 5, have one peer each and would stay as they are. Offered to the maintainer as the narrower choice.

### The amendment of 2026-12-21, read against today's code

Parts 2 to 5 of 2026-12-22 have merged since it was approved, so the code it will be built on has changed. Its rules, its numbers, the requirement for slower nodes, the four variants and the marks stay as approved. Five points are settled here for building it. The first two are findings. The other three are choices of mine that its text left open, and the maintainer may change them.

**1. Two things are now called "short".** Since 2026-12-23, *short of leads* means a node with too few nodes to pull from. Items 7 and 8 of 2026-12-21 call a node "short" when too few nodes count it. In the code, the tests and the records, the second is called **overlooked** from here on. The two are counted apart, and no rule is changed by the name.

**2. In a community with full lists, an isolated contact is asked for names once by each node, not daily.** Under part 1 a new peer holds an open place for a day. Iris's node sends nothing new, so it never earns a kept place, and makes room when someone waits. Each node that takes it asks it for names once, right after the try. That one ask is enough for the rule above, since a node with no peer is short at once. Under today's rules a full list at 250 lets it go within hours, and the same holds. So the rule doesn't depend on which variant is chosen.

**3. "Tries nobody new while no open place is free" has two exceptions,** both from rules accepted since:
- **A contact the owner adds is always tried,** in the next round. If it serves and no open place is free, the peer that has held an open place longest makes room, within its day if need be. The owner reaches a node she chose whatever her node made of it (§4.2).
- **A recheck of a peer that isn't carrying the community** isn't a try of someone new, and goes on as part 2 says.

An anchor needs no exception. A node takes one only with fewer than 4 usable peers, and a peer that stopped answering frees its open place at once.

**4. Correction G goes with part 2.** In the variants with reintroduction, C and D, a resume has every peer taken as not counting the node, and the bounded tries of item 8 replace the day and the count of 4 that are built today. In A and B, today's rule for a subscriber back from a pause stays as it is.

**5. An asker counts as an introduction in item 9 too.** Of the 8 strangers a day, the last 4 are for nodes that had no place on the list in the last 7 days, however they came.

**Checked, and nothing to change:**
- Correction A's "a peer not carrying holds no kept place" fits what is built: a full list lets such a peer go first.
- Correction B reads the owner's contacts from the list that part 4 keeps.
- Item 6 counts "asked her for referrals" as a sign that a peer counts the node. That is said of a peer on the list. An asker that isn't on it has no state, and the rule above is all that is made of it.
- The owner's notice reads usable peers, and nothing here changes what it says or when.
- A community of up to 65 subscribers is untouched by part 1, as approved. The rule above applies at any size, to a node that is short.

### Tests at a node (askers)

Built with the code in [#611](https://github.com/Jayotis/open-social-p2p/pull/611), on the rule alone and on the simulated network with real nodes and the test clock. Rounds are an hour apart in them, where a built node's are 3 minutes.

**An isolated contact receives posts** (`community_asker_lead`). Five nodes carry Gardeners and know each other. Iris's node has nobody: the node she subscribed through has left, and she is told "Not receiving this community". Vera subscribes through Iris's node and is given four of the five as contacts. The same world is run without the rule. Run 12 times, every run gave these results:

| | With the rule | Without it |
| --- | --- | --- |
| Nodes pulling from Iris's node at the end | 3 to 5. This side ends once Iris's node has its peers | 6 |
| Askers it took | 1 | – |
| Introductions that reached it | None | None |
| A note written while it was cut off | Held in the hour in which one of the five first listed it | Not held, 72 hours on |
| Its peers | 4 after 3 hours, 5 or 6 at the end | None |
| A note put in Iris's node | Held by the five and Vera's 1 to 4 hours on | – |
| Askers taken by the five, who have their peers | None | None |

**A pair,** in the same test. Ida's node and Iris's know only each other, and each owner is told the community comes from 1 node. With the rule Iris's node, short for more than 2 hours, takes the first asker. Ida's then gets its names from Iris's, by the request for names it sends as any node does. Both hold the note, and both have 4 peers within 4 hours. Without the rule they have each other and no note, 72 hours on.

**Only a request for names makes a lead** (`community_asker_endpoints`). An endpoint that the test runs asks a node that is short of leads.
- What a pull sends, 100 times over: records, the founding record, whether a file is held. Each is answered, nobody is listed, and every table is as it was.
- One request for names: the endpoint is a lead. Its answer is the empty list, the same bytes as the answer to an endpoint that isn't taken.
- Mallory's nine endpoints, which never answer a try. While the first lead waits, none is taken. Then one is taken after each try: 8 strangers that day, and two turned away. The node made 8 tries for it, and none served.
- The next day an asker is taken again.

**Quiet communities** (`community_asker_quiet`). 3, 4 and 10 nodes that all list each other, with nothing published for 14 days. They answered 84, 168 and 813 requests for names, and no asker was taken or turned away. With 3 or 4 nodes every node is short of leads for good, and it still takes nobody: every asker is on its list. The rule's one effect is a lead, so these nodes send what they sent before.

**On the rule alone** (`db::community_leads`):
- A node with no usable peer takes an asker. One with 1 to 3 takes one after 2 hours, and not before.
- A node with 4 usable peers takes none of 1,000 askers over 30 days, and no table changes.
- One at a time: while a lead waits for its first try, no asker is taken, and none is looked at.
- Introductions and askers are counted together: 8 a UTC day. A ninth is turned away by either way, and one is taken the next day.
- Not taken: an asker shut out after its 3 tries, for 30 days; one that answered that day without the founding record; anyone when the 32 places are full; anyone while the subscription is paused, or without one.
- No priority: an asker isn't among the leads tried first.
- Nothing credited: no partner is noted, no day of work, and the asker is on no list of anchors.

**Also run with the rule on:** 34 node tests that were there before, on peers, leads, pauses and newcomers, and the node's 598 unit tests. All pass. The whole suite runs in #611's CI.

### What the comparison must also count

[The comparison of 2026-12-21](#validation) judges who is included by the lists a node is on. Iris's node was on 18 and received nothing. So three things are added to what its harness records and to its marks, for every variant. They are fixed here, before anything is built or run.

**Added to the harness:** each node's usable peers at each day's end, read as [the small world](../testing/p12-hosting.md#contacts-and-anchors-the-small-world-before-and-after-2026-12-23) read them; for each post, when each node came to hold its record; and the 50 notes below.

**A third addition to the world: 50 notes.** In the world as approved only the authors publish, so whether an overlooked node is heard can't be seen. Added:
- each of the 25 late joiners publishes one note, text only, 48 hours after it joins;
- 25 of the subscribers of day 0, drawn by the seed and the same in every variant, each publish one note at hour 144. None is an author. Those on slow lines are reported apart.

A note has no file, so it adds nothing to the upload that the other marks measure. The harness lets these nodes post as stage 5.6's worlds let their newcomers post, which gives them no standing.

| | Mark at 250 | Today |
| --- | --- | --- |
| **Nobody to pull from** | Day's ends at which a subscriber has no usable peer, summed over the nodes and the days after each node's first: no more than in A. None is the aim, and is reported as it reads | Not counted in the saved runs |
| **Posts received** (judged on the regular authors' posts [since 2026-12-25](#posts-received-counted-on-the-regular-authors-posts-2026-12-25)) | Subscribers that hold under 95% of the posts published while they were subscribed, those of the last 6 hours apart: no more than in A. None is the aim, reported as it reads | Not counted for each node |
| **Posts heard** | At least 45 of the 50 notes are held by 95% of the subscribers within 6 hours. The 25 of each kind are also reported apart | Not measured |

- **Why two of them are judged against A.** No saved run counted them, so a fixed number would be a guess. A variant must not make them worse, and the aim is stated so that a shortfall shows.
- **Why the third is a fixed number.** It is the same question as the mark for who is included, at most 10% on 5 lists or fewer, asked of what was delivered: 45 of 50 is 90%.
- **For the 50 slow nodes,** the requirement gains nothing new. Their posts received and their days without a usable peer are reported apart.
- **Reported beside them:** askers taken, by how many usable peers the node had; and each node that ended a day with nobody to pull from, with the lists it was on.

**The rule above isn't one of the four variants.** At 250, with every node joining through a member's node, an isolated contact may not arise at all, and a fifth variant would double the runs. It is shown where the case exists:

| | What | Size | Held to |
| --- | --- | --- | --- |
| **1** | [The node tests](#tests-at-a-node-askers), built | CI only | Every line of them |
| **2** | **The small world of 2026-12-23 again, before and after:** the same 30 nodes, 10 days and seed, on main and on the rule. Each of Iris's, Igor's and Ida's nodes publishes one note on day 8 | 2 runs of about 5 minutes, on the maintainer's authorization | Each of the three has a usable peer within 24 hours of first being on another node's list, holds at least 90% of the posts written after that, and its note is held by every member's node within 6 hours. No node with 4 usable peers took an asker. No node took more than 8 strangers a community a day. Every case of 2026-12-23 ends as it did |

**In the comparison at 250 the rule is off in all four variants,** so that parts 1 and 2 are judged as they were approved. Its counts of nodes with nobody to pull from say whether the case arises there.

#### Posts received, counted on the regular authors' posts (2026-12-25)

**The maintainer's decision, on [variant A's results](../testing/p12-hosting.md#todays-rules-at-250-for-eight-days-variant-a-2026-12-25) and before another variant ran.** As written, the count couldn't tell the variants apart. It takes in the 50 notes, and 22 of A's weren't heard. They are about 7% of the posts due to a subscriber, so all 250 fell under 95%, and any variant would do as well.

**From now on "posts received" is judged on the regular authors' posts only.** The notes keep [their own mark](#what-the-comparison-must-also-count).

- **What counts:** the subscribers that hold under 95% of the regular authors' posts published while they were subscribed, their own and those of the last 6 hours apart.
- **The regular authors** are Alice, the four other authors, and Tom, who posts once. Their posts are all but the 50 notes: 289 in A.
- **The mark is the same:** no more than in A. In A it's none of the 250, so it's now none for the others too.
- **One definition for every variant.** Only which posts are counted has changed.
- **The count as first written stays,** and is reported beside it for every variant: 250 of 250 in A.
- **No node behaves differently for it.** Both counts are worked out from the posts and holders each run saves. The simulator, its build and its settings stay A's, and its own report still gives the count as first written.

**Also reported of every variant,** beside the marks and with none of its own: at each day's end, the share of the subscribers whose post could reach 95% of the network, [read from the lists as in A](../testing/p12-hosting.md#who-is-heard). What came of the 50 notes themselves is still reported apart.

**Variant D alone was authorized with it,** with A's build, world, seed, settings and guards, and both parts on. B and C aren't authorized, and D's results go to the maintainer first.

**D ended on 2026-12-26** ([results](../testing/p12-hosting.md#kept-peers-and-a-way-back-in-at-250-for-eight-days-variant-d-2026-12-26)). It met all 15 marks and the requirement for slower nodes. By [the order fixed beforehand](#how-its-read) that qualifies it and doesn't choose it: B, the simpler, hasn't run. No other run is authorized (the maintainer, 2026-12-26).

### Order of work (2026-12-23)

| | What | Merges |
| --- | --- | --- |
| **1** | This design review, as a PR of its own | On the maintainer's review. **Accepted on 2026-12-24** |
| **2** | **The asker as a lead,** with its node tests, in a PR of its own, behind a setting for tests so one binary runs both sides. **Built on 2026-12-23,** in [#611](https://github.com/Jayotis/open-social-p2p/pull/611) | Not before the small world has run again, as parts 4 and 5 did. **It ran on 2026-12-24,** and the maintainer [accepted the rule](#the-asker-rule-accepted-for-the-prototype-2026-12-24). It changes nothing for a node that has its peers |
| **3** | **Part 1 of 2026-12-21,** kept and open places, with corrections A and C and its node tests. **Part 2,** an overlooked node, with corrections B, E, F and G and its node tests. A PR each, each behind a setting. **Built on 2026-12-23,** as drafts [#613](https://github.com/Jayotis/open-social-p2p/pull/613) and [#614](https://github.com/Jayotis/open-social-p2p/pull/614) | Not before the comparison |
| **4** | The harness's additions: those of 2026-12-21 and the three above. **Built on 2026-12-23:** [#615](https://github.com/Jayotis/open-social-p2p/pull/615) for the comparison, [#616](https://github.com/Jayotis/open-social-p2p/pull/616) for the small world | Never |
| **5** | The small world again, and the comparison, each on the maintainer's separate authorization. **The small world ran on 2026-12-24.** Of the comparison, variant A alone was authorized (2026-12-24). **It ended on 2026-12-25** ([results](../testing/p12-hosting.md#todays-rules-at-250-for-eight-days-variant-a-2026-12-25)), and variant D alone was authorized that day. **It ended on 2026-12-26** ([results](../testing/p12-hosting.md#kept-peers-and-a-way-back-in-at-250-for-eight-days-variant-d-2026-12-26)). No other is authorized | – |

### Choices for the maintainer (2026-12-23)

**Accepted the same day, all five as proposed,** for the measured comparison.

| | Proposed | The other way |
| --- | --- | --- |
| **1** | The rule applies to a node that is short of leads: no usable peer, or 1 to 3 for 2 hours | Only with no usable peer. A pair that know only each other then stays as it is |
| **2** | Askers are counted in the 8 strangers a day, with introductions | A count of their own. More let in, and one more number |
| **3** | The rule is accepted as parts 4 and 5 were: node tests, then the small world again, apart from the comparison at 250 | Held until the comparison, as a fifth variant: 2 more runs at 250 |
| **4** | The three marks above, and the 50 notes as a third addition to the comparison's world | The marks without the notes. Then "posts heard" isn't measured, and the lists stand in for it |
| **5** | The three choices of mine in [the reading](#the-amendment-of-2026-12-21-read-against-todays-code): the owner's contact is always tried, correction G goes with part 2, and an asker counts in item 9 | – |

### The asker rule accepted for the prototype (2026-12-24)

The maintainer accepted the harness's four readings and authorized the small world again: one run with the rule off and one with it on, both at once, from one build ([#616](https://github.com/Jayotis/open-social-p2p/pull/616)). On its results the maintainer accepted the rule for the prototype on 2026-12-24. The node's code in [#611](https://github.com/Jayotis/open-social-p2p/pull/611) is the code that ran. The results are [with the others](../testing/p12-hosting.md#the-asker-rule-the-small-world-off-and-on-2026-12-24).

**Against [what was asked beforehand](#what-the-comparison-must-also-count):**

| Asked for | Rule off | Rule on |
| --- | --- | --- |
| Each of Iris's, Igor's and Ida's nodes has a usable peer within 24 hours of first being on another node's list | None of the three ever had one | After 3.2 hours, 3 minutes and 3 minutes |
| Each holds at least 90% of the posts written after that | 0 of 69, 0 of 36 and 0 of 36 | 69 of 69, 36 of 36 and 36 of 36 |
| Its note is held by every member's node within 6 hours | 14 of 14, each | 14 of 14, each |
| No node with 4 usable peers took an asker | None was taken | None. 4 were taken, by nodes with 0, 0, 0 and 1 |
| No node took more than 8 strangers a community a day | At most 5 | At most 5 |
| Every case of 2026-12-23 ends as it did | 14 of 14 | 14 of 14 |

**What the acceptance covers:** the rule as [written above](#the-rule-an-asker-as-a-lead), on at every node, for the prototype.

**What it doesn't:**
- **The amendment of 2026-12-21.** Its parts stay drafts until the comparison. Of that, the maintainer authorized variant A alone on 2026-12-24: today's rules, with seed 7, 250 subscribers and 8 days. The rule is off in it, as [said above](#what-the-comparison-must-also-count). It ended on 2026-12-25 ([results](../testing/p12-hosting.md#todays-rules-at-250-for-eight-days-variant-a-2026-12-25)).
- **A larger community.** The small world has 30 nodes, and one seed was run once a side. Nothing is measured where lists are full.

**What the rule leaves:**
- **Two nodes that know only each other,** where nobody else asks either for names. They stay a pair, and their owners are told, as before.
- **The wait until somebody asks.** Iris's node had its first peer after 3.2 hours, because until then only Vera's listed it, and Vera's had no pull that brought something and so asked for no names.

**Kept:** both runs, and the harness, on the branch `asker-small-world`. No other measured run and no other change to the node is authorized by this.

## Amendment (2026-12-22): a peer that has left, contacts that last, and a way out for a node with nobody to ask

**Status: accepted by the maintainer on 2026-12-22, with its starting values as proposed** ([the acceptance](#accepted-2026-12-22)). Part 2 is built and in force ([#603](https://github.com/Jayotis/open-social-p2p/pull/603)). Part 3 is built, with item 9: [at the node](#part-3-built-at-the-node-2026-12-22) and [in the app](#part-3-built-in-the-app-2026-12-22). Parts 4 and 5 are built: [at the node](#parts-4-and-5-built-at-the-node-2026-12-23), with [the maintainer's decisions on the first build](#the-maintainers-decisions-on-the-first-build-2026-12-23), and [in the app](#parts-4-and-5-built-in-the-app-2026-12-23), with [the maintainer's correction](#the-maintainers-correction-what-removing-a-contact-leaves-2026-12-23) to what removing a contact leaves. They were [accepted for the prototype](#parts-4-and-5-accepted-for-the-prototype-2026-12-23) on 2026-12-23, after the small world that had to run first, and merged in [#609](https://github.com/Jayotis/open-social-p2p/pull/609). Nothing else of it is built, and the rest follows [the order of work](#order-of-work-2026-12-22). The decisions made on the way are recorded [below](#the-maintainers-decisions-2026-12-22). It does three things:

- **It revises [the amendment of 2026-12-21](#amendment-2026-12-21-peers-that-work-are-kept-and-an-overlooked-node-gets-back-in) in seven places** ([part 1](#part-1-corrections-to-the-amendment-of-2026-12-21): corrections A to E, as the maintainer approved, F, added while writing, and G, added with part 2's item 8). That amendment's text stays below as it was approved. Where the two differ, this one holds.
- **It adds a state for a peer that answers but no longer carries the community** ([part 2](#part-2-a-peer-that-no-longer-carries-the-community)).
- **It gives a node leads that don't come from its peers** ([parts 3 to 5](#part-3-subscribing-through-several-contacts)), for the defect recorded on 2026-12-22 as [a node held to an isolated contact](../43-p12-community-distribution-as-built.md#a-node-held-to-an-isolated-contact-a-peer-discovery-defect-2026-12-22).

Every number here is a starting value. The code stays in PRs that aren't merged until measured results support it, with the exception the maintainer allowed for part 2 ([order of work](#order-of-work-2026-12-22)). What a node does today is [4.2](#42-community-peers-and-partners) with parts 2 to 5.

It comes from a review of peer discovery made on the code as it stands and on results already saved. Nothing was built or run for it. How a new post's files leave their author's node is a different question with a different cause. It has a second amendment of the same day, proposed in a PR of its own.

**Revised the same day, after a review of the draft:** what a founding record credits, how the owner gives several contacts and what a contact's refusal does, the time a check of several contacts may take, and what the owner's notices say. The changes are listed [at the end](#revised-after-review-2026-12-22).

**Added the same day, from building part 2:** [a subscriber back from a pause](#8-a-subscriber-back-from-a-pause) (part 2, item 8). As first built, part 2 left a member who resumed a subscription unheard for hours or days, and for good after a pause of about 8 days. Item 8 corrects that, and with it a defect that is on main today: a pause wears out the paused node's own list of peers. What it adds for the maintainer to confirm is listed [with the decisions](#added-with-item-8-2026-12-22).

### Why (2026-12-22)

**1. A member who leaves is asked, and named to others, for 14 more days.** Kim's node keeps Bob as a peer for 14 days after his last checked record. If Bob unsubscribes, his node still answers: it says, in effect, "nothing for you". Kim's node doesn't count that as unanswered, so it picks him as often as any peer, and names him when others ask for referrals. This was [noted on 2026-12-20](../testing/p12-standing.md#batch-1-results-2026-12-20) and left for the backlog. Counted again from the saved runs of stage 5.6's part 8, for the two members who left and later came back: on each of three seeds, 12 nodes went on asking each of them, 13,800 to 18,700 requests a leaver in 14 days. That is about 1,000 to 2,400 from each node, every one for the founding record, and none answered with it. On every seed, a node that joined ten days after they left was still given both as leads, and tried each 3 times.

**2. "A node held to an isolated contact" is three cases, and they need different answers.**

| Case | What happened | What the node is left with | Where it was seen |
| --- | --- | --- | --- |
| **It never subscribed** | The check of the founding record ended without it: the one contact answered that it doesn't have the community, or nobody answered for 10 minutes | Nothing. No subscription and no peer | The 8 newcomers of stage 5.6's circle worlds whose contact was a circle node: 3, 3 and 2 on the three seeds |
| **It subscribed through an isolated contact** | The contact serves the community, and no other node comes of it: its answers name nobody | An active subscription with one peer, for good | The two members back through a cut-off node, stage 5.6 part 8, seed 701. In that world the contact had no peers. The node itself can't tell that from a contact that has peers and names none ([part 5](#part-5-what-the-owner-is-told)) |
| **It was isolated later** | A node that was working loses every peer | An active subscription with no peer, and nobody to try | [Resilience finding 1](../testing/resilience.md#1-a-node-back-from-30-days-away-takes-no-further-part): the nodes back from 30 days away |

**The circle worlds' newcomers were the first case, not the second.** The record of 2026-12-22 put them with the nodes held to an isolated contact. Read again from the saved runs: each asked its contact once for the founding record, and the contact, which serves only the circle, answered without it. The node dropped the subscription at once and returned an error. It held nothing of the community, asked nobody again, and nobody asked it. The harness logged the error and recorded the node as joined ([the reading](../testing/p12-standing.md#the-circle-worlds-newcomers-read-again-2026-12-22)). Their contacts weren't cut off: each had 14 or 15 peers. So a rule for an active subscription that is short of peers can do nothing for them. They need part 3.

**3. The amendment of 2026-12-21 relies on three things the code doesn't hold, and misses two cases found since.** They are corrections A to E of part 1.

### What the code does today

Read on main at 12c7620. [Doc 43](../43-p12-community-distribution-as-built.md) describes how stage 4 works, and is corrected with this amendment where the code says otherwise.

| Fact | Where |
| --- | --- |
| A subscribe request names one node. The subscription being checked is dropped as soon as a contact answers without the founding record, whatever other contacts added meanwhile might say. If no contact answers, it is dropped after 10 minutes. No message tells the owner which of these happened | `subscribe_community`, `check_founding`, `expire_checking` |
| A community's code is its ID and at most one node's code. The subscribe sheet takes one code, and sends the request when *Subscribe* is pressed | `community_code`, `subscribe_sheet.dart` |
| The first ask of the contact is made inside the subscribe request. After that, the contacts of every subscription being checked are asked one after another at the start of each pull round, before any active community is pulled. One that doesn't answer takes up to 20 seconds, and 20 more if it connects and then sends nothing. A contact added during the check is asked at the next round, up to 3 minutes on | `subscribe_community`, `pull_communities_phases`, `add_community_contact`, `PULL_WAIT` |
| A node has 4 viewing endpoints at once, for every pull, fetch and private view together. One in use isn't taken from its user | `MAX_VIEWING`, `lease` |
| A founding record that Kim's node lacked, fetched while subscribing, is credited to the contact that served it as any record she lacked is: in the partner record, and as work ([ADR 0048](0048-community-standing-and-sponsorship.md#51-community-work)). Served again, it is already held, and nothing is credited | `check_founding`, `store_founding` |
| A former subscriber keeps the community's founding record, for at most 100 former subscriptions and within the budget. Subscribing again is then active at once, with no check and no contact needed | `subscribe_community` |
| Unsubscribing deletes every peer of the community, reachable and potential, with its exclusions and cursors | `forget_peers` |
| The record of working partners (ADR 0023) isn't deleted by unsubscribing: up to 16 nodes a community, fading by half every 14 days. A row whose last work is 90 days old is deleted the next time the node credits any partner, and not before. The record is read only to pick a round's partner among peers already on the list; nothing uses it to find a node | `db/partners.rs`, `pull_places` |
| The owner's contact isn't kept anywhere lasting. Its row is marked as a contact, and it is tried first. But the row is deleted after 3 failed tries, by a full list once it has served, and after 14 quiet days | `add_contact`, `note_try_failed`, `drop_oldest_reachable`, `forget_quiet_peers` |
| The app shows *Add a contact* on a subscription, among its advanced actions, and at the top only while the community is catching up and nobody answers. An active subscription that is caught up has no notice for "no peer answers" | `subscriptions_screen.dart`, `show_subscription` |
| A node with an active subscription always serves its founding record. One that is paused, has unsubscribed or never subscribed answers a request for it with an empty answer, the same in each case | `answer_community_unmeasured` |
| A peer that answers the daily check of the founding record without it is treated as one with nothing new: nothing is noted, and it is picked again as often as any peer | `pull_community_once`, `pull_places` |
| A lead that answers without serving a checked record has used one of its 3 tries, and after the third is shut out for 30 days | `pull_places`, `note_try_failed` |
| Referrals name any reachable peer | `referrals_for` |
| A request for referrals is answered with an empty list by a node that has no other peer, by one that doesn't count the asker among its own reachable peers, by one whose subscription isn't active, and by one whose only peer is the asker. The four answers are the same | `referrals_for` |
| What a node remembers of its introductions is in memory only, and a restart loses it | `introductions.rs` |
| A node introduces itself only while it has fewer than 4 usable peers, and only to a peer that has just served it a checked record. How many nodes pull from it plays no part: it can't know | `introduction_due`, `ask_referrals_of` |
| An introduction from a node already on the list is answered "known", and changes nothing | `add_introduction` |
| A paused subscription's own peers go on ageing. The node asks nobody while paused, so none can serve it, and each is deleted 14 days after its last checked record. A node back from a pause of 15 days has no peer left | `forget_quiet_peers`, run every round whatever a subscription's state |
| A viewing endpoint accepts no incoming connection: it is made with no handler for any protocol | `viewing_endpoint` |

### Part 1: corrections to the amendment of 2026-12-21

| | In that amendment | The trouble | The correction |
| --- | --- | --- | --- |
| **A** | Item 1: reliability is how many pulls Bob answered to the end, and "nothing new" is a full answer | A node that has left answers every time, to the end, with nothing new. It would count as fully reliable, hold a kept place for up to 14 days, and be asked as often as today | **Answers count only from a peer that carries the community** ([part 2](#part-2-a-peer-that-no-longer-carries-the-community)). A peer not carrying holds no kept place, and its answers count neither for nor against it |
| **B** | Item 8: a node's first reintroduction includes "the contact it joined through" | The node keeps no lasting note of its contact | **The owner's contacts are kept in a list of their own** ([part 4](#part-4-leads-that-dont-come-from-peers)). The first reintroduction includes one of them, if any isn't known to count the node |
| **C** | Item 3: "While no open place is free, Kim's node tries nobody new" | Today a full list at 250 subscribers takes in about 120 new peers a day, which keeps emptying the 32 places for leads. With about 16 tries a day those places would stay full of referrals, and an introduction that finds them full is turned away. Newcomers and the way back in of part 2 would both meet a full table | **An introduction that finds the 32 places full takes the place of the newest waiting referral,** within the day's 8, as the owner's contact already does. Read from the code and from that amendment's own numbers; no test shows it yet, so its node test comes first |
| **D** | Item 8, "what it can't see": a group that all count each other | It has now been seen at its smallest, a pair, and open places don't help a node that receives no leads | **Parts 3 to 5 of this amendment.** A check against larger closed groups is kept for the alpha ([below](#what-must-be-settled-and-when)) |
| **E** | Items 6 to 8: signs of who counts a node, held for 3 days | The node's memory of introductions is lost at a restart. A node restarted often would never have enough signs to be judged | **Each peer's state and its date are kept in the database,** with the day's count of introductions |
| **G** | Items 6 and 7: a node is judged short of nodes that count it on clear signs, which hold 3 days and take two or three days to gather in a quiet community | A node back from a pause holds signs from before it, all saying it is counted. It is the one node known to be overlooked, from the moment it resumes, and it would be the last to be judged | **From a resume, every peer is taken as not counting the node, until a newer sign says otherwise.** So that amendment's bounded tries start at once, and replace the day and the count of 4 of [part 2's item 8](#8-a-subscriber-back-from-a-pause), rule c. Until that amendment is built, item 8 stands alone. Added with item 8; see [what it adds](#added-with-item-8-2026-12-22) |
| **F** | Item 6: Bob "put off" Kim's introduction, "which he does only for a node that isn't on his list" | A Bob who is paused or has unsubscribed puts off every introduction too. Kim's node would read a peer that left as one that doesn't count it, and introduce itself to it again | **A peer not carrying is left out of the judgement on both sides,** and a "put off" it gave in the day before its first sign is struck out. Added while writing this; see [the decisions](#the-maintainers-decisions-2026-12-22) |

**What stays exactly as approved on 2026-12-21:**
- the requirement protecting slower, reliable nodes, and its 60-day node test;
- what keeps newcomers in: the open places, the 2 kept places a day that change hands by a draw, the referrals drawn from open places, and the way back in;
- every bound on discovery: 64 peers and 32 leads a community, 8 referrals, 8 introductions taken a day, 256 tries;
- the comparison of four variants, its world, its marks and how it is read.

**One thing to settle about that comparison.** If part 2 of this amendment merges first, as the maintainer allowed, variant A is main with part 2 in it. Its column of saved runs was made on today's code, and is then a looser guide. Listed with [what was added](#the-maintainers-decisions-2026-12-22).

### Part 2: a peer that no longer carries the community

Beside reliability, usefulness and quality, Kim's node notes a fourth fact about Bob: whether his node still carries the community.

**1. The sign.** Once Bob's last checked record is a day old, Kim's node asks him first for the founding record, as it does today. What comes back is one of five things, and only one of them is the sign:

| What Kim's node sees | What it means | What it does |
| --- | --- | --- |
| No connection, a timeout, or an answer cut off before its end | Bob is out of reach | As today: he isn't picked again for an hour. Never the sign |
| A busy answer | Bob is busy | As today: the endpoint's busy wait. Never the sign, and nothing is held against him |
| **The answer ends, and the founding record isn't in it** | **Bob doesn't carry the community now** | **The sign** |
| The founding record, and it passes its checks | Bob carries the community | He is renewed for 14 days, as today |
| A founding record that fails its checks | Bad data | As today |

A node that has unsubscribed, one that is paused, by its owner or by the node for room, and one that never subscribed all answer alike: the answer ends, and the founding record isn't in it. A node with an active subscription always serves its founding record. So Kim's node can't tell why Bob isn't carrying, and isn't meant to: his node says nothing about its owner's choices that it doesn't say today.

**2. What follows at once.** From the first sign, Bob is *not carrying*. Until he serves the founding record again:
- he is picked for no pull, asked for no referral and no file, told no announcement, and sent no introduction. One exception: an author's node is still asked for the files of her own posts, last as always ([as built](#as-built-where-items-1-to-7-left-room), 1);
- he is named in no referral;
- under the amendment of 2026-12-21 he holds no kept place, and is the first to make room when a peer waits for a place.

**3. He is checked again three times, and when a check counts is exact.**
- **A recheck is one request for the founding record,** made in a round's place for a lead.
- **It counts only if it brings the sign:** the answer ends without the founding record.
- **The first recheck is due 1 day after the first sign. The second is due 2 days after the first one counted. The third is due 4 days after the second one counted.** So Bob leaves the list no sooner than 7 days after the first sign, on four answers without the record. The one exception is his own doing: a recheck that his introduction brought forward ([item 8](#8-a-subscriber-back-from-a-pause), rule d).
- **A recheck that meets a busy answer, a timeout or no connection doesn't count,** and doesn't move the next one's date. It is tried again after the busy wait, or an hour later, at most 3 attempts a day.
- **If a recheck brings the founding record,** Bob is an ordinary peer again from that moment. The count returns to zero, nothing is held against him, and what Kim's node knew of his work is as it was. A node whose owner paused for a weekend comes back this way.
- **After the third recheck that counts,** Bob leaves the list of peers. He isn't shut out: a referral or an introduction can bring him back as a lead at any time.
- **The 14 days still bound it.** A peer not carrying that then stops answering leaves the list 14 days after its last checked record, as today.

**4. A lead that answers without the founding record** is dropped at once, and isn't taken as a lead again that day. It isn't shut out for 30 days, as a busy lead isn't today: it may be a node that left and will come back. Today such a lead uses its 3 tries, a day apart, and is then shut out.

**5. What it costs, today and after.** In the saved runs a node asked a peer that had left about 1,000 to 2,400 times in 14 days. With this, it is at most a day of ordinary pulls until the daily check falls due, then the check that brings the sign, and 3 more requests in a week.

**6. Not used: a member's public withdrawal.** Only recognized members sign one. Dropping a peer because of a standing record would tie discovery to standing, and the founding check covers every subscriber alike.

**7. None of it is credited.** The daily check and each recheck ask for a record Kim's node already holds. When it comes, it is a record served again, which [ADR 0048](0048-community-standing-and-sponsorship.md#51-community-work) never counts. That is apart from the one time a founding record is credited: when a node that lacked it stores it while subscribing ([part 3](#part-3-subscribing-through-several-contacts), item 5).

#### 8. A subscriber back from a pause

Added 2026-12-22, from building items 1 to 7. A paused node answers as one that has left, so its peers note it as not carrying. That is right while the pause lasts. The trouble is the return.

**What went wrong.** Bob's subscription is paused, by his owner or by his node for room, and later resumes. His node pulls from others at once. But what Bob publishes travels only when another node pulls from his, and:
- a peer that noted him pulls from him again only at its next recheck, up to 4 days off, and nothing he sends brings it forward;
- after about 8 days he is on nobody's list (item 3);
- his own node still has its peers. With 4 usable ones it doesn't introduce itself, so nothing brings him back.

**A node can have four usable peers and nobody that pulls from it.** The count of a node's own peers says whom it can ask, never who asks it.

Measured on node tests, in one world of seven nodes that all knew each other, with a round an hour: how long the first note Bob published on his return took to reach the others.

| His pause | Main | Items 1 to 7 alone | With item 8 |
| --- | --- | --- | --- |
| 1, 2, 3, 4, 5 and 7 days | The first node within an hour | The first node after 5, 2, 9, 81, 57 and 10 hours | 4 days: the first within an hour, all six within 2 |
| 9 and 12 days | The first node within an hour | None in the 12 days watched | – |
| 15 days | The first node after 10 hours in one run, 13 in another | None in the 12 days watched | The first within an hour, all six within 2 |
| 18 days | None in the 12 days watched | – | The first within an hour, all six within 2 |

**Why 15 days recovered on main, and failed with the first correction.** A first correction was tried: on a resume the node introduces itself until 4 peers acknowledge, and an introduction from a peer noted as not carrying makes its recheck due. It recovered pauses of up to 12 days and failed at 15, where main had recovered. Traced hour by hour, the cause is older than this amendment:
- **A pause wears out Bob's own list.** His node asks nobody while paused, so no peer can serve it a checked record, and the 14 days run on. Thirteen days into the pause, 14 days after their last checked records, his node deleted its six peers one after another, within 8 hours. He came back with an empty list, on main and with items 1 to 7 alike. A node with no peer pulls from nobody, and an introduction goes only to a peer that has just served a pull. So the first correction had nobody to tell.
- **Main's recovery at 15 days was timing.** The other six dropped Bob in those same hours, each 14 days after his last record, at a different hour each. As each dropped him, a node that still listed him named him in a referral. So when he resumed, two nodes held him as a lead. A lead is tried a day apart, the try found him carrying again, and his note travelled 10 to 15 hours later.
- **At 18 days main fails too.** Whatever leads there were had been tried while he was still paused, and no node names him any longer. His note reached nobody in the 12 days watched.
- **With items 1 to 7 the timing can't help.** The others drop him 7 days after the sign, and a peer not carrying is named in no referral, so no lead is left by day 15.

So there are two defects. One is new with items 1 to 7: nothing tells a peer that noted Bob that he is back. The other is on main today: a pause counts against the paused node's own peers. A node is always on ([ADR 0006](0006-desktop-first-always-on-node.md#amendment-2026-12-20-continuous-operation-is-a-permanent-assumption)), and one that is online with a paused subscription is ordinary operation, not a prolonged absence.

**The rule.** Four things. The first two are about Bob's own list, the third is what his node sends, and the fourth is what Kim's node does with it.

- **a. The days of a pause don't count against Bob's own peers.** While a subscription is paused, none of its peers is dropped for being quiet. At the resume, each peer's last checked record counts as later by the length of the pause, and never as late as the resume itself. A peer that was 3 days quiet when he paused is 3 days quiet when he resumes, and has 11 left. The same for the owner's pause and the node's pause for room, and whichever of them ends it.
  - **The pause ends, for this, when his node asks its peers again.** That is the resume. For a subscription whose founding record went with a pause for room, it is the moment the new check of that record begins ([below](#a-check-after-a-pause-for-room)): from then on a peer that serves nothing is quiet again, and goes after the days it had left. Rules b and c start when the record has come and the subscription is active.
- **b. After a resume, each peer is asked for the founding record first,** at its first pull, however fresh its last record. A peer that left meanwhile is found by the sign, as any is. One that carries the community is renewed.
- **c. For 24 hours after a resume, Bob's node introduces itself to each peer it pulls from, whatever the number of its usable peers,** until 4 have taken it as a new lead.
  - **After a pull that served it a checked record, as today, or after one that the peer answered to its end with nothing new.** The second is for this rule alone, and only to a peer that has served the founding record since the resume (rule b), so it is never sent to a node that left. Without it, a put-off introduction isn't repeated within the 24 hours in a community where nothing is published ([below](#a-quiet-community)). A node that is short of peers and not back from a pause introduces itself after a served pull only, as today.
  - Today's limits for one peer hold: an hour apart, 7 a UTC day, and none for 24 hours after one was taken or known. An acknowledgement from before the resume doesn't hold one back: it was given to a node that then went away.
  - **Only "taken" counts toward the 4.** "Known" is what a node says of anyone on its list, and it uses none of that node's 8 a day, so it isn't counted and doesn't end the day early.
  - **The 4 bounds what Bob asks of others. It is not a sign that anyone pulls from him.** Neither "taken" nor "known" shows that: a lead may wait for its try, and a recheck may fail. What shows recovery is a new post delivered, which is what the node tests assert.
  - The time of the resume is kept with the subscription, so a restart goes on with the same 24 hours.
  - **The count of 4, and the note of whom he told, are in memory** with the rest of a node's introductions (part 1, E), and start again at a restart. What a restart within the 24 hours then costs the others:
    - each peer he pulls from is told once more. One that has him, as a lead or as a peer, answers "known" and spends nothing;
    - **up to 4 more peers that didn't have him may take him,** each spending one of its 8 of the day. With more than 4 peers, each restart can so add up to 4;
    - **never more nodes than he has peers, and none twice.** Tested with six peers: 4 took him before a restart and the other 2 after it, and after a second restart all six answered "known".
  - It adds no schedule. Introductions go as they do today, after a pull the node makes anyway, and the limits for one peer space them.
- **d. An introduction from a peer noted as not carrying brings its next recheck forward to that moment.**
  - Kim's node answers "known", as it does for any node on its list. Nothing says what it had noted.
  - **It is the same recheck, made sooner,** and item 3 governs it. If it brings the founding record, Bob is an ordinary peer again from that moment. If it brings the sign, it counts, and the next is due 2 or 4 days later. If nothing comes, or a busy answer, it doesn't count, and is tried again an hour later within the day's 3 attempts.
  - It uses none of the day's 8 introductions: nobody is added to a list.
  - An introduction from a peer that isn't noted, or whose recheck is already due, changes nothing, as today.

**What repeated introductions can do.** Mallory's node, or a faulty one, introduces itself again and again.
Two bounds apply, one after the other, and they are kept apart.
- **While she is noted as not carrying: the rechecks.** To one node, at most 3 requests for the founding record a UTC day come of her introductions, whatever she sends: the day's attempts of item 3. They use none of that node's 8 introductions a day and none of its 256 tries. Each is one request for one record, and is credited nothing.
- **Introducing herself while not carrying only takes her off the list sooner:** each such recheck counts, and the third takes her off, after 3 answers and not 7 days. That is the exception noted in item 3, and nobody but the peer itself can cause it: an introduction is taken only from the endpoint that sends it.
- **Once off the list: a lead's try, which is another count.** She is then a lead as any introducer is. An introduction that is taken uses one of that node's 8 of the day, and her try is one of its 256. A lead that answers without the founding record is dropped and not taken again that UTC day (item 4). So from then on her introductions bring one request a UTC day from that node, for as long as the day's 8 have room for her.
- **The most in one UTC day is 4 requests:** the three rechecks that take her off, and one try as a lead after it. On the days after, one.
- An honest node never introduces itself while paused: an introduction follows a pull, and a paused node pulls nothing.
- A subscription paused and resumed over and over sends one peer an introduction at most once an hour and 7 times a UTC day, as today. A node that has it on its list answers "known" and spends nothing, and each of the others takes 8 a day from everyone together.

**What it keeps.**
- **The wire:** no message, field or answer is added.
- **Privacy:** Bob's node acts on what it did itself, a resume. No node notes, counts or acts on who pulls from it ([viewing endpoints](#viewing-endpoints)). A peer that Bob pulls from sees an introduction from a node that has peers already, and can take it that he resumed, or is short of peers. It saw his pause before, as the sign.
- **Credit:** a recheck asks for a record Kim's node holds, and an introduction is no work. Nothing is credited (item 7).
- **The bounds** on introductions taken, on leads, on rechecks and on tries are as they were.
- **State:** two times on the subscription, when it was paused and when it resumed. Nothing is kept for each peer.

**What it doesn't do.**
- **Nothing is sent after the 24 hours.** An introduction that is put off is repeated after a later pull from that peer, an hour or more on, at most 7 times in a UTC day. If every peer still puts him off when the 24 hours end, Bob is overlooked as any node may be, which is the amendment of 2026-12-21's to mend. Unless he resumed in the first moments of a UTC day, the 24 hours reach into a second one, when each node's 8 start again.
- **A subscription that was already paused when this is installed** has no pause time. Its peers go on ageing, and it resumes with them as old as they are.
- **Peers that really left during the pause** are found by the sign at the first pull. If all of them left, Bob is "isolated later", and part 4 is for him.
- **A taken introduction is a lead, not a place.** Kim's node tries it first among its leads, and Bob must serve it a checked record. Where lists are full, he waits for a place as any lead does.

**How it sits with the other ways back.**

| | What starts it | Whom the node tells | What it keeps, and its timing |
| --- | --- | --- | --- |
| **Today's introductions** | Fewer than 4 usable peers | Each peer that has just served it a pull | In memory. No timer: after a pull, an hour apart for one peer |
| **Item 8, rule c** | A resume in the last 24 hours | Each peer it has just pulled from, whether the pull brought a record or nothing new | The time of the resume. The same sender, limits and memory |
| **The amendment of 2026-12-21, part 2** (not built) | Short of nodes that count it, judged from signs | Up to 4 peers at a time that are confirmed not to count it | A state and a date for each peer, kept in the database (E). Waits of 1, 2, 4, 8 and 12 hours, 12 a community a day |
| **Anchors, part 4** (not built) | Short of leads | The owner's contacts, partners from the record, doors | A list of contacts. Waits of 2, 4, 8, 12 and 24 hours |

- **Rule c is one more reason for today's introductions to go,** and nothing else: no second sender, no table and no timer. It is what can be built now without the state of 2026-12-21. A repeat after a quiet pull is paced by the pulls the node makes anyway and by the limits for one peer, not by a schedule of its own.
- **When the amendment of 2026-12-21 is built, a resume becomes its first cause** (part 1, G), and rule c's 24 hours and count of 4 go. Its tries are better bounded, and they persist.
- **Rule d stays, and that amendment needs it.** Without it, a reintroduction to a peer that has the node noted as not carrying is answered "known" and changes nothing.
- **Rules a and b stay.** They are about the node's own list, which no way back replaces.
- **With rule a, an ordinary pause never needs an anchor.** Anchors stay for a node whose peers are really gone.

#### A quiet community

Added 2026-12-22, from a second review. Rule c at first sent an introduction only after a pull that served a checked record. A node test showed where that fails.

**The case.** Five nodes carry Gardeners and all know each other. Bob's owner pauses it for 16 days. He is on nobody's list, and his own four peers stay on his (rule a). On the morning he resumes, each of the four has already taken its 8 introductions of that UTC day, from other endpoints. Nobody publishes anything.

| | Introductions only after a served pull | With a quiet pull too |
| --- | --- | --- |
| His first rounds after the resume | He asks each peer for the founding record, each serves it, and he introduces himself to each: 4 sent, 4 put off | The same |
| The rest of that UTC day | Nothing: no pull of his brings a record, so no introduction follows | He tells each peer again an hour apart, 7 times at most. Each puts him off |
| After the UTC day turns | Nothing. His next served pull is the daily check, 24 hours after the resume, which is when his 24 hours end | The first peer he pulls from takes him, tries him as a lead and pulls his note |
| A note he published on resuming | **Held by none of the four** 72 hours into the new day, when the test stopped watching | **Held by all four within 3 hours,** and by the end of his 24 hours each has him on its list again |

**Why.** After the founding record of rule b, a peer has nothing new for Bob until someone publishes, and nothing is published because the one node with something to say is the one nobody pulls from. An introduction waited for a served pull that could not come.

**The correction is the second half of rule c's first point,** and nothing else changed:
- **No timer and no table.** The repeat rides on a pull the node makes anyway. The limits for one peer do the spacing: an hour apart, 7 a UTC day, none for 24 hours once taken or known.
- **What it can cost a peer:** at most 14 introductions from one returning node, 7 in each of the two UTC days its 24 hours touch, each answered with one short message and nothing kept. An introduction that is put off uses none of that peer's 8.
- **Only a peer that served the founding record since the resume is told.** A node that left answers without it, is noted (item 1) and is sent nothing.
- **A node short of peers that isn't back from a pause is unchanged.** A test holds it there: put off, it says nothing through six hourly rounds that bring nothing, and introduces itself again after the next pull that brings a record. Whether such a node should also repeat after quiet pulls is the amendment of 2026-12-21's question, and isn't answered here.
- **With correction G it goes.** When the amendment of 2026-12-21 is built, a resume starts its tries, which have their own waits and are kept across restarts. Rule c, with this, is removed then. Nothing here is a second scheduler to merge with that one.

#### A check after a pause for room

Added 2026-12-22, from the same review. Traced in the code and shown by a node test.

**The path.** Kim's node carries Gardeners and Birds.
1. Gardeners' share falls under what its founding record takes: the owner's limit, or a smaller budget. Her node pauses Gardeners and removes its records, the founding record too. **Its peers stay,** reachable ones and leads.
2. Room returns. Her node resumes Gardeners by itself. With no founding record it can't be active, so it is **checked again**: the state a new subscription has while its contacts are asked.
3. **At the head of every pull round, before any active community is pulled, her node asks every peer of every subscription being checked for the founding record, one after another,** and waits for each: up to 20 seconds to connect and 20 more for the answer. That loop was built for a new subscription's one contact and its 10 minutes.
4. **This check has no 10 minutes.** The subscription is catching up, so it doesn't end at 10 minutes, and a peer that answers without the record doesn't end it either. It goes on until some peer serves the record.
5. The hour's wait that an ordinary pull keeps after a peer that didn't answer isn't used here, and a lead's 3 tries aren't counted. **Every silent peer is asked again in every round.**

**What it costs.** Each silent peer delays every active community's pull by one wait, every round. Shown by a node test with four reachable peers and one contact, all silent, and a 1-second wait: the head of each round took 5 seconds, and a note published in Birds arrived only after it. At a built node's 20 seconds that is 100 seconds a round. The most a subscription keeps is 64 reachable peers and 32 leads: 32 minutes, on a round that comes every 3. Peers that are merely off for the night are enough. Nobody has to intend it.

**What is new with item 8, and what isn't.**

| | Main | With rule a as first built | Corrected |
| --- | --- | --- | --- |
| The loop at the head of the round | As above | Unchanged | Unchanged: part 3 replaces it |
| Reachable peers after a pause over 14 days | None left, so nothing to ask and nothing to wait for. Nor any way back | All kept | All kept |
| Reachable peers while the check runs | Go 14 days after their last record | **Never go:** the pause was counted as lasting until the subscription was active, which a check that nobody answers never reaches | Go once they've served nothing for 14 days of asking, the pause's days apart |
| Leads kept from before the pause | Asked every round, with no end | The same | The same: part 3's |

**Which correction belongs where.**
- **In part 2, with rule a, built in #603:** the pause ends when the check begins (rule a's second point). A subscription being checked asks its peers, so their quiet days count. That removes what item 8 made worse and nothing more. In the test, the four reachable peers go at the end of their 14 days and the head of the round no longer waits for them.
- **In part 3, with the contact scheduler, not built:** the loop itself. Part 3's item 2 already takes every check out of the pull round and bounds an ask at 10 seconds. But it is written for a new subscription: the owner's contacts, 8 at most, 4 asks each, 10 minutes. A check after a pause for room has up to 96 peers and no end, so [part 3, item 9](#part-3-subscribing-through-several-contacts) now names it.
- **Not built in #603: a bound on the old loop.** A few asks a round, with the hour's wait, would shorten the delay until part 3 is built. It would also be a second way of ordering asks, written to be thrown away. It is worth it only if part 2 merges well ahead of part 3, and is the maintainer's to decide.

#### As built, where items 1 to 7 left room

Six readings made while building part 2 ([#603](https://github.com/Jayotis/open-social-p2p/pull/603)), each checked against the rest of this record on 2026-12-22. They are part of the rule now, so the text and the code agree.

| | The reading | What it rests on |
| --- | --- | --- |
| **1** | **An author's node is still asked for the files of her own posts** while it isn't carrying the community, last as always. Item 2's "asked for no file" is about Bob as a peer of the community | An author's node serves her posts' files as her own, whether or not it carries the community, and may hold the only copy. It is asked last ([the amendment of 2026-12-13](#amendment-2026-12-13-second-the-author-last-and-holders-found-sooner)), and an active author's originals mustn't be lost. The maintainer found the exception justified (2026-12-22) |
| **2** | **If the owner adds Bob as a contact while he is noted,** he is asked at the next round, and his three rechecks start over | The owner's contact is tried first ([a newcomer's way in](#amendment-2026-12-16-a-newcomers-way-in)). Starting over means her act never makes him leave sooner. The 14 days still bound it. It differs from rule d on purpose: there the peer speaks for itself, and its count is kept |
| **3** | **Rechecks go after the leads due,** in a round's third place, and aren't among the node's 256 tries a day | Item 3 puts a recheck "in a round's place for a lead". Leads first, so a recheck never delays a newcomer. The 256 bound tries of nodes that have served nothing. A recheck has its own bounds: 3 attempts a peer a UTC day, among at most 64 peers, in the one place a round has for a lead |
| **4** | **"A day" and "that day" are the UTC day** | As for every count by the day in [4.2](#42-community-peers-and-partners): tries, referrals and introductions |
| **5** | **"First to make room" holds for today's full list,** not only under the amendment of 2026-12-21 | Today a full list lets go the peer longest without a checked record. A peer that isn't carrying the community goes before any that is |
| **6** | **Two things are unchanged for a peer not carrying.** Its endpoint can still be asked whose work a record was. And it can still be among the nodes a public withdrawal is pushed to | The first keeps credit as ADR 0048 has it: the question is about work done before, and isn't a pull. The second costs little: a withdrawal goes to up to 16 nodes until 3 hold it, with bounded retries. Preferring peers that carry the community would save a few asks, and is left as a small change for later |

### Part 3: subscribing through several contacts

Today a subscribe request names one node, and one answer of "I don't have that community" ends it.

**1. How the owner gives them, before anything is sent.**
- **A community's code may carry up to 8 node codes** after the community's ID, apart by spaces. Today it carries one at most, and a code of today reads the same.
- **The subscribe sheet lists the nodes the code names, and has a field for another node's code,** the one *Add a contact* has today. The owner may add nodes there, up to 8 in all, before pressing *Subscribe*. A node named twice counts once, and the node's own code is refused, as today.
- **The request carries the whole list.** The owner's API takes a list where it takes one node. Nothing changes between nodes.

**2. How they are asked: one at a time, each for a bounded time, apart from the pull round.**
- **One contact at a time,** in the order given. Each ask is one connection from a viewing endpoint, as today.
- **An ask gets 10 seconds,** for connecting and answering together. Past that it is cut, and counts as no answer. Today it is 20 seconds to connect and 20 more to answer.
- **The first contact that serves a founding record which passes its checks ends the check.** The subscription is active, as today, and the contacts after it aren't asked.
- **A contact that said no isn't asked again in this check.** That is one that answered without the record, or with one that fails its checks.
- **A contact that didn't answer, or was busy, is asked again** when its turn comes round: no sooner than 3 minutes after its last ask, which is the time between rounds today, and at most 4 times in a check. **Four is a maximum, not a number to reach** (the maintainer, 2026-12-22).
- **First asks go first.** A contact that hasn't been asked yet goes before any that has, across every check on the node. So eight silent contacts have all been asked within 80 seconds, and the 32 of four checks begun together within 320.
- **On the whole node, one such ask is under way at a time,** and at most 4 checks run at once. A fifth subscribe request is refused with a message to try again in a few minutes. So all the checks together use 1 of the node's 4 viewing endpoints, for 10 seconds at a time at most.
- **An ask gives way.** It starts only when a viewing endpoint is free and no pull, fetch or private view is waiting for one. Its wait counts in the check's 10 minutes.
- **The pull round does nothing for a subscription being checked, and never waits for one.** Today it asks every such contact first, before any community is pulled.

**What that bounds.** A check with 8 contacts that never answer makes at most 30 asks: 8 in the first 80 seconds, 8 again from 3 minutes after the request and from 6, and 6 from 9 minutes, where the 10 minutes end. That is at most 300 seconds of waiting, none of it in the pull round. Fewer are made when the 3 minutes run from the end of an ask, when other checks share the node's one ask at a time, or when an ask waits for a viewing endpoint, so no exact count is promised. The most an existing community's pull can wait for it is 10 seconds, and only when the node's other 3 viewing endpoints are all in use at that moment. Today one silent contact holds every active community's pull up by 20 to 40 seconds a round, and 8 asked the same way would hold it up by 160 to 320 seconds, on a round that comes every 3 minutes. [The tests](#tests-at-a-node-2026-12-22) show it on the test clock.

**3. What ends a check.** Three things, and no other:
- a contact serves the record, and the subscription is active;
- **10 minutes have passed since the request,** as today. An ask under way at that moment is allowed its 10 seconds. Adding a contact doesn't extend it;
- the owner cancels.

**A contact's no never ends it,** even when it is the only contact, and even when every contact has said no. The check then waits and asks nobody, until the owner adds a contact or cancels, or the 10 minutes run out.

**4. A first contact that refuses at once.** Kim pastes a code that names one node and presses *Subscribe*. A second later that node has answered: it isn't serving this community.
- **Today** the subscription is gone before she can do anything, and the sheet says only that she isn't subscribed.
- **With this,** the sheet shows what the node answered, the time left, and *Add a contact* and *Cancel*. She pastes a second node's code, and her node asks it next, ahead of any contact waiting for another turn. If it serves the record, she is subscribed.
- If she adds nobody, the check ends at its 10 minutes and nothing is left on the node. She can subscribe again, giving several nodes from the start.
- A check takes at most 8 contacts in its life.

**5. What is credited.** [ADR 0048](0048-community-standing-and-sponsorship.md#51-community-work) stands as written: "A founding record fetched while subscribing counts like any record the node lacked; served again, it's already held."
- **The contact whose founding record Kim's node stored is credited once,** in the partner record and as work for that day, as today. That holds with several contacts as with one. Contacts are asked one at a time and the check ends at the first record stored, so no second copy comes.
- **A contact that said no, was busy or didn't answer is credited nothing.**
- **A former subscriber's node holds the record already.** Nothing is fetched and nothing is credited.
- **Every later ask for the founding record is a record served again:** the daily check, a recheck of part 2, and a try of an anchor in part 4. None is credited.

**6. The owner is told what each contact did,** as her node saw it: no answer yet, or none in the asks made, with their number; busy; it answered, and isn't serving this community; it sent a founding record that failed its checks. No room in the community budget is said apart. Today no message says which. The node holds these answers in memory while the check runs. If the app wasn't connected when the check ended, it shows what it last read.

**7. A former subscriber** whose node still holds the founding record is active at once, as today, with or without a contact. Contacts given with the request are kept as its contacts ([part 4](#part-4-leads-that-dont-come-from-peers)).

**8. Nothing is left on the node** when a check ends without a subscription. Today one row is: a note that the owner is rejoining, which stays until a later subscription to that community reads a membership list. It goes with this change.

**9. A check after a pause for room** (added 2026-12-22; [the trace](#a-check-after-a-pause-for-room)). A subscription whose founding record went with a pause for room is checked again when it resumes, with the peers it kept and not with contacts its owner gave. It is asked by the same means, with what differs said here:
- **Its asks leave the pull round too,** one at a time on the node with every other check's, 10 seconds an ask, giving way to pulls and fetches as in item 2. First asks go first here as well.
- **It has no 10 minutes and no 4 asks.** It ends when a peer serves the founding record, or when the owner unsubscribes. So what bounds it is the wait between asks of one peer, and how long a peer is kept.
- **A peer that didn't answer is asked again no sooner than an hour later,** the wait an ordinary pull keeps for a peer that didn't answer. Not every round, as today.
- **A peer that answers without the record has given the sign** of part 2. A reachable peer is noted as not carrying and rechecked by item 3 of that part. A lead is dropped. Today it is asked again every round.
- **A lead that doesn't answer uses a try,** a day apart and 3 in all, as in a pull. Today its tries aren't counted in a check, and it is asked without end.
- **Reachable peers go after 14 quiet days of the check** (part 2, item 8, rule a).
- **When nobody is left to ask,** the subscription stays as it is and its owner is told that no node she knows serves this community, in the words of part 5, with *Add a contact*. Today nothing says so.
- A new subscription's check is as items 1 to 8 have it. The two differ only in whom they ask and what ends them.

**The 10 minutes and the 2 hours of part 4 don't overlap.** The 10 minutes belong to a subscription that doesn't exist yet: a person is waiting at the subscribe sheet, the node holds nothing of the community, and nothing but the contacts given can be tried. The 2 hours belong to an active subscription that has too few peers, when nobody is waiting and referrals may still be on their way. A node is never in both.

### Part 4: leads that don't come from peers

Every lead Kim's node gets today comes from one of its peers: a referral, or a peer that took its introduction. A node whose peers name nobody gets none, whatever their reason. So the node keeps a few *anchors*: nodes it may try that no peer named.

**1. Three kinds, tried in this order.**

| Kind | Where it comes from | Bounds | Exists |
| --- | --- | --- | --- |
| **The owner's contacts** | The nodes named at subscribing, and any added since | 8 a community. Kept until the owner removes one or unsubscribes. Not deleted by failed tries, by a full list or by 14 quiet days, and never shut out for 30 days | The action exists. The lasting list is new |
| **The community's doors** | The administrators' endpoints its descriptor names ([decided 2026-12-16](#decided-a-popular-door-goes-to-stage-9)) | Replaced when a newer descriptor is checked | Stage 9 |
| **Peers it worked with** | The record of working partners that ADR 0023 keeps already | 16 a community, fading by half every 14 days. Only a row whose last work is under 90 days old is used. Nothing new is stored | Now |

**2. An anchor is only ever tried.** It holds no place in the list of peers and no priority in it. It is never named in a referral and never sent to anyone. Being an anchor earns nothing: no place, no credit, no standing. The try credits nothing either: it asks for a founding record the node holds. An anchor that serves becomes a peer, and what it then serves that Kim's node lacked is credited as any peer's work is.

**3. When a node turns to them: it is short of leads.** Both must hold:
- it has fewer than 4 usable peers, which is today's test for a node that introduces itself. A peer not carrying isn't usable;
- no lead is still waiting for its first try.

With **no usable peer at all,** it is short at once. With **1 to 3,** it is short once that has lasted 2 hours. A newcomer in an ordinary first hour isn't: its contact's referrals arrive within the hour when things work.

**4. What it does then.** Nothing new on the wire:
- It takes up to 2 anchors that aren't already its peers as leads, and tries them as it tries any lead: a pull of the founding record, from a viewing endpoint.
- One that serves is a peer. Kim's node then introduces itself to it and asks it for referrals, as today's rule has any node with fewer than 4 peers do.
- If it is still short, it tries again after 2 hours, then 4, 8, 12, and then every 24, each wait varied by a fifth. At most 6 anchors a community a UTC day, inside the node's 256 tries. It doesn't give up.
- It stops once it isn't short. The waits start from 2 hours again only after a whole day without being short.
- A partner that fails 3 tries, a day apart, isn't tried as an anchor again for 30 days, as any lead. The owner's contacts are always tried in their turn.

**5. The three cases, with this.**

| Case | Today | With this amendment |
| --- | --- | --- |
| **It never subscribed** (the one contact refuses) | The subscription is dropped at once, and the owner gets a message that doesn't say why | The owner is told what the contact answered, and the check stays open for another contact. With a second contact, the subscription completes. With none, nothing can: there is no community on the node to recover |
| **It subscribed through an isolated contact** | It pulls from that one node for good, and its owner is told nothing | Short of leads after 2 hours. It tries its other contacts, then doors once they exist, then the partners it worked with before, if it has any. If none serves, the owner is told ([part 5](#part-5-what-the-owner-is-told)) |
| **It was isolated later** | It asks nobody, for good | Short at once. The same tries |

**A member back after 15 days, through a cut-off node** (seed 701): the founding record is still on the node, so the subscription is active at once. The contact serves it and names nobody. Two hours on, the node is short, and tries 2 of up to 16 partners from before it left, whose record has faded by about half but is kept. Each that serves becomes a peer and gets its introduction. This is worked out from the rules, and is estimated until a test shows it.

**6. The limit, said plainly.** A person whose only way into a community is one node that won't help has no other way in until they are given one. No rule on their own node can change that. What the node owes its owner is to say so, soon and in words that lead to the fix.

### Part 5: what the owner is told

The subscription's status, which the app already shows, gains what the node knows about reaching the community. These are new conditions of a subscription, shown as its other conditions are, each with its remedy.

| The node | Shown with the community | Action offered |
| --- | --- | --- |
| A check is open | What each contact did so far, and the time left ([part 3](#part-3-subscribing-through-several-contacts), item 6) | Add a contact. Cancel |
| The check ended without a subscription | What each contact did, in the subscribe sheet | Subscribe again, with other contacts |
| Active, with no usable peer, and no anchor that served | "Not receiving this community. Your node has no node to pull it from. The 3 it tried didn't answer, or aren't serving it." (the number tried) | Add a contact |
| Active, with 1 to 3 usable peers, short of leads, and no anchor that served | "Receiving this community from 1 node only. Your node has found no other for 2 hours." (or 2, or 3 nodes; the time it has lasted) | Add a contact |
| Active, short of leads, with anchors still to try | Nothing yet | – |

- **A notice says what Kim's node saw, and nothing about any other node.** Her node knows how many nodes it can pull from, that no lead is waiting, which anchors it tried and what each did, and how long that has lasted. It doesn't know why no other node was named to it. A node that has no other peer answers a request for referrals with an empty list. So does one that has many peers and doesn't yet count Kim's node among them, one whose subscription isn't active, and one that chooses to name nobody. So no notice says that a node knows no others, is cut off or is holding names back, and "short of leads" is defined by what Kim's node holds, never by a guess about its peers.
- **When.** The notice appears when the first tries of part 4 have left the node short, or when it had no anchor to try. That is within minutes for a node with no peer, and soon after the 2 hours for one with a few. It goes when the node is no longer short.
- **Add a contact** is the existing action. A contact added while the node is short is tried in the next round.
- **It names no person and no place.** It says how many nodes, not which.
- **Decided 2026-12-23:** the notice is shown with no node and with 1 only. A node with 2 or 3 goes on trying, and its owner is told nothing. It shows once the node's first tries have left it short, not when its last anchor is tried ([the decisions](#the-maintainers-decisions-on-the-first-build-2026-12-23)).

### What is kept, and what unsubscribing deletes

Unsubscribing means what it means today: the node stops, and forgets the community's peers.

| | Kept while subscribed | When the owner unsubscribes |
| --- | --- | --- |
| **Reachable and potential peers,** exclusions, cursors | As today: 14 days after a peer's last checked record; 3 tries for a lead | Deleted, as today |
| **The owner's contacts** (new list) | Until the owner removes one. 8 a community | Deleted |
| **What the node did with an anchor** (added 2026-12-23): when it last took it, and when it last answered that it doesn't carry the community | 30 days from each date, cleared in every round. The owner removing a contact doesn't end it | Deleted |
| **Not carrying:** a date and a count beside a peer | While the peer is on the list | Deleted with the peer |
| **Who counts this node** (2026-12-21, correction E): a state and a date beside a peer | 3 days a sign, as approved | Deleted with the peer |
| **The record of working partners** (ADR 0023) | 16 a community, fading by half every 14 days | **Kept, as today,** and it fades on the same terms. This amendment is its first use to find a node |
| **The founding record,** the owner's own declaration and withdrawal | As today | Kept, as today, for at most 100 former subscriptions |

- **So a node that subscribes again starts with:** the founding record, the contacts given now, and the partners of the last 90 days. Nothing else.
- **A contact given before unsubscribing isn't remembered.** The owner gives one again, or none.
- **When a partner row is deleted, exactly.** Today: when its last work is 90 days old and the node next credits work to any partner, of any community or author. A node that does no further work with anyone keeps its old rows. **Proposed with this amendment:** the node clears rows past 90 days once a day whether or not it credits anything, so the 90 days are a bound. Until then, an anchor is taken only from a row under 90 days old.
- **The partner record after unsubscribing** was decided in stage 4.1 and isn't changed otherwise. A person with the device could read from it which nodes this one worked with in a community it has left. That is so today.

### Viewing endpoints

The rule stays whole, and this amendment adds a sentence to it: **a node keeps, counts and acts on nothing about who pulls from it.**

- Pulls and tries of anchors go from viewing endpoints, as every pull does. The node asked learns that someone pulled, not who.
- **No node introduces itself to another because that node pulled from it, or looked behind.** That would tell the node pulled from whose node had just pulled, which is what a viewing endpoint is for. It would also give Mallory a cheap way to list subscribers: look behind, and wait for the introductions.
- Nothing here measures or keeps where a node is. No address, relay, network, country or region is noted, and no information about a person is added.

### Harm and attacker effort (2026-12-22)

| What Mallory tries | Effort | What she gets | With this amendment |
| --- | --- | --- | --- |
| **Be someone's only contact and answer that she doesn't have the community** | One node, and being the node that person chose | That person can't subscribe. She forges nothing | The owner is told at once what the contact answered, and the check stays open. A second contact completes it |
| **Be one of several contacts, and answer no or send a bad founding record** | The same | Today, she cancels the subscription. | Nothing: the other contacts go on |
| **Be one of the contacts and never answer, or answer very slowly, to hold the node's other communities up** | One node, and being a node that person named | Today: every pull round of that node starts up to 40 seconds late, for 10 minutes | Nothing. Her ask is cut at 10 seconds, she is asked 4 times at most, and no pull waits for it |
| **Be a contact in order to be credited** | One node that serves the real founding record | One item of work at that node, once, as today | Unchanged: a node stores the record once, and one contact is credited for it |
| **Be the only contact, serve real records, and name nobody** | One node serving real records | That person sees the community late, through her alone | Short of leads in 2 hours. Any other contact, partner or door ends it. With none, the owner is told |
| **Be the only contact, serve real records, and name only her own nodes** | At least 4 nodes serving real records, and being the chosen contact | One person sees the community through her: posts and deletes delayed or withheld. Nothing false passes the checks | Not seen as short, today or with this. Several contacts or doors at subscribing make it unlikely. The check against a closed group, for the alpha, is what would catch it |
| **Answer without the founding record, to look as if she had left** | None | She drops herself from that node's list | – |
| **Make Bob look as if he had left, to Kim** | Control of a relay on their path | Nothing. A relay can drop traffic, but can't read or write inside the connection, and a cut or missing answer is "out of reach", never the sign | – |
| **Get into the partner record, to be tried when a node comes back** | Serving real, checked work to that node, among its 16 most useful | A try, and a place as an ordinary peer if she serves again | She is one of 16, and the owner's contacts and the doors are tried first |
| **Crowd the introductions** | About 32 endpoints, as the amendment of 2026-12-21 reckons | Newcomers wait a day | Unchanged |
| **Introduce herself over and over to a node that noted her as not carrying, to make it ask** | One node on that node's list, and any number of messages | While she is noted: at most 3 requests for the founding record a UTC day from that node. Once she is off its list: one a UTC day, as a lead. At most 4 on the day she leaves it. Each credited nothing | The rechecks are bounded by item 3's 3 attempts a day, and if she answers them without the record she is off the list after the third. After that she is a lead within that node's 8 introductions and 256 tries a day, dropped at her first answer without the record and not taken again that UTC day ([item 8](#8-a-subscriber-back-from-a-pause)) |
| **Be a peer of a community that a node later pauses for room, then stop answering, to hold its other communities up** | One node on that node's list for each wait. She can't cause the pause: it comes of the owner's limit or budget. Peers that are simply off do the same without meaning to | Today: once that subscription is checked again, every pull round of the node starts up to 40 seconds late for each such peer, for as long as it is on the list | With part 2: a reachable peer goes after 14 quiet days of the check. With part 3, item 9: no pull waits for it at all |
| **Introduce herself as Bob, to bring his recheck forward or use up his rechecks** | Bob's endpoint key | Nothing without it: an introduction is taken for the endpoint that sent it | – |

**What others learn:** nothing new. No message, field or answer is added. A node that serves many subscribers can still list a good part of them by media endpoint, which is P15's.

### What doesn't change (2026-12-22)

- The wire.
- What unsubscribing and pausing do. A paused node still answers as one that doesn't have the community, asks nobody and serves nothing. Item 8 only notes when the pause began and ended, on the node itself.
- The bounds on peers, leads, referrals, introductions and tries.
- What is credited as work, which is ADR 0048's rule as written. A founding record that a node lacked, fetched while subscribing, is credited once to the contact that served it. A founding record served again credits nothing: a daily check, a recheck, a try of an anchor. Being an anchor or a contact credits nothing.
- One-way service: Bob needn't count Kim to serve her.
- Discovery and standing stay apart. No rule here reads whether a node is a member, and membership gives no anchor.
- A node with 4 usable peers never touches an anchor, however quiet the community. (Clarified 2026-12-23: it takes none. One it took with fewer may [still have its try to come](#parts-4-and-5-accepted-for-the-prototype-2026-12-23).) In the 24 hours after a resume it does introduce itself (part 2, item 8), and at no other time.

### Not chosen (2026-12-22)

- **Authors of posts the node holds, as anchors.** Deferred by the maintainer (2026-12-22). It would have been the one way out, before stage 9, for a newcomer whose single contact is isolated, at the cost of more asks of authors' nodes.
- **A separate list of peers the node once knew.** The partner record is that list already, bounded and fading. If its 16 prove too few when a node comes back, a longer list can be looked at then.
- **Treating nodes that pull from Kim as peers she may try,** or having the puller act. See [viewing endpoints](#viewing-endpoints).
- **A kept place for a contact or a door.** That would be a permanent privileged peer. Anchors are tried, never favoured.
- **The certified roster's endpoints as anchors** (stage 7). Members would recover better than others by their standing.
- **The directory, or any index, as the way back.** The descriptor's doors are the published way in.
- **Asking a peer "do you still carry this?"** A new message for what the founding check says.

### What follows elsewhere

- **Prolonged absence stays resilience testing** ([ADR 0006](0006-desktop-first-always-on-node.md#amendment-2026-12-20-continuous-operation-is-a-permanent-assumption)). A node back from 30 days away is "isolated later", and part 4 gives it its contacts and its partners to try. Whether that closes [finding 1](../testing/resilience.md#1-a-node-back-from-30-days-away-takes-no-further-part) is for that finding's own test and scenario. The aim is to close it before the public alpha. It doesn't hold up any stage.
- **Membership is measured by the work that earns it:** a node is a member when two different members' nodes have each issued it a voucher for qualifying work, as [ADR 0048](0048-community-standing-and-sponsorship.md) says and the harness judges for itself. No mark counts places held. Any estimate of how kept places spread membership is exploratory until a run measures it.
- **Stage 6** can be built now. Its measured run at 100 subscribers or more should follow the comparison of 2026-12-21, since replying with text and placing a reply both rest on membership.
- **Stage 7.2 has a prerequisite,** recorded in [the build plan](../42-p12-build-plan.md#stage-7--governance-history-and-certification-docs-32-33-adr-0050): a recognized member must be able to take part in governance without having published anything. Today a node serves a person's profile, which names their node's endpoint, only if that person has a live post in the community.
- **Later simulated worlds** give a newcomer several contacts, and keep worlds with a single honest contact and a single hostile one. Their harness records a subscription that failed as failed, and doesn't judge that node as one of the community. A simulated node set to withhold the founding record would read as not carrying under part 2, so each hostile world says which behaviour it models. The pinned series of stage 5.6 is untouched.

### What must be settled, and when

The maintainer approved this division on 2026-12-22. The **prototype** is P12 built through its stages on simulated nodes and in the lab, with nobody outside. The **public alpha** is the first use by people outside. The **public release** is the open one.

| Before | What |
| --- | --- |
| **The prototype** | Not carrying. Subscribing through several contacts. Lasting contacts, short of leads, partners as anchors, and the owner told |
| | The amendment of 2026-12-21 as corrected, decided by its comparison |
| | A decision on the wait before the author's node, the second amendment of this day, from its measurements |
| | Stage 7.2: a member who never posted can be reached |
| | Doors as anchors, with stage 9 |
| **The public alpha** | A check against a closed group, and against a contact that shows a false community |
| | Resilience finding 1, as an aim and not a gate |
| | Membership at larger sizes, measured with the chosen rules in force |
| | Whether locally measured quality should do more than the floor of 2026-12-21: decided on measurements from real nodes. Direct connections keep [ADR 0018](0018-earned-direct-connections.md)'s own eligibility and consent, whatever is decided |
| | How a community hands out a code that names several nodes: with stage 9's doors |
| | Whether some minutes without a connection should cost a node an hour's asking (added on 2026-12-25, [the finding](../43-p12-community-distribution-as-built.md#some-minutes-offline-can-leave-a-small-community-silent-for-an-hour-2026-12-24-for-the-public-alpha)) |
| **The public release** | Sybil resistance in discovery (P15) |
| | Doors that depend on no single operator |
| | Kept places over months, on real data |

### Order of work (2026-12-22)

Rows 1 to 3 are accepted and merged ([row 1's acceptance](#accepted-2026-12-22), [row 3's](#parts-4-and-5-accepted-for-the-prototype-2026-12-23)). No other code or simulation is authorized yet. When it is:

| | What | Merges |
| --- | --- | --- |
| **1** | **Not carrying** (part 2), with its node tests. Built in [#603](https://github.com/Jayotis/open-social-p2p/pull/603), with item 8 in it as commits of its own | On its node tests, by the maintainer's decision of 2026-12-22, once they show every case listed below. That decision was made before item 8 was written; the acceptance of the same day covers item 8 and what the reviews added |
| **2** | **Subscribing through several contacts** (part 3): the code and the sheet's field, the check apart from the pull round with its time bounds, and its messages. **Built on 2026-12-22,** [at the node](#part-3-built-at-the-node-2026-12-22) and [in the app](#part-3-built-in-the-app-2026-12-22) | Accepted as implemented by the maintainer on 2026-12-23 and merged in [#605](https://github.com/Jayotis/open-social-p2p/pull/605), on its node and app tests. No measured simulation is required for it: it changes no distribution. Two things were [recorded for later verification](../43-p12-community-distribution-as-built.md#how-a-subscription-is-checked): the app's display of the contacts, settled in [#607](https://github.com/Jayotis/open-social-p2p/pull/607), and an older app's missing cancel, still open |
| **3** | **Lasting contacts, short of leads, partners as anchors, and the owner's notice** (parts 4 and 5). **Built on 2026-12-23,** [at the node](#parts-4-and-5-built-at-the-node-2026-12-23), with [the decisions that followed](#the-maintainers-decisions-on-the-first-build-2026-12-23), and [in the app](#parts-4-and-5-built-in-the-app-2026-12-23) | Not before the small world below has run. **It ran on 2026-12-23,** and the maintainer [accepted both parts for the prototype](#parts-4-and-5-accepted-for-the-prototype-2026-12-23). Merged in [#609](https://github.com/Jayotis/open-social-p2p/pull/609) |
| **4** | **The amendment of 2026-12-21, parts 1 and 2,** with corrections A, B, C, E and F, as its own order of work says. Correction B reads the contacts that step 3 keeps. To settle with it: [an isolated contact receives no posts](../43-p12-community-distribution-as-built.md#an-isolated-contact-receives-no-posts-2026-12-23-for-the-peer-retention-work) (added 2026-12-23), settled apart by [the asker rule](#amendment-2026-12-23-a-node-asked-for-names-may-take-the-asker-as-a-lead-and-what-the-comparison-must-also-count), accepted for the prototype on 2026-12-24 | Not before its comparison |
| **5** | The harness's additions, and the runs, each on the maintainer's separate authorization. The small world's are built, on branches that aren't merged, and its two runs are done (2026-12-23) | – |
| **6** | Doors as anchors | With stage 9 |

### Tests at a node (2026-12-22)

On the simulated network or on the rule alone, with the test clock. They are written with each part.

**Not carrying**
- **A peer that unsubscribes:** the first daily check brings the sign. It is then asked exactly 3 more times, 1, 3 and 7 days after the sign, and leaves the list on the third. Before: asked at every pull for 14 days.
- **A temporary pause:** a peer whose owner pauses for 2 days and resumes is an ordinary peer again at its next recheck, with its record of work as it was and the count at zero. The same for a subscription the node paused for room.
- **Out of reach is not the sign:** a peer that doesn't answer for 3 days is never not carrying, and is treated as today.
- **Busy is not the sign:** a recheck answered busy doesn't count and doesn't move the next recheck's date. The same for a timeout and for an answer cut off before its end.
- **Three attempts a day at most** on rechecks that don't count.
- **Recovery at any recheck,** the third included, restores the peer at once.
- **A peer not carrying that stops answering** leaves the list 14 days after its last checked record.
- From the first sign it is named in no referral, told no announcement, asked for no file and sent no introduction.
- A lead that answers without the founding record is dropped and not shut out.
- A founding record that fails its checks is handled as bad data, not as the sign.
- A restart keeps the state, the count and the dates.

**A subscriber back from a pause** (part 2, item 8). Each of the two worlds has five nodes that all know each other. Which peers a round draws is random, so each test asserts only what holds whichever are drawn, and each was run 60 times.
- **An owner's pause of 16 days, and a restart during recovery:** Bob is on nobody's list when he resumes, and his own four peers are all still on his. His node restarts before its first round. A note he then publishes is held by all four others after two rounds of theirs. In his first round he introduced himself to the 3 peers it pulled and each took him, with 4 usable peers of his own. Through the day he sends 4 at most, and no node takes him twice. After the 24 hours, and another restart, he sends none. A later note still reaches all four.
- **A pause for room, and a restart during recovery:** Bob's node pauses the subscription itself, and each of the others notes him with one recheck counted and the next more than a day off. Room returns and his node resumes by itself. Each node he then introduces himself to answers "known" and has his recheck due at that moment, the count still 1. He restarts, and the dates already brought forward stay. The others restart too. After one round each, every node he told has him as an ordinary peer and holds a note he published since. After a second round all four hold it. The first of them is credited to Bob as work once, and the founding record of the recheck is credited nothing.
- **Both tests fail without rule b or rule c,** and the first fails without rule a. Each rule was taken out in turn to see it.
- **A quiet community, every introduction put off:** as [above](#a-quiet-community). Bob has 4 usable peers, is on nobody's list, and each of the four has taken its 8 of the day. He sends 4 and each is put off. Nobody publishes. Through that UTC day each node puts him off between 1 and 7 times and none takes him. Once the day turns, all four hold his note within 3 hours, each has him on its list by the end of his 24 hours, and he told each once more. In the 26 hours after his 24 he sends nothing. **It fails with introductions sent after a served pull only:** 0 of 4 hold the note 72 hours on.
- **A node short of peers that isn't back from a pause** is put off, says nothing through six hourly rounds that bring nothing, and introduces itself again after the next pull that brings a record. It fails if a quiet pull is followed by an introduction for such a node too.
- **Restarts with six peers:** without a restart exactly 4 take him. A restart within the 24 hours starts the count again: the other 2 take him and the 4 answer "known". After a second restart all six answer "known". No node takes him twice, and a note he published is held by all six.
- **A check after a pause for room, with silent peers** ([above](#a-check-after-a-pause-for-room)): Kim's node keeps four reachable peers and one contact of Gardeners through a pause for room that takes the founding record. All five are off when it resumes. Every round's head waits for all five, and a note in Birds arrives after it. After 14 days of the check the four are let go, and the head waits for the contact alone. **It fails if the pause is counted as lasting through the check.** The waits it asserts are today's loop; part 3's test replaces them.
- The four tests added after the second review, and the two above, passed 30 times in a row together.
- On the rule alone:
  - an introduction from a peer noted as not carrying makes its recheck due, is answered "known" and uses none of the day's 8;
  - one answered without the record counts, and three such take the peer off the list;
  - introductions never bring more than the day's 3 attempts;
  - a paused node takes no introduction, and an introduction never brings forward a recheck that is already due;
  - the days of a pause don't count against a subscription's peers, for the owner's pause, the pause for room, a second pass of the room check and a resume through a new check of the founding record;
  - a check that nobody answers lets its quiet peers go after the days each had left when the pause began;
  - a peer that is off the list after three rechecks in one UTC day is taken as a lead and dropped that same day, not taken again that day, and taken once more the next;
  - a new subscription is not back from a pause;
  - for 24 hours after a resume a node introduces itself until 4 have taken it, whatever its peers, and an acknowledgement from before the resume doesn't hold one back;
  - a subscription paused before the pause times existed resumes as it would have.

**Subscribing through several contacts**
- Two contacts, the first answering without the community: the subscription completes through the second.
- Two contacts, the first sending a founding record that fails: the same.
- **One contact that refuses within a second:** the check stays open, asks nobody further, and reports the answer. A contact added a minute later is asked at once, and the subscription completes through it. Before: the subscription is dropped at the first answer.
- Every contact says no and none is added: the check ends at 10 minutes, nothing is left, the rejoining note included, and the owner's message names each answer.
- No contact answers: the check ends at 10 minutes, as today.
- The owner cancels: the check ends at once and nothing is left.
- A code with 3 nodes, and 2 more added in the sheet before *Subscribe*: the request carries 5, asked in that order. A ninth is refused. A node named twice is asked as one. A code of today, with one node, reads as it does today.
- A former subscriber is active at once with no contact, and is short of leads in its first round.

**What a founding record credits** (ADR 0048)
- The contact whose founding record the node stores is credited once, in the partner record and as work for that day, with three contacts as with one.
- Contacts that said no, were busy or didn't answer are credited nothing.
- A former subscriber that holds the record credits nobody on subscribing again.
- A daily check, each of the three rechecks and a try of an anchor bring the founding record to a node that holds it: nothing is credited, and no day is noted.
- An anchor that becomes a peer and then serves a record the node lacked is credited for that record, as any peer.

**The time a check may take.** On the simulated network with the test clock, so every time is exact and the same on every run.
- **Eight contacts that never answer, beside three active communities.** A twin node with the same three communities and no check runs beside it. Through the check's 10 minutes:
  - every pull round starts at the same moment on both nodes;
  - each community's pull, in each round, begins and ends at the same moment on both nodes. The limit is 10 seconds' difference; none is expected;
  - no pull or fetch waited for a viewing endpoint, by the count the node already keeps;
  - every contact was asked once before any was asked again; none was asked more than 4 times, or within 3 minutes of its last ask; never two asks at once, and none longer than 10 seconds. No exact number of asks is required: at most 30 fit;
  - it ended at 10 minutes, with each contact reported as not having answered, and nothing left.
- **The same test must fail with the asks put back at the head of the round,** where 8 silent contacts at today's 20 seconds each would make each round's first pull start 160 seconds late.
- **A contact that connects and sends nothing, and one that sends its answer a byte a second:** each is cut at 10 seconds.
- **Seven that never answer and an eighth that serves:** active within 80 seconds of the request.
- **Four checks at once, 8 silent contacts each:** never two asks at once on the node, every contact asked at least once, each check ended at its own 10 minutes, and the rounds as in the first test. A fifth request is refused with its message.
- **All 4 viewing endpoints in use by transfers when an ask is due:** the ask waits for one and takes none from a transfer. The reverse, a pull that needs a fourth while an ask holds one: it waits 10 seconds at most, and the next ask doesn't start before that pull has its endpoint.
- **A contact added 5 seconds before the 10 minutes** is asked once, and the check ends within 10 seconds after them.
- **A restart during a check:** it goes on with its first deadline, and ends then.
- **A check after a pause for room, with 12 peers that never answer, beside three active communities** (item 9), against a twin node without it: the rounds and each community's pulls as in the first test; each silent peer asked once in the first 120 seconds and then no sooner than an hour after its last ask; a lead gone after its third try; a peer that answers without the record noted or dropped, and not asked again by the check; the subscription active at the first record served. It must fail with the asks at the head of the round.

**Anchors and short of leads**
- An active node whose one contact serves and names nobody is short after 2 hours, and not before. With a second contact it has 3 peers other than the first within a day. With none, the owner's notice says it receives the community from 1 node only.
- **The notice is the same whatever the contact's reason:** a contact with no peers, and one with 10 peers that doesn't count the node and answers its request for referrals with an empty list, give the same state and the same words. No notice says a node knows no others.
- A member who unsubscribes and comes back 15 days later through a node with no peers reaches a node from its partner record, and has 3 peers other than its contact within a day.
- A node whose clock moves 30 days on is short in its first round and tries a contact or a partner. The scenario that judges its return is the resilience record's.
- A newcomer in an ordinary first hour is never short, and tries no anchor.
- A node with 4 usable peers tries no anchor in 14 quiet days.
- The waits grow 2, 4, 8, 12 and 24 hours, and start over only after a day without being short. At most 2 anchors a time and 6 a day.
- A contact survives 3 failed tries, a full list and 14 quiet days. It appears in no referral and no message.
- Unsubscribing deletes the contacts and leaves the partner record as it does today.
- Being an anchor gives no place. That a try of one is credited nothing is tested with what a founding record credits, above.
- A pair of nodes that know only each other, one of them holding one other contact: both have 3 other peers within two days.
- The notice appears and goes as part 5 says, and names no node.

**The corrections to 2026-12-21,** beside that amendment's own tests
- A peer not carrying never holds a kept place (A).
- A node's first reintroduction includes a contact that isn't known to count it (B).
- With the 32 places for leads full of referrals, an introduction takes the newest one's place; a ninth that day is turned away (C).
- A restart keeps each peer's state of "who counts me" and its date (E).
- A peer that unsubscribed and put off an introduction the day before is never read as not counting the node (F).

### Validation, and what it would cost

**Row 2 was authorized and ran on 2026-12-23** ([the results](../testing/p12-hosting.md#contacts-and-anchors-the-small-world-before-and-after-2026-12-23)). **Row 3 isn't authorized.** As written on 2026-12-22, this is what would be asked for, smallest first.

| | What | Size | Shows |
| --- | --- | --- | --- |
| **1** | The node tests above | CI only | Every rule of parts 2 to 5, and the corrections |
| **2** | **One small world, before and after:** 30 nodes for 10 days. In it: a newcomer whose one contact refuses; one whose contact serves and has no peers of its own; a pair that know only each other; a member who leaves and returns through a node with no peers; three members who leave on day 3. Each of the first four once with a second contact and once without | 2 runs, of minutes each: stage 5.6's worlds of 20 to 40 nodes ran 120 days in 1 to 2 hours | For each case: whether it subscribed, the time to its first peer other than its contact and to the first day a member's node credits it with work, and that the owner is told where nothing can be done. For the leavers: asks of each, a node a day |
| **3** | **The comparison of 2026-12-21,** as approved: four variants at 250, then the chosen one at 100 and on a second seed | As approved: 8 runs, about 33 hours by the old desktop's times | Its own marks |

**Acceptance.** Parts 3 to 5 are accepted for merging when:
- every node test passes;
- in the small world, every case that has a second contact, a partner or a door has 3 peers other than its first contact within 24 hours. The run of today's rules beside it says which of them already do: a second contact added to an active subscription is tried first today, and the others aren't expected to recover;
- every case with no other way in shows the owner's notice within 3 hours, and today shows none;
- no node with 4 usable peers tried an anchor. **Clarified 2026-12-23:** this judges the anchors a node takes. A try still outstanding, of one it took with fewer, is counted apart and doesn't miss it ([the clarification](#parts-4-and-5-accepted-for-the-prototype-2026-12-23));
- after a node's first sign from a leaver, it asks that leaver for the founding record at most 3 more times, attempts that didn't count apart;
- a founding record is credited once and only once for each node that subscribes without holding it: to the contact whose copy it stored. No daily check, recheck or try of an anchor is credited;
- no pull of an active community waits for a check of contacts, by the node tests of its time.

**Combining the work, without weakening it.**
- **One small world carries the isolated contacts and the leavers.** They don't touch each other: a leaver's rule acts on peers that left, and the anchors on nodes that are short.
- **The harness's additions are built once:** who is on whose list each day, each peer's state, and a count of asks by peer serve this world, the comparison of 2026-12-21 and the second amendment of this day, on the author's node.
- **One binary carries every setting,** on a branch that is never merged, so the comparison of 2026-12-21 and the one on the author's node run from the same build.
- **Not combined:** the leavers and the isolated contacts aren't added to the comparison's world at 250. Its third column is read against saved runs, and its marks were fixed for that world.
- **Not asked for:** a run at 1,000, any rerun of the pinned stage 5.6 series, or a run to tune a number.

### The maintainer's decisions (2026-12-22)

The maintainer read the review and approved its direction, with these decisions:

| Decision | Where |
| --- | --- |
| The amendment of 2026-12-21 is revised with corrections A to E, keeping its safeguards for slower reliable nodes, newcomers' participation, bounded discovery and the comparison of four variants | [Part 1](#part-1-corrections-to-the-amendment-of-2026-12-21) |
| Not carrying is approved, subject to node tests that tell apart a temporary pause, the founding record's explicit absence, a busy answer, a timeout and recovery, and to an exact rule for when the three rechecks count. It may merge on node tests alone | [Part 2](#part-2-a-peer-that-no-longer-carries-the-community), item 3, and its tests |
| Bounded, lasting contacts given by the owner, peers known before, and recovery through the existing partner record when subscribing again are approved. What unsubscribing means is kept, and what is kept and deleted is written down exactly | [Part 4](#part-4-leads-that-dont-come-from-peers), and [what is kept](#what-is-kept-and-what-unsubscribing-deletes) |
| Authors as anchors are deferred | [Not chosen](#not-chosen-2026-12-22) |
| A failed subscription, a subscription through an isolated contact and later isolation are told apart. Several contacts are tried before a subscription is given up. The 10-minute check and the 2-hour rule are reconciled | [Why](#why-2026-12-22), [part 3](#part-3-subscribing-through-several-contacts) |
| Owners get warnings that mean something, and can use the existing Add a contact | [Part 5](#part-5-what-the-owner-is-told) |
| Viewing endpoints stay private: no anonymous puller is identified, nothing is tracked by place, and no personal information is added | [Viewing endpoints](#viewing-endpoints) |
| The division into prototype, public alpha and public release, with: prolonged absence as resilience testing and an aim before the alpha, not a gate; stronger preferences by locally measured quality deferred to the alpha's real measurements, with ADR 0018's eligibility and consent kept; the closed-group check kept for the alpha; membership measured by qualifying work from two issuers; stage 7.2's prerequisite recorded; later worlds with several contacts, and single honest and hostile ones kept | [What follows elsewhere](#what-follows-elsewhere), [what must be settled](#what-must-be-settled-and-when) |
| No implementation, local builds, new simulations or merges are authorized. #590 stays parked, and every earlier result and acceptance stays as recorded | – |

**Narrowed or added while writing it,** for the maintainer to confirm or change:
- **"Peers known before" is the partner record,** while subscribed and when subscribing again. The review had a second list of up to 32 peers set aside. The partner record already holds up to 16 nodes the node worked with, for 90 days, so nothing new is stored.
- **A node with no usable peer at all is short at once,** not after 2 hours. Nothing can arrive for it to wait for.
- **A lead that answers without the founding record is dropped without being shut out** (part 2, item 4).
- **Correction F,** found when the amendment of 2026-12-21 was checked against the code again.
- **Whether part 3 may merge on its node tests,** as part 2 may ([order of work](#order-of-work-2026-12-22)).
- **Old partner rows cleared once a day,** so that 90 days is a bound ([what is kept](#what-is-kept-and-what-unsubscribing-deletes)).
- **What variant A is** if part 2 merges before the comparison of 2026-12-21 (part 1).

#### Added with item 8 (2026-12-22)

Written after the maintainer's decisions above, with the code in [#603](https://github.com/Jayotis/open-social-p2p/pull/603). They were for the maintainer to confirm or change, and [the acceptance](#accepted-2026-12-22) takes them as written; what is marked not built stays so:
- **The days of a pause don't count against the paused node's own peers** (rule a). It corrects a defect on main, beyond what part 2 was approved for.
- **24 hours and 4 taken** (rule c). Both are starting values. The count is in memory until correction E is built.
- **Whether to keep the count of 4 with the subscription now,** ahead of correction E: one number beside the time of the resume. Without it a restart can add up to 4 nodes that take him, never more than his peers and none twice (rule c). Left in memory for now.
- **An introduction after a quiet pull,** for a node back from a pause only (rule c, [a quiet community](#a-quiet-community)). Added after the second review, and built.
- **The pause ends when a check after a pause for room begins** (rule a, [the trace](#a-check-after-a-pause-for-room)). Added after the second review, and built.
- **Part 3, item 9,** for the contact scheduler: the hour between asks of one silent peer, the sign and a lead's tries applied in a check, and the notice when nobody is left to ask. Proposed, not built.
- **No bound on today's loop is built in #603.** Until part 3 is, silent peers of a subscription checked after a pause for room delay the node's other communities, as on main.
- **A recheck brought forward by the peer's own introduction counts,** so a peer can leave the list sooner than 7 days by introducing itself while not carrying (rule d). The other way, an extra ask that never counts, needs a note for each peer of whether its last ask was asked for, and lets a node that left be asked 3 times a day for as long as it introduces itself.
- **An introduction that is put off isn't retried on a timer** within the 24 hours. A timer would be the first piece of the amendment of 2026-12-21's schedule, built ahead of it. It is repeated after the node's own later pulls instead.
- **An introduction doesn't lift a lead's exclusion for the day** (item 4). A node that resumed, was tried as a lead while paused that same UTC day, and introduces itself is put off until the next day by that one node, and is taken then if its 24 hours still run.
- **Correction G:** when the amendment of 2026-12-21 is built, a resume starts its tries at once, and rule c's 24 hours and count go.
- **A subscription already paused at the upgrade** gets no protection for the days already passed.

#### Accepted (2026-12-22)

The maintainer closed the review of this amendment on 2026-12-22:
- **The amendment is accepted,** with the starting values it proposes. Each stays a starting value.
- **Part 2 is accepted as built in #603,** with item 8, the two corrections of the second review (a quiet community, a check after a pause for room), and the correction of the third: a pause stops what a round still had to send ([as built](../43-p12-community-distribution-as-built.md#a-pause-while-a-round-is-under-way)).
- **The contact scheduler of part 3, with item 9, is deferred to its own work.** Until it is built, a subscription checked again after a pause for room can delay the node's other communities, as before.
- **One discrepancy is kept and recorded for a later review.** [4.1](#41-subscriptions) says a pause stops all of a community's network work. A paused node still asks whose work a peer's was on a day (`worker`, ADR 0048 5.1), from a viewing endpoint, for records the peer served before the pause, for the two days such a question is answered. Stopping it would let that credit lapse.
- Nothing else is authorized by this: no further pause cases, no measured run, and none of rows 2 to 5 of the order of work.

#### Part 3 built at the node (2026-12-22)

The maintainer then authorized the node's side of part 3, item 9 included: subscriptions through several contacts, the contact scheduler, the owner's API, what the owner is told, and the node tests. The app's sheet, parts 4 and 5 and any measured run stayed out. [As built](../43-p12-community-distribution-as-built.md#how-a-subscription-is-checked).

**The maintainer's rule for the scheduler:** the checks take turns, first asks before asks made again, and a check that goes on for long must not take every turn. Item 2 says a contact not asked yet goes before any that has, across every check. Taken alone, that lets a check after a pause for room, which may have 96 peers to ask and no end, keep a new subscription's contacts waiting for their second ask. As built:
- a new subscription's contact not asked yet goes before everything else;
- otherwise the checks take turns, the one that waited longest first, each with a first ask before one made again.

**Decided in building it,** each a routine choice, and each open to the maintainer's word:
- **A check after a pause for room doesn't count among the 4.** The 4 bound what an owner can start from the subscribe sheet. Refusing a new subscription because the node is recovering others would punish her for the node's own work.
- **A subscribe request answers within 20 seconds:** once the subscription is active, the check has ended, or each contact given has been asked once. With 8 silent contacts and nothing else on the node that is 80 seconds, so it answers at 20 with the subscription being checked. The check goes on, and `CommunityCheck` reads it.
- **A fourth way a check is reported to end: no room.** A record that passes but finds no room in the community budget ends it, as it did before. Item 6 says no room is said apart, so it has an end of its own. Nothing is left.
- **A new subscription's busy contact is asked again after the 3 minutes of item 2,** not after the longer wait a busy peer gets in distribution: a person is waiting, and it's 4 asks at most.
- **An ended check is remembered for 10 minutes,** in memory, and at most 16 of them.
- **A check after a pause for room also makes the rechecks of part 2** that come due for its peers. The pull round makes them for an active subscription, and does nothing for one being checked.
- **A peer of such a check is never asked within an hour of its last ask in it,** whatever it answered.
- **In the worlds of the simulator,** where the harness paces the pull rounds, the checks are still made by the node's own scheduler.

**Of the tests listed below, not built here:** that a former subscriber is short of leads in its first round, which is part 4's; the app's tests of the sheet, which [came with it](#part-3-built-in-the-app-2026-12-22); and the per-community times of a round on the twin nodes, where the rounds are compared whole. The tests that must fail with the asks at the head of the round were run once with them put back, and failed: a pull round of the node beside eight silent contacts took 8 seconds at a 1-second wait, and its twin's took 14 milliseconds.

#### Part 3 built in the app (2026-12-22)

The maintainer accepted the node's side and its decisions, and authorized the rest of part 3: the phone's bridge, the subscribe sheet, the check's progress with *Add a contact* and *Cancel*, and the notice when nobody is left to ask. [As built](../43-p12-community-distribution-as-built.md#how-a-subscription-is-checked); [what the app shows](../44-p12-4-7-app-requirements.md#r1-the-subscribe-sheet).

**A cancel that can't become leaving.** The node's side cancelled a check with the request that unsubscribes. Kim taps *Cancel* in the second that Alice's node serves the founding record. The subscription is active by then, so that request would end it, with no confirmation, and sign a public withdrawal if she had been a member. Two changes close it:
- **`CommunityCancelCheck`, a request of its own.** It ends an open check of a new subscription and nothing else, and answers how the check ended. The app and the command line cancel with it. `CommunityUnsubscribe` on an open check still cancels, for an app from before.
- **One lock at the node** covers taking a served record, and opening, cancelling and running out of a check. Without it a cancel landing between the record being stored and the subscription becoming active was told "cancelled" while the subscription went on. A test makes the two meet 60 times, and fails with the lock taken away from either side. The same lock keeps how a check ended from being lost when its owner's app asks at that moment. And the owner's requests read under it: a subscribe request could be answered "active" while the subscription's declaration wasn't signed yet, and the list could show a subscription as checking with no check, which the app would have stopped following. Running the tests with too little CPU showed the first.

**Decided in building it,** each a routine choice, and each open to the maintainer's word:
- **The time left is the node's own count** (`left_ms`), as a phone's clock may not be the node's.
- **A whole community's code pasted where a node's code goes** adds the nodes it names. A friend who sends a second code of the same community is what this is for.
- **A code is read when it's typed,** and a mistyped one is told of before the sheet opens.
- **The app asks its node every 3 seconds while a new check is open,** only from the screen she sees, and never in the background.
- **A node from before all this** tells of no check. The app then shows Checking with no detail and offers no *Cancel*, because that node has only the request that unsubscribes.
- **The tests in CI now build `osp community`,** which only a development build has. Nothing there compiled it before.

#### Parts 4 and 5 built at the node (2026-12-23)

The maintainer accepted stage 4.7 for the prototype and authorized the node's side of parts 4 and 5: contacts that last, a node that finds itself short of leads, its tries of contacts and of the nodes it worked with, the schedule and its bounds, what the owner is told through the API, and the node tests. The app, the integration, and any measured run stayed out. So did correction E of 2026-12-21, which belongs to the peer-retention work. [As built](../43-p12-community-distribution-as-built.md#a-node-short-of-leads).

**Nothing new is sent between nodes.** An anchor is taken as a lead and tried by the round as any lead is: a pull of the founding record from a viewing endpoint, one of the node's 256 tries a day. Standing, credit, referrals, introductions and every traffic bound are as they were. An anchor gets no place and no credit, and a try of one credits nothing.

**Decided in building it,** each a routine choice, and each open to the maintainer's word:
- **A ninth contact is tried and not kept.** The action that adds a contact still takes it as a lead, as before. Only the lasting list stops at 8. Refusing it would have changed an action that the simulator's circle worlds use with 19 to 39 contacts a node.
- **Contacts given before the upgrade are kept.** At the upgrade the list is filled from the leads and peers each community has as the owner's contacts, the oldest 8.
- **A usable peer, for being short, has answered the last pull made of it.** The round takes a peer that didn't answer as ready to be picked again an hour later, and introductions count by that test. Counted that way, a node whose peers had all gone silent seemed to have them back for a few minutes of every hour, when each came due and before it failed again. The 2 hours of having too few would never have passed, and the owner's notice would have come and gone every hour. A peer's failure is now cleared when it answers a pull, and until then it isn't a node to pull from. When a peer is picked doesn't change.
- **The 2 hours count from when the node first had fewer than 4 usable peers.** Whether a lead is waiting for its first try is read at the moment. So a node that had 1 peer for 3 hours, the last of them with a lead waiting, is short as soon as that lead has been tried and failed.
- **What a node knows of this is in its database:** since when it has had too few, how many turns it has taken, when the next is due, and which anchors it took. A restart forgets none of it. The days of a pause don't count toward the 2 hours or the waits.
- **A turn that finds no anchor to take is still a turn.** The waits grow from it, and the owner's notice follows it.
- **When the day's 6 anchors are taken, the turn waits for the next UTC day.** It isn't spent.
- **How an anchor sits among the leads.** A contact is taken as the owner's contact is: it's tried before the leads referrals brought, and if the 32 leads are full it takes the place of the newest waiting referral. A node worked with is taken as a referral nobody gave, and not at all while the leads are full.
- **A contact that doesn't answer is never shut out for 30 days,** as part 4 says. After 3 failed tries it leaves the list of peers and is taken again in its turn.
- **A node that answered that it doesn't carry the community isn't taken as an anchor for 30 days, a contact no more than a node worked with.** The first whole run of the node's tests showed why: Bob unsubscribes, Kim's node asks him three times more and drops him as part 2 says, then finds itself short, takes him from the nodes it worked with and asks him again, day after day. The maintainer accepted it with a qualification, [below](#the-maintainers-decisions-on-the-first-build-2026-12-23).
- **Nodes worked with over 90 days ago are cleared in every round,** which is at least the once a day proposed.
- **"The 3 it tried"** counts the nodes on its list that it can't pull from now, and the anchors it took in the last 30 days.
- **Taking a contact off the list** is a new request (`CommunityContactRemove`). A node the community is pulled from stays a peer. During a new subscription's check it's refused: that check holds its contacts in memory, and cancelling it is the way to name others.
- **When a node introduces itself is unchanged.** A node that had 4 peers and lost them waits the hour it waited before.

**Two existing tests changed with it.** `catching_up_needs_one_peer_and_says_when_none_answers` had a former subscriber who names no node stay unavailable. Her node now tries the nodes it worked with, and catches up from Bob's. And the test of a database from before dates lists the three new tables among those it takes away.

#### The maintainer's decisions on the first build (2026-12-23)

The first build put four findings to the maintainer. These are the decisions, and what was built for each. The bounds on requests, the privacy rules, the protections of a pause and the rules of credit are as they were.

**1. The owner is told with no node, or with 1. Four stays the number under which a node turns to its anchors.**

Part 5 as written also told an owner whose node pulls from 2 or 3 nodes. In a community of fewer than 5 nodes every node is short of leads for good, so every owner would have read "from 3 nodes only" for as long as the community stayed small.

- **Shown:** "Not receiving this community" with no usable peer, and "from 1 node only" once the node has had 1 or none for 2 hours. With 2 or 3 the node goes on with its turns and its owner is told nothing.
- **After the first tries, not the last.** The notice shows once a round has found the node short with nothing to take: the anchors of its turn are tried and didn't help, or it had none, or its next turn isn't due. The first build waited until no anchor was left untried, which with 8 contacts and 16 nodes worked with is four days.
- **Within 3 hours,** the mark of [the acceptance](#validation-and-what-it-would-cost). With no node, it's the round after its tries, minutes on. With 1, it's the round after the tries that follow the 2 hours.
- **It doesn't come and go with each try.** Once shown, it follows the number of nodes the node can pull from. A lead waiting for its try doesn't take it away. It starts afresh when the node has had 4 again.
- **The time in it** is how long the node has had 1 node or none, not how long it has had fewer than 4.
- **The node that founded a community nobody else carries is told nothing.** It has no node to pull from and isn't missing anything. It's told as any node is once it knows of another: a contact, a peer, or a node it worked with.
- **The condition for 1 node is `one_node_to_pull_from`.** `short_of_nodes.nodes` is 0 or 1. (Changed the same day, with [the app's side](#parts-4-and-5-built-in-the-app-2026-12-23): both notices are told by `short_of_nodes` alone.)

What follows from the decision, as a node can't tell a small community from a large one:
- In a community of 2 nodes each owner is told "from 1 node only" for as long as it has 2, the founder's among them once the second has subscribed.
- A new subscriber of a community that holds nothing but its founding record pulls from its contact alone until the next day's check, and is told so from its third hour. With any record to pull, it introduces itself in its first round.

**2. The 30 days are accepted for the node's own choice of anchors, after an explicit negative answer.** They leave three things as they were:

- **Part 2's rechecks.** A peer that answers without the founding record is asked again after 1, 2 and 4 days, as before. Only the last of those answers, or a lead's answer to its try, starts the 30 days. An answer that didn't come never does: a contact that is silent is taken again in its turn.
- **Ordinary rediscovery.** A referral that names the node is taken as any referral, and so is the node's own introduction. Neither reads the 30 days.
- **The owner's actions.** A contact she adds is tried in the next round, whatever its last answer was.

Two things end the 30 days early: the owner adds the node as a contact, or it serves the founding record. Either way the answer that began them no longer describes it.

**3. The objectives of a day and of two days are kept. A node short of leads repeats an unanswered ask of a new peer after a pull that brought nothing.**

Both slow cases were traced before anything was changed, in worlds where nothing is published.

| | What the trace showed |
| --- | --- |
| **A second contact** | Kim's node tried Bob's, introduced itself, and asked for referrals. It got no names, as Bob's node hadn't pulled from hers. Bob's node pulled from hers within the hour, and her ask was due again from then on. Her next 24 pulls of Bob's node brought nothing new, and a node asked for referrals only after a pull that brought a record. The names came with the next day's check of the founding record, and her 3 peers 27 hours after she gave the contact |
| **The pair** | The same at Lee's node: it reached Bob's 12 hours after his return, and waited through 24 quiet pulls for the names. Then a second wait. Kim's node asks Lee's once a day. Her ask fell while Lee's list held only Bob's node, which hers had shut out for 30 days after three tries he didn't answer. Her next ask came a day later, and her peers 51 hours after Bob's return |

**The change.** After a pull that a peer answered to its end with nothing new, a node repeats an ask for referrals when all of these hold:
- the node is short of leads;
- the peer came to serve in the last 24 hours: a lead that served, or a peer that carries the community again;
- an ask of that peer is on record and none was answered with a name. A peer's first ask always follows a pull that served.

The bounds are the ones these asks already had: an hour apart, at most 7 unsuccessful asks of a peer in a UTC day, and 64 retries on the node.

**It can't go on for good.** A peer of more than a day's standing is asked after a served pull only, as before. So a node that is short for good asks nothing more than it did. In `community_leads_quiet`, a community of three with nothing published, each node asks each of its 2 peers once a day from the fifth day on, as before the change. What a new peer can cost is its 7 asks in each UTC day its first 24 hours touch, which a community in use spends on it already.

**What it gives,** with nothing published:

| | Before | Now |
| --- | --- | --- |
| A second contact, given at subscribing | 3 other peers after 27 hours | After 4 hours |
| A second contact, given to a node already short | Not measured apart: the same wait for the next day's check | After 4 hours |
| The pair: Lee's node, from when it reached its contact | 27 hours | 3 hours, in each of 40 runs |
| The pair: Kim's node, from when Lee's reached its contact | 39 hours | 9 to 27 hours over 40 runs |

**The pair's two days, and where they're counted from.** From the round in which Lee's node reaches its contact, both nodes had their 3 other peers within two days in every run, and the test holds them to it. That is where the objective is counted from when an owner gives a contact, which is tried in the next round. From Bob's return, which nobody tells Lee's node of, there is a wait this change doesn't touch:
- Lee's node tries its contact when its own schedule has it. Its turns are 24 hours apart by then, each varied by a fifth. Over 40 runs it reached Bob's node 6 to 24 hours after his return, and had its peers 3 hours later. That is within two days of his return in every case, and the test holds it to that too.
- Kim's node had hers 27 hours after Bob's return in 33 runs and 51 in 7. In those 7 her daily ask fell just before Lee's node had the names. The test's rounds are an hour apart and a node tries one lead a round, so 3 of those hours are the test's: a built node's rounds are 3 minutes apart.

**Nothing bounded closes that last gap.** Kim's node has no sign that Lee's list has changed, and Lee's node is a peer of long standing to it. Asking it more than once a day while short would go on for good in a pair, which is the polling the maintainer ruled out. So from an unannounced return Kim's node can be a few hours past the two days.

**Accepted by the maintainer (2026-12-23)** as a documented limitation of the prototype, with both measurements kept as they are here: from the round in which Lee's node reaches its contact, and from the contact's return, with the 7 runs that took 51 hours. No further polling and no change to the recovery is made for it.

**The tests,** each with real nodes on the simulated network unless it says otherwise. No post is written to help a node recover in any of them:
- **An isolated contact** (`community_leads_contact`): no turn and no notice for 2 hours; then the same notice, in the same words, for a contact with no peers and for one with peers that names nobody; a second contact tried in the next round, the notice gone once it serves, and 3 other peers within a day with nothing published; a contact taken off the list.
- **Nothing published** (`community_leads_quiet`): a second contact given at subscribing brings 3 other peers within a day; a founder alone is told nothing; in a community of three, no owner is told anything once each pulls from 2, each node's turns take nothing, and from the fifth day no ask follows a pull that brought nothing.
- **A member back after 15 days through a node that names nobody** (`community_leads_resubscribe`): an ordinary newcomer never short in its first 4 hours; no anchor tried in 14 quiet days with its peers; unsubscribing deletes the contacts and keeps the nodes worked with; back, active at once, nothing tried for 2 hours, then 2 nodes worked with taken a turn, and 3 peers other than the contact within a day; the tries credit nothing; what an anchor serves later is credited.
- **Peers that all go silent** (`community_leads_silent`): short at once, the notice with the number tried within 5 rounds, the same before and after the hour's retries; one node back and "from 1 node only"; all back and no notice; then the clock 30 days on, and in the first round a contact and a node worked with taken, and the contact tried.
- **A pair that knows only each other** (`community_leads_pair`): both told that the community comes from 1 node; the contact that went silent leaves the list after 14 days and stays a contact; once it's back, Lee's node tries it within 30 hours, and both have 3 other peers within two days of that.
- **A pause stops the repeated ask** (`community_pause_pull`): a node with one new peer that named nobody would ask it again after a pull that brought nothing; with the owner's pause landing during that pull, neither that ask nor the introduction is sent. The whole node suite found this test pinning the earlier behaviour, and its comparison without the pause now shows the ask.
- **A former subscriber with no contact** (`community_leads_former`): active at once, short in its first round, and both nodes it worked with tried.
- **A node that has left stays left alone:** part 2's tests (`community_not_carrying`, `community_not_carrying_answers`) count the asks of a node that unsubscribed over 10 days, and failed until the 30 days were built.
- **On the rule alone** (`db::community_leads`, `db::community_peers`): 8 contacts kept and a ninth not; a contact through 3 failed tries, a full list and 14 quiet days, and in no referral; the waits of 2, 4, 8, 12 and 24 hours, and their starting over after a day; 2 a turn and 6 a day, contacts first; a contact taken again in its turn and a partner not; the owner told with no node or one, within 3 hours and with anchors left to take, and not with 2; the 30 days, with the rechecks, a referral, an introduction and the owner's contact each as before; the repeated ask and each of its conditions; a pause; 90 days; the upgrade.

**Of the tests listed above, not built:** none. The app's tests [came with its side](#parts-4-and-5-built-in-the-app-2026-12-23). The small world of the order of work hadn't run then. [It has since](#parts-4-and-5-accepted-for-the-prototype-2026-12-23).

#### Parts 4 and 5 built in the app (2026-12-23)

The maintainer accepted the pair's delay, above, and authorized the rest of parts 4 and 5: the phone's bridge, the app's notices, contacts in the app and on the command line, and their tests. They also asked for two things to be shown: that the notice goes at 2 usable peers while the node goes on until 4, and that an owner with no way in is told within 3 hours. No measured run, no addition to the simulator and no merge were authorized. [As built](../43-p12-community-distribution-as-built.md#a-node-short-of-leads); [what the app shows](../44-p12-4-7-app-requirements.md#r2-subscriptions).

**The notice has a field of its own.** The first build sent it as two new named conditions, beside `short_of_nodes`. An app that meets a condition it doesn't know can't read the list of subscriptions at all: main's own code, given such an answer, failed to read it. The app in use today would have said that it can't reach the node, with *Pause* and *Unsubscribe* off for as long as the notice stood, which in a community of two nodes is for good. It passes over a field it doesn't know. So the two conditions are gone from the node's answer, `short_of_nodes` alone tells both notices, and an app from before this shows neither and works as it did.

**Three corrections to what an owner is told,** found in checking the 3 hours. None changes what a node asks, or when.
- **A founder's first subscriber.** Alice's node founded a community that nobody else carried, and she was told nothing, as decided. Then Kim's node introduced itself. From that moment Alice's node knew of another, had no node to pull from, and told her for up to 3 minutes that she wasn't receiving her own community. Now she's told nothing until her node has tried Kim's.
- **A contact that doesn't carry the community** counts among the nodes tried. It leaves the list with its answer, so it wasn't counted, and the notice said nothing of the one contact Kim had given.
- **A first try that has to wait.** A node that knows of another it hasn't tried yet isn't short of leads, so its owner was told nothing before that try. The try can be hours away. A contact that answers busy is left alone for up to 30 minutes, for all of Kim's communities at once, and then only one of them gets its try. With nine communities through one contact that was busy all the time, she was told of the last after 165 to 174 minutes over 8 runs. By the same waits a tenth would have been past the 3 hours, and a community that still has 1 node sooner than that, as its 2 hours come first. And with the day's 256 tries spent, a first try waits for the next day. Now it holds the notice back for half an hour at most, the longest a busy node is left alone, and she's told of all nine within 30 minutes.

**Decided in building it,** each a routine choice, and each open to the maintainer's word:
- **No node is a warning. 1 node is for her to know.** The first has a warning sign in the colour the app uses for errors, and *Add a contact* right under it. The second has the information sign, and says "Nothing you need to do: your node goes on looking." For the same reason the node's own words for it, which the command line shows, now end "It goes on looking, and you can add a contact" in place of "Add a contact".
- **Her contacts are listed on the subscription's page,** under *Add a contact*, each by the start of its code and with a button to remove it. With several nodes to pull from they are under *Advanced*.
- **Removing one asks first,** and shows the contact's whole code: she needs it to give the contact again, and the app shows it nowhere else.
- **A ninth contact isn't kept, and she's told so:** in the app before she adds it, on the command line after.
- **While a new subscription is being checked** no contact can be removed, as at the node.

**The tests:**
- **An owner with no way in** (`community_leads_told`), at a built node's pace: Kim has eight communities, rounds are 3 minutes apart, and her node starts again after an hour. She is told of the four with no node after 3 minutes, and of the four with 1 node after 2 hours or one round more. The eight are the acceptance's cases with no second way in, a pair of real nodes among them, then a node that had 4 and lost 3, and four ways to have no node at all. Each notice then stays, round after round. Alice, who founded them all, is told of the pair and of nothing else.
- **A contact that's busy all the time** (`community_leads_busy`), the one way into nine of Kim's communities: she's told of all nine within 40 minutes, and the contact is asked only when its wait is over. On the rule alone, the half hour is also shown with 1 node, across a pause, and for a founder's first subscriber.
- **The notice and the search** (`community_leads_until_four`): the notice goes in the round that brings the second node, her node takes further turns with 2 and with 3, and none in three days with 4.
- **That each can fail:** with the notice set to show at 2 nodes, with the search set to end at 3, and with the notice set to 3 hours, one of the two tests failed each time. `community_leads_busy` fails without the half hour. 40 and 48 copies of the first two and 96 of the third, held to a few processor cores, all passed.
- **In the bridge and the app** (`app/rust`, `communities_test`, `community_bridge_test`): the words of both notices; the warning and the plain notice; either going from an open screen by itself once the node has 2; contacts listed, added, given again and removed; a ninth; and the screen at a phone's size, with ordinary and large text.
- **On the command line** (`community_subscribe`): contacts in the order given, one taken off and given again, a ninth, and a removal refused during a check.

#### The maintainer's correction: what removing a contact leaves (2026-12-23)

The maintainer accepted parts 4 and 5 subject to one correction. When Kim took a contact off, her node deleted all it kept of it as an anchor, and two safeguards went with it:

| Safeguard | What could happen |
| --- | --- |
| **The 30 days** in which a node that answered that it doesn't carry the community isn't taken as an anchor | A contact that once served is also a node hers worked with. Once she had removed it, her node tried it as that in its next turn |
| **The day's 6 anchors** | They were counted from those records. Her node had tried six by 14:00. Once she had removed those six, its turn at 22:00 tried two more |

**Now neither depends on her contacts:**
- **Taking a contact off ends that it's kept as hers, and a try of it that still waits.** What her node did with it and saw of it stays. The 30 days end [as decided](#the-maintainers-decisions-on-the-first-build-2026-12-23): when she adds the node, or when it serves the founding record.
- **The day's 6 are a count of their own,** so nothing that becomes of a record lowers it. It also counts a node taken twice in a day twice, which the records couldn't show: as her contact, and once she had taken it off, as a node hers worked with.

**What's 30 days old is cleared in every round,** as the maintainer also asked. Before, only a turn cleared it, so a node that has its peers and never takes one kept it for good. Each date goes by itself, and those of a paused community too.

**Two things followed from it.** Both are about what an owner is told:
- **A founder who takes her only contact off** is told nothing again, as before she gave it. With the record kept, her node would have counted that contact among the nodes it knows of for 30 days more. It now goes by her contacts, its list of peers and the nodes it worked with, which is what was decided.
- **What Kim reads before she takes one off.** The app said that her node stops turning to that one. That isn't so for a node hers worked with in the last 90 days, which it may take as it takes any of those. The app and the command line now say so.

The turns, their waits, the asks and the recovery are as they were, and so is the pair's accepted limitation.

**The tests:**
- **With real nodes** (`community_leads_left`): Bob's node was the way in for Kim's and for Lee's, and leaves both their communities. Lee's node has one other to pull from, and takes a turn a day. Lee takes Bob's off the contacts: it's asked for nothing for the rest of its 30 days, then once, as a node Lee's worked with. Kim's has four others and never takes a turn: what it kept of Bob's goes in its first round after the 30 days.
- **On the rule alone** (`db::community_leads`): the 30 days, day by day, after the contact is taken off; the day's 6 after six contacts are taken off, and with one node taken twice; a founder's only contact taken off; and each date cleared at its own 30 days, on a node with its peers and in a paused community.
- **That each can fail:** all of these failed on the code before the correction or with their part of it taken out. 80 copies of the first, held to a few processor cores, all passed.

#### Parts 4 and 5 accepted for the prototype (2026-12-23)

The maintainer authorized the small world of [the order of work](#order-of-work-2026-12-22), one run on main and one on the code to be merged, read the results, and accepted parts 4 and 5 for the prototype. [#609](https://github.com/Jayotis/open-social-p2p/pull/609) merged at the commit that was measured. The results are [with the others](../testing/p12-hosting.md#contacts-and-anchors-the-small-world-before-and-after-2026-12-23).

**Against [the acceptance](#validation-and-what-it-would-cost) set beforehand:**

| Asked for | Main | With parts 4 and 5 |
| --- | --- | --- |
| 3 peers other than the first contact within 24 hours, in the six cases with another way in | Five of six, in 0.2 to 1.75 hours. Quinn's node never got there | All six, in 0.2 to 2.2 hours |
| The owner told within 3 hours, in the five cases with no other way in | One: Tom, whose contact doesn't carry the community, by part 3's check | All five, within 2.1 hours |
| No anchor for a node with 4 usable peers | It keeps none | None taken. One outstanding try, as clarified below |
| At most 3 rechecks that count of a member who left | 2 | 2. The third falls after the run's end |
| The founding record credited once, to the contact that served it | 21 of 21 nodes, and no other ask of it | The same |

Kay's node, the second of a pair, was held to two days, by [the limitation accepted for a pair](#the-maintainers-decisions-on-the-first-build-2026-12-23). It took 1.25 hours.

**Clarified, and accepted by the maintainer: an outstanding try is not an anchor taken.** The acceptance reads "no node with 4 usable peers tried an anchor". It judges which anchors a node *takes*:
- **A node with 4 usable peers takes no anchor.** That is the mark.
- **An anchor taken with fewer is a lead from then on,** tried as any lead is: one a round, and up to 3 tries a day apart. The node may have its 4 by then, and the try is still made. That is an *outstanding attempt*. It's counted and reported apart, and it doesn't miss the mark.
- **In the small world** Quinn's node took Nick's and Carol's in one turn, with 1 usable peer. It tried Nick's in that round, and Carol's 36 minutes later, when it had 13.
- Where this amendment says that a node with 4 usable peers tries no anchor, or never touches one, it is read this way. Nothing in the code changed for it.

**For the peer-retention work:** three contacts that know no other node ended the run on 18 lists each, with nobody to pull from and none of the posts. The run reported them and judged none of them, and this acceptance doesn't cover them. They are [recorded in Doc 43](../43-p12-community-distribution-as-built.md#an-isolated-contact-receives-no-posts-2026-12-23-for-the-peer-retention-work), for row 4 of the order of work.

**Kept:** both saved runs, and the harness, on the branches `experiment/small-world-parts-4-5` and `experiment/small-world-parts-4-5-on-609`. Neither is merged. No further simulation and no further change to the node is authorized by this.

### Revised after review (2026-12-22)

A review of this draft found five things to correct before any code. Each was checked against the code and the records, and held.

| Finding | What the draft said | Now |
| --- | --- | --- |
| **ADR 0048 tells a founding record's first receipt from its repeats** | "The founding record itself" credits nothing, and the acceptance asked that no day be credited for one | The first receipt by a node that lacked it is credited once, to the contact that served it, as ADR 0048 says and the code does. Daily checks, rechecks and tries of anchors are records served again, and credit nothing. The wording, the tests and the acceptance say so ([part 3](#part-3-subscribing-through-several-contacts), item 5) |
| **Several contacts need a bound on the time they take** | Every contact asked each round | One contact at a time, 10 seconds an ask, at most 4 asks a contact, 4 checks a node, and nothing of it in the pull round. Tests on the test clock, with 8 silent contacts beside 3 active communities ([part 3](#part-3-subscribing-through-several-contacts), item 2) |
| **How several contacts are given before the request, and a first contact that refuses at once** | The owner adds others while the check runs. But the check ended when its only contact said no | The code carries up to 8 nodes, and the sheet has a field for more before *Subscribe*. A no never ends a check: it stays open for another contact until its 10 minutes ([part 3](#part-3-subscribing-through-several-contacts), items 1, 3 and 4) |
| **Empty referrals don't show that a contact knows no other node** | A notice said the one node "knows no others" | Notices say only what the node saw: how many nodes it receives from, and for how long it has found no other ([part 5](#part-5-what-the-owner-is-told)) |
| **Doc 42 and ADR 0050 disagreed on how votes travel** | Flagged, and neither changed | ADR 0050, accepted 2026-12-04, is the decision: votes travel directly and never enter community sync. [Doc 42](../42-p12-build-plan.md#stage-7--governance-history-and-certification-docs-32-33-adr-0050)'s sentence of 2026-11-29 is corrected to agree |

**Added by these revisions, for the maintainer to confirm or change:**
- **The numbers of a check:** 10 seconds an ask, at most 4 asks a contact and 3 minutes or more apart, and 4 checks at once on a node. An earlier version of this text required exactly 32 asks of eight silent contacts in the 10 minutes; at most 30 fit, and the text and its test now say so (corrected 2026-12-22).
- **A check that every contact has refused stays open to its 10 minutes,** asking nobody, and the owner may cancel it.
- **A community's code may name up to 8 nodes** now, and not only from the public alpha.

## Amendment (2026-12-21): peers that work are kept, and an overlooked node gets back in

**Status: approved as a design by the maintainer on 2026-12-21. Both parts are authorized together for the prototype since 2027-01-02, [on conditions](#both-parts-together-the-maintainers-decision-2027-01-02), and not in force until those are met.** They approved its five choices with three clarifications, made in this version ([below](#the-maintainers-approval-2026-12-21)). What a node does today is still [4.2](#42-community-peers-and-partners).

- **Every number here is an experimental starting value,** not a permanent requirement of the protocol, until its validation is complete.
- **The code stays apart, in PRs that aren't merged,** until measured results support it.
- **Stage 5.6's remaining validation comes first.** The comparison of this amendment needs the maintainer's separate authorization, after the processor upgrade.
- Draft PR #590 stays unmerged, and stage 5.6's binary stays as it is.
- **Revised in seven places** by [the amendment of 2026-12-22](#amendment-2026-12-22-a-peer-that-has-left-contacts-that-last-and-a-way-out-for-a-node-with-nobody-to-ask), corrections A to G, accepted that day. They're built with this amendment, and not before. The text here stays as it was approved.
- **To settle with it (added 2026-12-23):** [an isolated contact receives no posts](../43-p12-community-distribution-as-built.md#an-isolated-contact-receives-no-posts-2026-12-23-for-the-peer-retention-work). As approved, this amendment doesn't reach that case, and the marks of its comparison wouldn't show it. **Settled for both:** [a rule for a node that is asked for names, and three more marks](#amendment-2026-12-23-a-node-asked-for-names-may-take-the-asker-as-a-lead-and-what-the-comparison-must-also-count), with this amendment read against the code as it stood on 2026-12-23. The marks were accepted that day and the rule on 2026-12-24.

It comes from [the investigation of peer turnover](../testing/p12-hosting.md#peer-turnover-what-the-saved-results-say-2026-12-21).

### Why

- **A full list of peers works as a queue.** Kim's node keeps 64 reachable peers a community. One timestamp decides who goes: the last time a peer sent a record that passed the checks. Bob, who answers every time but has nothing new, grows old on it. A stranger who repeats the founding record goes in as the newest. At 250 subscribers a full list lasts about 7 to 9 hours.
- **Nodes fall off everyone's list and stay off.** At 250, 23 to 48% of the subscribers end on 5 lists or fewer. A node introduces itself only until it has 4 peers of its own, whoever counts it back. In the eight runs that recorded membership, 3 of 505 such nodes became members, against 787 of the 895 others.
- **Each change needs the other.** A node let back into today's queue is out again within hours. Kept places without a way back in would leave out for good whoever is out already.

### Part 1: kept places and open places

**1. Three facts about a peer, kept apart.** Today one timestamp stands for all three.

| Fact | What Kim's node notes | What it decides |
| --- | --- | --- |
| **Reliability** | Of its attempts to pull from Bob, how many he answered to the end. "Nothing new" is a full answer. A busy answer counts neither for nor against him | Whether he may stay |
| **Usefulness** | The days on which he sent something it had asked for, lacked and checked: a record or a file. The day counts, not the amount | Whether he may have a kept place |
| **Quality** | How fast and how steadily he answers (item 5) | One thing only: who goes first when a kept place changes hands |

What makes a peer reachable doesn't change: one checked record, renewed by the daily check of the founding record, for 14 days.

**2. Two kinds of place.** Once a list is full, at most 48 of its 64 places are kept, and at least 16 are open. Only a peer that has proved itself (item 3) gets a kept place, so whoever merely came first doesn't. A kept place nobody has earned yet is used as an open one. A list that isn't full takes every peer that serves a checked record, as today, and lets none go. So in a community of up to 65 subscribers, part 1 changes nothing.

**3. An open place lasts a day.** Whoever gets one keeps it for 24 hours unless it stops answering, so it has time to be pulled from, named to others and asked for files. At least 8 a day go first to nodes that introduced themselves, and the rest to referrals. While no open place is free, Kim's node tries nobody new, and that place of its round goes to a peer it has.

At the day's end, if someone waits for the place:
- Bob moves to a kept place if one is free and he has proved himself: he answered at least 3 pulls and at least 3 in 4 of those tried, and sent at least one thing Kim lacked. If several qualify, one is drawn at random, not the one that sent most.
- Otherwise he makes room. Nothing is held against him, and he may come back.
- If nobody in the list sent anything new that day, answering is enough. A quiet community doesn't lose its peers for being quiet.

**4. Kept places change hands too.** Without this, the first 48 peers would hold them for good.
- A peer that sent bad data goes at once, as now.
- A peer that hasn't answered for 3 days gives its place to one that qualifies.
- Besides those, 2 kept places a day change hands, if an open peer qualifies. Only peers kept for at least 4 days can be drawn, so a pair has time to work together on the 3 days a voucher needs.
- Of the two, one goes at random. The other is the first of these that applies: a peer that sent nothing new in 7 days while others did, one that leaves transfers unfinished, or one drawn as in item 5, where being slow counts against a peer without singling it out.

**5. Quality, seen from here only.**
- **What's measured,** on connections and transfers the node makes anyway, with no probes:
  - **successful transfers:** those completed, of those begun;
  - **latency:** how long he takes to connect, and to send the first byte;
  - **jitter:** how much those times vary;
  - **throughput:** bytes a second, on transfers of at least 1 MiB.
- **A floor, not a ranking.** Two findings, each from at least 20 measurements on 2 days or more, busy answers left out:
  - **unfinished:** Bob completes fewer than half of his transfers;
  - **slow:** he is 4 times worse than the middle of Kim's own list on latency, jitter or throughput. Compared within her list, a Kim who is far from everyone doesn't find everyone slow.

  Above the floor, a faster peer gets nothing more.
- **Being slow only tips a draw.** For the day's second change, two kept peers are drawn at random. If one is slow and the other isn't, the slow one goes. Otherwise either goes, at random.
  - **Why not take a slow peer first?** Where a fifth of the nodes are slow, the day's 2 new kept peers bring 0.4 slow ones, and taking them first would send away up to 1. Within a few weeks Kim's kept places would hold almost none, however reliable they are. A run of 8 days wouldn't have shown it.
  - **With the draw,** a slow peer leaves about half again as often as another. By the same arithmetic slow nodes keep about three quarters of an even share of all 64 places, whether they are common or rare.
- **It decides at most one departure a day.** It never excludes a node, never lowers standing, never picks a file's source and never touches an open place. A slow home connection isn't a fault.
- **No geography.** The node keeps no address, relay, network, country or region with these figures, and derives none. Media endpoints are relay-only, so a delay is that of the path through a relay and not a distance. A floor also gives no advantage to nearby peers, which a ranking by latency would, and that would draw communities together by region.
- **It never leaves the node.** Most of it is in [ADR 0011](0011-measuring-peers.md)'s private record already, which today changes nothing. This would be that record's first use, and ADR 0011 would say so. Only the variation is new.

### Part 2: an overlooked node introduces itself again

**6. Who counts me?** Kim's node can tell for many of its peers, without a new message. Not for all, so each peer is in one of three states. The latest clear sign decides, and it holds for 3 days.

| State | What puts Bob in it |
| --- | --- |
| **Counts her** | His node does something it does only with peers on its own list. It named someone when she asked for referrals, asked her for referrals, announced a file to her, asked her about a new post's file, or introduced itself to her |
| **Doesn't count her, confirmed** | He took her introduction or put it off, which he does only for a node that isn't on his list. Or he gave two empty answers in a row to her asks for referrals, at least 4 hours apart, and hasn't introduced himself to her in the last 3 days |
| **Uncertain** | Everything else |

**What stays uncertain, and why:**
- **One empty answer.** Bob may have met her an hour ago and not have tried her yet.
- **Empty answers from a Bob who introduced himself to her lately.** A node with only Kim on its list has nobody else to name, so it answers empty though it does count her. In a small community that is ordinary. Such a node introduces itself and asks for referrals, which is how she knows.
- **"Known",** in answer to her introduction. He says it of a node on his list and of one he has only heard of.
- **A failed or busy ask, or none yet.**
- **Silence.** That Bob announced, asked or sent nothing is never a sign. In a quiet community there is nothing to announce.
- **A sign older than 3 days.** With nothing new, two nodes ask each other for referrals only about once a day, at the daily check. With a limit of 24 hours, a quiet community's signs would lapse just before they are renewed.

**7. Short of nodes that count it, not only without any.** Uncertain peers are left out on both sides: they are never counted as against her.
- **Judged only on enough clear signs:** from at least half of her peers and never fewer than 3. Clear signs from 8 are always enough.
- **Short** while fewer than 8 count her, and also fewer than a quarter of those with a clear sign, rounded up and at least 2.

| Kim's peers | Clear signs needed | Example |
| --- | --- | --- |
| **Up to 3,** a community of 2 to 4 | – | Part 2 does nothing. Today's rule applies: under 4 usable peers, a node introduces itself |
| **4 to 15,** a small community | 3 to 8 | Of 6 peers, 5 confirmed not to count her and 1 that does: short. Of 6 peers, 1 that does and 5 uncertain: not judged |
| **16 to 64** | 8 | 1 of 20 counts her: short. 21 of 64 count her: not short |

So partial isolation is seen too. In the saved runs at 250, on their first day, 32 to 46% of a well-connected node's asks were answered with referrals, and 6 to 9% of an overlooked one's: 1 or 2 of its 20 peers. A quiet community takes two or three days to tell. That is slow, and little is missed meanwhile.

**8. Bounded tries, with growing waits.** While short:
- It introduces itself to up to 4 peers confirmed not to count it, at random, not those of the last time if it has others. The first time, the contact it joined through is one of them, unless he is known to count it. An uncertain peer gets no introduction for being uncertain, only the ordinary asks for referrals.
- It waits 1 hour, then 2, 4, 8, and then 12 hours each time, each wait varied by a fifth either way. It doesn't give up: a node is always on, and an introduction every few hours costs little.
- It sends at most 12 a community a UTC day and 64 on the node. Today's limits for one peer stay: an hour apart, 7 a day, and none for a day after one was taken or known.
- It stops once it is no longer short. The waits start from 1 hour again only after a whole day without being short.

Today's rule stays beside it: with fewer than 4 usable peers of its own, a node introduces itself as it does now.

**What it can't see:** a group of nodes that all count each other and that nobody outside counts. Each would find itself well counted. In the two runs of step 1's comparison at 250, everyone was in one group at every day's end, so it hasn't been observed. Open places and stage 9's doors are what would join such a group to the rest.

**9. What Bob does with one.** He takes at most 8 introductions a community a day, as now. The last 4 are only for nodes that had no place on his list in the last 7 days. So a few nodes that keep coming back can't use up the way in. He remembers whom he let go for those 7 days, at most 256 a community. An introduction is still only a lead: Kim's node must serve his a checked record to get an open place.

### Part 3: what it must not do

**10. Newcomers aren't shut out for good.** Four things together:
- the open places, at least 16, each held for a day;
- the 2 kept places that change hands each day, drawn at random among those that qualify;
- **referrals:** of the 8 peers Bob names each day, up to 4 come from his open places, so new names travel and not only well-known ones;
- part 2.

**11. No place earns membership.** Credit stays what [ADR 0048](0048-community-standing-and-sponsorship.md#51-community-work) says: something asked for, lacked and checked. None of these is credited work, or writes to that record:
- sending or taking an introduction or a referral;
- serving a record the other node already holds, the founding record included;
- answering "nothing new";
- being given a place, keeping it or renewing it;
- any quality figure.

The other way round, standing gives no place. Kim's node doesn't look at whether Bob is a member. A place gives a chance to be asked, and chances matter, so the validation measures how credit spreads.

**12. Work doesn't gather on established nodes.**
- One useful day counts the same whether Bob sent one record or fifty files, so sending most earns no place.
- Quality never picks a source. Among holders known equally well, a file's source stays random.
- Announcements stay as they are: 8 peers at random of the 64, so about 2 of them hold open places.
- One pull in three still goes to one of at most 4 working partners, as today. Upload limits, busy answers and the authors' nodes being asked last don't change either.
- If the validation shows more of the upload on fewer nodes, the amendment has failed that mark. Nothing is tuned to pass it.

### Harm and attacker effort

| What Mallory tries | Today | With this amendment |
| --- | --- | --- |
| **Fill Kim's list** with her own nodes, to delay what Kim hears. She can't forge a record | Possible within a day, with enough nodes that serve real records, since every stranger displaces a peer | Only places that no proven peer holds: 16 once Kim's list has settled. For more, her nodes must be useful, and win a draw for 2 places a day |
| **Get to a newcomer first,** with many nodes, while its list is empty | Possible, and undone within hours by the turnover | Slower to undo, if her nodes also send new records and so earn kept places. Open places, the daily changes and the contact Kim joined through still bring others |
| **Hold kept places and send nothing new** | Doesn't arise | After 7 days without anything new while others sent some, her nodes are the first to go, one a day |
| **Use up the introductions,** so newcomers can't get in | 8 endpoints can take a node's 8 every day | About 32 endpoints, as the last 4 a day are for nodes not seen in 7 days. Still cheap: it slows her and doesn't stop her. Stage 9's administrators' doors are the stronger answer |
| **Pretend to count Kim,** so that she doesn't introduce herself | Nobody introduces itself again anyway | Possible, if a quarter of the peers Kim has clear signs from are Mallory's, or 8 of them. It gains her a Kim that fewer nodes ask, and nothing false. Others may still come to list Kim through referrals |
| **Look good and then stop** | A new stranger every few hours anyway | She keeps her place for 3 days after her last answer. Kim has up to 63 others |

**What others learn:** nothing new. No message changes. More introductions tell a few more nodes, by media endpoint, that Kim's node carries the community, which a subscriber accepts by taking part.

### What doesn't change

- The wire: no new message, field or answer.
- The bounds: 64 peers a community and 4,096 on the node, 32 potential, 8 introductions taken a day, 8 referrals, 256 tries. Past the node's 4,096, an open place goes first.
- What a node announces, fetches, serves and credits.
- One-way service. Bob needn't count Kim to serve her, and is never asked to.
- Communities of up to 65 subscribers, but for part 2 if a node there is overlooked. With up to 4 subscribers, nothing at all.

### Not chosen

- **Ranking peers by a score** of speed and work. It would favour whoever is nearest or has the best line, and gather work on them.
- **Longer lists.** With 256 places, turnover would vanish at 250 and return in a larger community. It also names more of the community's endpoints to each node. It may still be worth measuring by itself one day.
- **Letting a random peer go,** instead of the oldest. It stops punishing quiet peers but keeps the turnover, and with it the overlooked nodes.
- **Telling a peer that it was let go,** or asking "do you count me?". A new message for what an empty answer says already.
- **Step 1 of newcomer-assisted distribution** (#590). It relies on knowing who listens, which today goes stale in hours. If lists hold still, it can be looked at again on its own merits.

### Validation

**Not authorized yet.** It comes after stage 5.6's remaining validation and the processor upgrade, and needs the maintainer's separate authorization.

**First, node tests,** which need no simulation:
- A peer that answers "nothing new" 100 times keeps its place, and a stranger repeating the founding record doesn't take it.
- An open place lasts its day. A qualifying peer moves to a kept one, by a draw and not by bytes sent.
- Kept places change hands: 2 a day, none under 4 days, and bad data at once.
- In a quiet community nobody is let go for having nothing new.
- 100 strangers with valid founding records never take the place of a peer that has proved itself.
- A slow peer above the floor is treated as a fast one. One below it loses only a draw, and is never excluded.
- **Slow nodes over months:** the list's rules alone, for 60 days, with 250 names that all answer and are all useful. With a fifth of them slow, and again with one in twenty, slow nodes hold at least 70% of an even share of the places. This tests a rule, with no nodes and no network.
- **Who counts her:** each state from each sign. One empty answer, "known", a failed ask, a busy one and silence leave a peer uncertain. A Bob whose only peer is Kim is never confirmed as not counting her.
- **Small communities,** of 2, 3, 5 and 10 nodes that all list each other: nobody is ever short. Take one node off the others' lists in the 5 and the 10, and it finds out and gets back in.
- **A quiet community,** 10 nodes and nothing posted for 14 days: nobody is ever short, and no introduction is sent that isn't sent today.
- A node that 1 of 20 peers counts introduces itself. One that 21 of 64 count doesn't. The waits grow, stay within the day's 12, and start over only after a day without being short.
- 8 returning nodes can't take a day's last 4 introductions.
- 40 days of introductions, referrals, repeated records and kept places credit no day.
- The quality figures hold no address, relay or region, and no message or backup carries them.

**Then one comparison of four variants,** so that each part's effect can be told apart:

| Run | Kept places (part 1, with item 10's referrals) | Introducing again (part 2) |
| --- | --- | --- |
| **A,** today | – | – |
| **B,** retention alone | Yes | – |
| **C,** reintroduction alone | – | Yes |
| **D,** both | Yes | Yes |

- **The world:** 250 subscribers for 8 days, the cleanup's validation's otherwise: seed 7, uploads capped at 20 Mbit/s, files of 4 MiB. Two additions:
  - 25 of the subscribers join on day 3, when the lists are long full. Joining an established community is what newcomers do, and the saved runs don't show it.
  - 50 of the nodes have a slower line, 5 Mbit/s with 150 ms more delay. None is an author or a late joiner, and they are the same 50 in every variant. They stay online throughout like the rest, so all 50 are reliable, and none is left out of a count afterwards. With equal lines, quality would have nothing to tell apart.
- **Two steps.** First the four variants at 250, on seed 7. The simplest one that meets every mark and the requirement for slow nodes is chosen, by the order under [how it's read](#how-its-read). Then the chosen variant, with A beside it, at 100 subscribers and on a second seed at 250. The second seed matters, since the share of overlooked nodes varied from 23 to 48% between saved runs. If no variant qualifies, there is no second step, and the results go to the maintainer.
- **What must be added to the harness:** who is on whose list at each day's end (today only at the run's end), how long each peer stays and in which kind of place, the late joiners, the slower lines and those nodes' figures apart, each peer's state (item 6) beside the real lists, and a check of every credited day, as stage 5.6's harness makes.
- **How long:** 4 runs in each step, about 33 hours in all by the old desktop's times with two at once. The first pair after the upgrade gives a better figure.
- **Not shown by it:** 1,000 subscribers, which is for a milestone run; communities whose nodes are often away; small and quiet communities, which the node tests cover; and kept places changing hands over weeks, as 8 days show only a few days of it.

**What's measured, and the marks,** fixed before anything runs. B, C and D are each judged by the same ones, and A runs beside them. The third column is what the two saved runs of today's rules in this world showed at 250. They lasted 5 days, without the two additions.

| | Mark at 250 | The two saved runs |
| --- | --- | --- |
| **Peer-list stability** | At most 20 peers taken in from outside, a node a day, over the last two days | 117 and 122 |
| **Newcomer inclusion** | At most 10% of the subscribers on 5 lists or fewer at the end | 41 and 42% |
| | At least 22 of the 25 late joiners on more than 5 lists 48 hours after joining | Not measured |
| | Every newcomer with 3 peers within a day, as now | Met |
| **Membership** | Members at hour 120, of those who joined on day 0: at least 15 points above A | 48 and 52% |
| | No day credited without work asked for, lacked and checked | Not checked day by day |
| **Author's upload** | Alice's share of file bytes no higher than A's. The founder's mark, 10%, is reported as it reads | 18 to 19% |
| **Distribution speed** | Minutes for a post to reach 95%, median and 90th percentile: at most 6 more than A | 36 and 36 |
| **Overhead** | Connections and failed asks, a subscriber a day: at most 5% over A | 1,930 to 1,980, and 52 to 53 |
| **Concentration** | Upload sent by the busiest tenth, authors apart: at most 2 points above A | 23 to 26% |

#### Slower, reliable nodes: a requirement for acceptance

Set on 2026-12-21, before anything is built or run, as the maintainer asked. **A variant that misses it isn't chosen, however well it does elsewhere.** It protects the 50 nodes on slow lines from ending up materially worse off, in membership or in taking part.

Three figures, each a share of the 50:

| | What it says |
| --- | --- |
| **Membership** | Members at hour 120 |
| **Being included** | On more than 5 lists at the end |
| **Taking part** | Credited with work on at least 3 days |

For each of the three, both must hold:
1. **Not worse than today:** no lower than the same 50 nodes in A.
2. **Not left behind:** the rest of the nodes, authors and late joiners apart, lead them by at most 10 points more than they do in A. That is 5 of the 50 nodes.

- **It must have been tested.** If fewer than half of the 50 were ever found slow by a peer, the requirement is inconclusive for B and D, which use quality, and an inconclusive one doesn't count as met. That the slow line does fall below the floor is checked on a few nodes before the comparison starts, and the line made slower then if it doesn't.
- **Beyond 8 days** the comparison can't show it. The 60-day node test above is part of the requirement.
- **On the second seed** both hold as at 250. **At 100** there are 20 slow nodes, so one is 5 points: a figure up to 2 nodes below A's isn't read as worse, and the second rule's gap is reported and not judged.

**Reported beside the marks, not marked:**
- announcements dropped, and asks for referrals answered empty;
- pairs of nodes that count each other, and pairs that work together on 3 days;
- how credit spreads: the share of 3-day pairs held by the busiest tenth;
- when the late joiners become members, and how many places the slow nodes hold, kept and open, against an even share;
- how many of the files come from open places and from kept ones;
- introductions sent, taken and turned away;
- how often Kim's node was wrong about who counts her, against the real lists, and how many of her peers were uncertain.

#### How it's read

- **The parts' effects.** Retention's is B less A. Reintroduction's is C less A. What they do only together is D less A, less both of those.
- **The simplest that qualifies is chosen,** in this order: C, which adds the fewest rules, then B, then D. If C or B alone meets every mark and the requirement for slow nodes, the other part isn't merged. The order is fixed now, so that nobody chooses by the results.
- **What's expected,** so it can be wrong: B steadies the lists and leaves overlooked nodes out, perhaps more of them. C brings nodes in that are pushed out again within hours, for more introductions. Only D meets the marks for newcomers and membership.
- **Chance.** Six saved runs of seed 7 at 250, on today's build and close relatives of it, differ by up to 7 points in overlooked nodes. The four that recorded members differ by 4. A difference within that isn't read as an effect.
- **In the second step,** the chosen variant is judged on the second seed by the same marks. At 100 it must be no worse than A on any row. If it misses, that is reported, and what follows is the maintainer's to decide. The next variant isn't tried automatically.
- **A missed mark is reported as missed.** No number here is tuned to pass on the same seeds.

### The maintainer's approval (2026-12-21)

The maintainer approved the five choices as they were proposed: **the sizes** (48 kept and 16 open, a day in an open place, 2 kept places a day changing hands), **quality as a floor** deciding at most one departure a day, **when a node counts as overlooked,** **the last 4 of the day's 8 introductions** for nodes not seen in 7 days, and **the comparison.** Three clarifications came with it:

| What they asked for | Where |
| --- | --- |
| A requirement, set beforehand, that protects slower but otherwise reliable nodes from materially worse membership and participation | [Slower, reliable nodes](#slower-reliable-nodes-a-requirement-for-acceptance), and the 60-day node test |
| Confirmed one-way relationships told apart from uncertain ones, and a detection that works in small and quiet communities | Items 6 to 8, and the node tests for both |
| The simplest variant that succeeds in the first comparison goes on to 100 subscribers and the second seed, not D by default | The two steps, and [how it's read](#how-its-read) |

**Changed while making them,** after checking the draft against the code:
- **Three signs were misread.** "Known" doesn't show that Bob counts Kim, an empty answer doesn't always show that he doesn't, and a limit of 24 hours was too short for a quiet community.
- **Being slow only tips a draw.** The draft let a slow peer go first, once a day, which would have failed the first clarification within weeks (item 5). It is still at most one departure a day.
- **The order C, B, D** says beforehand which variant is the simplest.

### Both parts together: the maintainer's decision (2027-01-02)

On today's rules, stage 6.5's world at 250 subscribers left [79 of 251 nodes that not everyone could hear](../testing/p12-threads.md#each-miss-and-its-cause) after five days. The maintainer then authorized both parts for the prototype, as one change.

**This revises what was required before.** [How it's read](#how-its-read) asked first which part is enough by itself, with the simplest to be chosen. That is no longer asked, so B and C don't run. The grounds are [D's results of December](../testing/p12-hosting.md#kept-peers-and-a-way-back-in-at-250-for-eight-days-variant-d-2026-12-26) and the campaign of stage 6.5. The second step planned here, at 100 and on a second seed, isn't among the conditions either.

**What it takes to merge:**

1. Both parts on today's main in one change. The rules of discovery, privacy and standing stay as they are.
2. The ordinary tests, and CI.
3. Then one run: stage 6.5's world D at 250 subscribers, with talk, on seed 2027, by [its criteria](../testing/p12-threads.md#the-formal-round-frozen-2026-12-31). It's held against the same world on today's rules, of 2027-01-02. The other ten worlds aren't repeated.
4. Integrity holds, nobody stays left out, and nothing is materially worse. Then it merges. Otherwise the findings go to the maintainer before anything more is changed.

**Two conditions were added the same day, before the run started.** The maintainer asked that every node can reach at least 95% of the others when it ends, and that every delete gets to every node that holds what it deletes. The other criteria stay as they were, the one on how many lists a node is on among them. If either is missed, the findings go to the maintainer first, before a correction or a merge. No further world or seed is authorized.

**How the run is read,** written down before it starts. Where a threshold was set before, it's used again:

| | Met if | On today's rules |
| --- | --- | --- |
| **Integrity** | Every integrity mark that has something to judge is met, and none is inconclusive | 17 of 17 |
| **Nobody stays left out** | No node that not everyone can hear at hour 96 is still such a node at hour 120. And at most 10% of the nodes are on 5 lists or fewer at the end (the mark of 2026-12-21) | 72 at both hours; 100 of 251 |
| **Every node can reach the others** (added) | At hour 120, what any node writes can get to at least 95% of the other nodes, by the lists as they stand then | 172 of 251 nodes |
| **Every delete gets everywhere** (added) | For each delete signed 24 hours or more before the end: when its 24 hours are over, no node holds the record without the delete. That includes nodes that took the record after it was deleted | 18 of 19 |
| **Reactions, deletes** | No worse than then. What misses the frozen marks (95% within the hour, and a delete on every node within the day) is reported, each with its cause | 1,160 of 1,606; 27 of 28; 18 of 19 |
| **Replies in words, placements** | The frozen marks, met then | 141 of 141, 36 of 36, 16 of 16 |
| **Files** | The frozen marks, met then. And the minutes to 95%, median and 90th percentile, within 10% or 15 minutes of then | 39 of 39; 36 and 36 |
| **Alice's share of file bytes,** last day | No higher (the mark of 2026-12-21) | 33.2% |
| **The community protocol's connections, and failed asks,** a subscriber a day | At most 5% more over the last two days (the same) | 1,847; 28 |
| **Membership** | No fewer newcomers are members at the end, and none of the credited days is wrong | 33 of 247; none of 28,235 |

[#666](https://github.com/Jayotis/open-social-p2p/pull/666), the dependency updates, stays apart from it.

### Order of work

1. Stage 5.6's remaining validation, after the processor upgrade.
2. Part 1 and its node tests, in one PR. Part 2 and its node tests, in another. Each behind a setting for tests only, so the four variants are one binary. **Neither merges before measured results support it.**
3. The harness's additions.
4. The comparison, on the maintainer's separate authorization.
5. The results, the maintainer's decision, and only then a merge of what qualified ([both parts, on conditions](#both-parts-together-the-maintainers-decision-2027-01-02), 2027-01-02). The settings go with it, and [Doc 43](../43-p12-community-distribution-as-built.md) and 4.2 change that day, not before.

## Amendment (2026-12-18): a file is picked only when its fetch would have a source

**Decided by the maintainer on 2026-12-18,** after [part 8's final results](../testing/p12-hosting.md#why-the-outage-missed-capped) and the review of them. It merges in the consolidation sequence, after the amendment below.

### What was wrong

Two parts of a node judged whether a file had a source, and they disagreed.

- **What picks a round's files** counted as a source any reachable peer not known to lack the file. A peer nothing was known of counted.
- **The fetch of a new post's file** asks only peers known to hold it, then its authors' nodes (since [2026-12-13](#amendment-2026-12-13-holders-announce-inside-the-community)). A peer nothing is known of isn't asked.

So a new post's file that no peer was known to hold, and whose author's node couldn't be asked just then, was picked. Its fetch found no source and moved on. No wait began, so the file was picked again in the next round.

A node fetches at most 2 files a round, the files its owner opened first. With Alice's node away, two files of hers that Kim had opened took both places of Kim's node's rounds, and it fetched nobody else's new posts until Alice's node could be asked again.

- In part 8's outage runs of 2026-12-17, other authors' posts took up to 147 minutes to reach 95% of the subscribers with uploads capped (10 posts over 15 minutes), and up to 90 uncapped (4 posts).
- In the last run at 1,000 subscribers, with every node online, 69 to 73% of the picks on days 3 to 5 found no source this way. Whether that delayed anything there isn't established.

### The rule

What picks a file judges its sources as its fetch would offer them.

- **A new post's file** (its post published in the last 7 days, while holders announce): a peer counts only if it's known to hold the file, by a copy confirmed, a claim or an announcement still current. Its authors' nodes count as the fetch offers them: not while one waits out a failed ask for that file, and not while it's waited for as busy.
- **Any other file:** as before. A peer nothing is known of counts, since its fetch asks up to 3 of them.

A file with no source is passed over, and the place goes to the next wanted file. It's picked again once a holder announces it, a recovery question or a question about opened files finds a holder, or its author's node may be asked again.

**No new wait, and nothing sent.** Passing a file over starts no timer and asks no peer anything. The other way considered, letting a fetch that finds no source start the file's own wait, wasn't taken: it would hold back for hours a file a holder may announce minutes later.

### As built

- One function, `explore_for`, says how many peers nothing is known of a file's fetch asks: none for a new post's file, 3 for any other. The fetch and what picks its files (`sourcing`) both read it, so they can't come to judge a file differently again.
- A node test (`community_picker_sources`): Alice's node goes away, Kim has opened three of her files that nobody else holds, and Bob posts. In Kim's node's next round the three are passed over and Bob's file comes. When Alice's node is back and may be asked again, the three come from it.

**Marks.** Part 8's outage mark of 2026-12-17 stays as recorded: missed with uploads capped, met uncapped with 4 delayed posts. No measured run is added for this change.

## Amendment (2026-12-17): holders of the files the owner opened

**Accepted 2026-12-17, with five changes, made here.** The maintainer asked for this targeted correction after [the questions on the last run at 1,000 subscribers](../testing/p12-hosting.md#questions-on-the-last-run-at-1000-from-its-saved-results-2026-12-17), saw the change and its tests, and accepted its architecture and this amendment with the changes [listed below](#the-maintainers-acceptance-2026-12-17). It merges with the cleanup, after the removal of copy counting and of hosting notifications, so it depends on neither.

### Why

In the last run at 1,000 subscribers, Alice's node sent 15,438 whole files.
- **54% went after a post's first hour,** when every file was held by at least 26 subscribers online.
- **From day 4, nearly all of those went to a node whose own reachable peers held the file.** That node knew no holder but her.

The node's rules leave no other way:
- A holder announces a new post's file once, as it comes to hold it.
- A node keeps an announced source for 24 hours.
- Recovery never asks about a file the owner opened.

So when an owner opens a post more than a day old, the author's node is usually the only source the node knows.

These figures come from posts' ages and the run's hourly records. The run didn't count which of the author's copies were files their owners opened. The validation counts it at each download ([below](#validation)).

### The maintainer's decision (2026-12-17)

- **A targeted correction** for files the owner deliberately opens when no usable source but the author's node is known. The node uses the existing bounded `have` to find holders among its established community peers before it falls back to the author's node.
- **The private viewing endpoint stays separate.** Deliberate viewing is never exposed through the media endpoint.
- **Nothing new:** no new protocol, no hosting notifications, no permanent catalogue of holders, and no longer announcement lifetime. The existing resource bounds and the fallback stay.
- **Shown before it's merged,** with targeted tests.
- **Validated in the planned consolidation validation,** not in another run at 1,000.
- **Retention and eviction don't change.** The two late posts of that run are a named storage-turnover exception.

### The maintainer's acceptance (2026-12-17)

The architecture and this amendment are approved, subject to five limited changes before merging, all made here:

1. **A short overall time limit** for these questions, including making or waiting for the endpoint and every network wait. They must not substantially delay ordinary downloads or other communities.
2. **The existing safeguards first:** the subscription is active and the disk isn't under its floor before any question, and the subscription is checked again between questions.
3. **The test extended** to show holders found after the original announcement has run out, and, as it was practical in the same test, a file the node held and let go, opened again.
4. **Qualified privacy wording:** the separate endpoint keeps the question from being tied to the node through the endpoint. Timing and what the relays see can still link them.
5. **The validation measures the downloads themselves:** opened files that came from their authors' nodes against those from other subscribers, not inferred from posts' ages alone.

Otherwise the implementation and its limits are accepted as they were. No new protocol, storage mechanism or change to recovery, and no new large simulation. It's brought onto the consolidation sequence, and its uses of copy counting's switch and of hosting notifications' named hosts go with those mechanisms.

### As built (2026-12-17)

- **When.** In each round, after the pulls and before the fetches, as recovery's first question is.
- **Only when it may fetch.** Nothing is asked unless the community's subscription is active and the disk isn't under its floor, the safeguards its fetches keep. Both are checked again before each question, so a subscription the owner pauses or leaves meanwhile stops the questions.
- **Which files.** Up to 8 that the owner opened and the node lacks, the earliest opened first. A file qualifies only if both of these hold:
  - no peer but its authors' nodes is known to hold it and is ready to send it: confirmed, claimed or announced, and not waiting out a busy delay;
  - it isn't waiting out its own wait. A claim doesn't end that wait, as a claim costs nothing to fake.
- **Whom.** Reachable peers, the established ones. Those that answered a pull in this round go first, then the rest at random. At most 3 questions a community a round. None of these are asked:
  - a file's authors' nodes, about that file;
  - a peer, about a file it said lately it doesn't hold;
  - a peer whose claims aren't taken;
  - a peer waiting out a busy delay.
- **How often.** A peer is asked at most once an hour about the community. This is the hourly turn the first fill's questions take (`HAVE_EVERY_MS`), and the two share it.
- **How long.** At most 10 seconds a round on the whole node, every community's questions together (`OPENED_TIME`, provisional), shared by the communities in the round's turn. Leasing or making the viewing endpoint, waiting for one to be free, connecting and waiting for the answer all count. A question still going when the time is up is cut short and counts as unanswered. A question isn't begun after it, and the files left wait for the next round. So a peer slow to answer costs the round at most those 10 seconds, and the fetches and the other communities wait no longer for it.
- **From where.** From the viewing endpoint for the files the owner opened that a fetch of such a file from that peer uses (`ViewingFor::Opened`). Never from the media endpoint, and never from automatic distribution's viewing endpoint. So the endpoint doesn't tie the question, or the opening, to the node, and that's all it prevents. The peer may still link them by their timing, as the question comes in the node's round with its other requests. The relays that carry it see the node's IP address and which peer it asks, as for every relayed connection. The peer keeps no note of the question, as it notes only established peers' questions.
- **What an answer does,** as any `have` answer does:
  - **A yes** is a claim. The peer is a source for 2 hours, offered after confirmed sources and before announced ones, so it's asked for the file in that round. The authors' nodes are asked after it.
  - **A no** keeps that peer from being a source of that file for 2 hours, then 4 and 8 with its strikes.
  - With no yes, the authors' nodes send the file, in that round too. Nothing else is kept or sent.
- **Counted.** Questions, those unanswered, files named, files said held and not held, rounds with files due but no peer that could be asked, and rounds whose time ran out with files still to ask about (`Announcements::opened_*`). And who sent each opened file that came: whether one of its authors' nodes sent its last bytes or another node did, and the checked bytes each kind sent (`Distribution::opened_from_*`, `opened_*_bytes`). The growth world's report gives them, by day for who sent the files.

### What doesn't change

- new posts' files, and recovery;
- announcements, and how long an announced source is kept;
- the order of sources, with the authors' nodes last;
- a file's own wait, and turnover;
- the `have` request and its answer.

Until the app reads communities (stage 6), only tests and the simulator open files.

### Tests

`community_opened_have`, on real nodes on the simulated network. Alice, Bob, Dan and Kim are each other's peers. Most files are posted while Kim's node is out of reach, and Bob's and Dan's nodes fetch them, so hers knows no holder of them but Alice's node. A file a node lets go stays in its store until the store's collector runs, every 10 minutes, and till then a fetch takes it from there without a question. So Kim's node's collector runs every quarter second in this test (a setting only tests change).
1. **Kim opens a and c.** Bob's and Dan's nodes let c go. Her node asks one of them about both, then the other about c.
   - a comes from the one that said yes, and c from Alice's node, in the same round. Each is counted by who sent it.
   - Alice's node is asked nothing.
   - Neither Bob's nor Dan's node keeps a note of the question. It would, about c, if the question came from Kim's media endpoint.
2. **Within the hour, Kim opens d and f.** Both peers hold d. Bob's node announced f to hers when it fetched it.
   - f has a known holder, so nobody is asked about it, and Bob's node sends it.
   - Nobody is asked about d either, as both peers' turns for the hour are taken, and Alice's node sends it.
3. **An hour on, Kim opens e, which both hold.** One peer is asked, and it sends e.
4. **After the announcement runs out.** Bob's and Dan's nodes fetch g and announce it to Kim's. She opens it 25 hours later, past the 24 hours an announced source is kept. Her node runs no round meanwhile, so it doesn't fetch g as a new post's file. One peer is asked and sends g, and Alice's node is asked nothing.
5. **A file held, let go and opened again.** Kim opens h, which only Alice's node holds: both peers say no, and Alice's node sends it. Her node lets h go, and the collector takes it off the disk. Three hours on, when the peers' words have run out, Bob's and Dan's nodes fetch h while hers is out of reach. Kim opens h again: one peer is asked and sends it.

### Validation

As the maintainer decided, it's validated in the consolidation's bounded validation, not in another run at 1,000. That validation reads it from the downloads: of the opened files that came, how many, and how many bytes, their authors' nodes sent and other subscribers' nodes sent, as each node counts them. Not from posts' ages. The tagged code didn't count who sent opened files, so there's no counted share from before to set beside it, and the share is reported as measured. Beside the tagged runs on the same seeds, the validation compares what both counted: the author's upload, and the opened files' failed asks and delays.
## Amendment (2026-12-17): a file imported to post is its owner's from the import

**Approved by the maintainer 2026-12-17,** as the correction of a defect, with two conditions: a post given up, an upload cut short or a post that failed must leave nothing held for good, and both tests that reproduced the defect stay.

### Why

A post with a file is made in two steps: the node imports the file, then stores the note that names it. [The author's own files](#stage-4-ordinary-distribution) are protected from the moment the note is stored. Between the two steps the file was one more community copy, and the node's rules for making room could take it. Two ways were reproduced, each by a node test:

- **The note's own room.** Kim's budget is full of copies. She imports a file and writes its note. The note takes its room from copies, the least recently used first, and a file just imported has never been fetched or opened, so it went first. The note was stored naming a file its author no longer held.
- **A record stored in between.** Alice imports a file, then her node stores a delete of an earlier note. A delete drops the community's holds on files no live record uses, and no record named the new file yet. Its note then found nothing to protect. A round later the node held the file as an ordinary copy, which turnover could take.

The fault runs of parts 3, 5 and 7 each had 1 to 3 posts whose file the author's own node held as an ordinary copy from the hour it was posted, and in one run an active author's original was held by no node at the end ([the results](../testing/p12-hosting.md)). The first way fits those posts. It isn't proven for them: the nodes' decision logs went with their homes.

### The rule

1. **A file its owner imports to post in a community is hers from the import.** The node holds it as *to post*, a hold of its own kind, for that community. Turnover, the community budget, records taking room from copies and the disk floor pass it over, as they pass the author's own files over. It's held for the community as well, as before, so it's served as any of the community's files are.
2. **The post takes it over.** When a note written through the node names the file, the file becomes the author's own for that post, and the *to post* hold for that community goes, in the same step.
3. **A file no post takes is let go after a day.** In each round, a *to post* hold made 24 hours ago or more is dropped, and with it the community's hold on the file unless a live record of the community uses the file after all. If nothing else holds the file, its bytes go. Importing the same file to post again starts the day again.

That one rule covers a post given up, an import that was cut short and a post the node refused: nothing has to tell the node which of them happened.

**The day is provisional.** It was my figure, and the maintainer accepted it on 2026-12-17 as the provisional protection of a file imported and not yet posted. Posting takes moments, so the wait only bounds how long a file nobody posted takes room. A day is long enough that a post retried after a failure still finds its file.

### What doesn't change

- The author's own files, and what lets them go: only her signed delete.
- What a node serves. A file waiting for its post is served as the community's files are, while the subscription is active. Before its note is published only someone who already has the same bytes can ask for it.
- No database table is added. The hold is one more kind in the table of holds.
- Posting with a file through the app isn't built yet (stage 6). Today the two steps are the tests' and the simulated worlds'. The app's posting is to import through the same hold.

### Tests

- `community_distribution`: `a_note_taking_its_room_from_copies_keeps_the_file_it_names`, the first way, with a note written with room to spare as its control.
- `community_holds`: `a_delete_between_the_import_and_the_note_leaves_the_file_its_authors_own`, the second way, read straight after the note, after a round with room and after a round with none.
- `community_to_post`: files imported and never posted wait through a round with no room, are let go a day after their import with the community's hold, and a second import starts the day again. A file posted stays its author's own throughout.
## Amendment (2026-12-17): a subscription the node paused for room resumes once room returns

**Approved by the maintainer 2026-12-17,** as the correction of a defect: "automatic recovery from a subscription pause imposed by the node for insufficient room, once sufficient resources return. Owner-imposed pauses and deliberate unsubscriptions must not be automatically reversed. Avoid repeated pause/resume cycling."

### Why

When a community's essential records alone don't fit its share, the node pauses the subscription and removes its records ([4.5](#45-one-budget), item 3). Until now only the owner's Resume, or subscribing again, took that pause off. Raising the budget didn't.

In the fault runs of parts 3, 5 and 7, a subscriber's budget was lowered for a day and put back. Once membership vouchers took more than the lowered share, every subscriber lowered that day was paused for good: 32 of the 40 subscribers the churn applies to, in each 35-day run ([the results](../testing/p12-hosting.md#what-cut-across-the-parts), finding 1). An always-on box whose owner is away has nobody to press Resume.

### The rule

1. **What a pause for room needed is kept.** When the node pauses an active subscription for room, it keeps what the community's essential records took, in bytes.
2. **The node resumes it in its round once the room has returned:** once the share the community could have is at least a quarter more than what it needed. Resuming works as the owner's Resume does: the founding record is checked again, pulled if it went, and the community catches up before it shows anything.
3. **No cycling,** by four rules:
   - **The quarter.** A community resumed into a share that still doesn't fit it is paused again with the larger figure, so the next resume needs a quarter more than what just failed.
   - **One a round.** The node resumes at most one subscription a round.
   - **Once a day.** It resumes each subscription by itself at most once in 24 hours.
   - **Reckoned while it comes back.** Until it has caught up, a resumed community counts in the budget at what it needed, so the next one is judged with it in place.
4. **The owner's pause is hers.** If she pauses an active subscription, or one the node had already paused for room, the node never resumes it. Her Resume works as before. Unsubscribing removes the subscription, so nothing is left to resume.
5. **Not under the disk floor.** While free disk is under its floor, nothing is resumed.

**The quarter and the day were my figures; the maintainer accepted them on 2026-12-17,** with the rules against cycling: "accept the 25% headroom, once-daily retry and reservation safeguards." The quarter keeps a community from being resumed into the share that just failed it. The day bounds how often a share that comes and goes makes the node remove a community's records and fetch them again.

### What doesn't change

- Why a subscription is paused for room, and what the pause removes.
- The owner's Pause, Resume and Unsubscribe.
- The budget's shares, and what each community wants once it has caught up.

**One migration** adds two columns to `community_subscriptions`: `room_needed`, what the pause needed, and `room_resumed_ms`, when the node last resumed it. A subscription paused for room before the migration has no figure kept, so it's resumed at the first room.

**A known limitation of the migration** (documented at the maintainer's request, 2026-12-17). Before this, an owner's Pause of a subscription the node had already paused for room left no trace. After the migration the node can't tell her pause from its own on such a row, and resumes it at the first room too. Only nodes with a pause for room from before the migration are affected, which today means test and lab nodes. An owner who finds one resumed can pause it again: that pause is hers, and the node never ends it.

### Tests

- `community_room_pause`, which moves the test clock: Kim's budget falls under what Gardeners' essential records take, and her node pauses it. It stays paused while room is short, and at an eighth more than it needed. Once the budget is restored, the node resumes it and it catches up, showing none of the notes Alice took back. It's not resumed twice within a day. It's never resumed after Kim's own Pause, whether of a community paused for room or of an active one. Her Resume brings it back.
- `db::community::tests::what_a_room_pause_needs_is_kept_only_for_a_pause_the_node_made`.
- `community_budget::tests::room_has_returned_at_a_quarter_more_than_was_needed`.

## Amendment (2026-12-16): a newcomer's way in

**Accepted 2026-12-16,** on [the scaling series](../testing/p12-hosting.md#the-scaling-series-50-100-and-250-subscribers-2026-12-15). The maintainer asked for the simplest correction that keeps the abuse protections. Nothing in it changes what a node takes from others or how much. The maintainer accepted it with three corrections from their review, made here:
- a referral that then introduces itself;
- the kept tries for first tries only;
- targeted tests on real nodes.

### Why

In 3 of the 4 runs at 250 subscribers, one newcomer had at most 1 peer at the end of its first day. Each joined through one contact, an earlier subscriber, and had no way in but that contact. The runs' saved records show what happened:

- **Capped, twice: deferred, then out of tries before the contact's day turned.** Kim joined 1.1 and 4.5 hours after her contact had taken its 8 introductions for the UTC day. Each of her introductions, an hour apart, was deferred. After 7 she could send no more until 24 hours after the first, but her contact's day turned 11.9 and 13.5 hours after she joined. Her referral asks met the same fate: answered empty, as she wasn't a reachable peer of her contact, 7 an hour apart, then none for the rest of the 24 hours.
- **Uncapped, once: taken, but not tried in time.** Her contact took her introduction, but it hadn't tried her when her 7 referral asks had all been answered empty, 6 hours later. Then she couldn't ask again within her first day. A node picks the potential peer it tries at random among up to 32, most of them leads that referrals brought.

The contact's bounds weren't short. On day 1 of the capped runs, subscribers took 437 and 416 introductions and turned 11 and 17 away as too many. What failed was the newcomer's retry schedule, which ran out before her contact's day turned, and her contact's order of tries.

### The change

1. **A newcomer's retries count by the UTC day.** Kim's introductions to one peer (at most 7), her unsuccessful referral asks of one peer (at most 7: the first ask and 6 retries), and her node's retries (at most 64) are counted in the UTC day, instead of a rolling 24 hours. That's the day her contact counts the 8 introductions it takes by. They stay an hour apart. So once her contact's day turns, she can introduce herself and ask again.
2. **Bob tries those who introduced themselves first.** In his round's place for a potential peer, the ones that introduced themselves or that his owner added as contacts, and haven't been tried yet, go first, oldest first. The rest go at random, as before. Of the node's 256 tries a UTC day, the last 8 are kept for these first tries. Every other try may use only 248: a referral's, and a second or third try of an introduction or a contact.
3. **A referral that introduces itself is an introduction.** Kim waits at Bob's as one of Carol's referrals, then introduces herself. She becomes an introduction, counted in Bob's 8 for the day as any introduction is, or turned away as too many once they came. Her tries stay as they were. Not tried yet, she's tried first. Tried already, she waits her day like any lead, so introducing herself again never gives her more tries.

### What doesn't change

- **Bob's bounds,** all of them:
  - 8 introductions a community a UTC day;
  - 32 potential peers a community and 1,024 on the node;
  - 3 tries a day apart, 256 tries a day on the node;
  - 30-day exclusions;
  - referrals only to his reachable peers, 8 a day, the same 8 all day.
- **An introduction is a lead,** never reachability, a partner or standing.
- **Kim's bounds:** 7 introductions to a peer and 7 unsuccessful asks of a peer a day, an hour apart. The change is only which day. Across a day's turn she can send up to 14 to one peer within 24 hours, against 7 before. A deferred introduction costs Bob one small answer on a connection her pull already opened.
- **A Sybil's introductions get nothing more.** At most 8 a day are taken, as before; they're tried sooner, not more often.

### Not chosen

- **More introductions a day at Bob, or an hourly allowance.** It moves the bound that slows identities entering his tables, and the runs show the 8 weren't short.
- **Referrals in answer to an introduction Bob defers.** He'd be telling nodes that aren't his reachable peers who his peers are, so a subscriber list could be read without serving anything.
- **An invitation from the contact's owner,** taken outside the 8. It's the strongest way in, but a new field in the subscribe link and in `introduce`, for the app and the protocol.

### Decided: a popular door goes to stage 9

Bob takes 8 introductions a community a day, whatever the demand. A newcomer whose only contact is a node many people join through still waits for Bob's next day, and with many such newcomers, days. That node might be:
- the founder's, behind a link many people follow;
- a popular member's;
- the endpoint a Discover entry gives.

The simulated worlds join each newcomer through a random earlier subscriber, so no node is the contact of more than a few, and they don't test it. The change above doesn't fix it.

**The maintainer's decision (2026-12-16): the community's administrators are its doors.** For [stage 9](../42-p12-build-plan.md#stage-9--founding-docs-21-e-22-adr-0052)'s founding and discovery:
- A community's public descriptor names several current contact endpoints of its administrators' nodes, so a newcomer finding the community has more than one way in.
- An administrator's node may have its own configurable allowance of introductions, and resources to match, apart from an ordinary subscriber's 8.
- That role grants no authority. An administrator's node passes newcomers on as any peer does, with the same checks. It decides nothing about anyone's subscription, standing or membership.

Nothing of it is built in stage 4.6. There's no temporary administrative subsystem; stage 9's real administrators carry it.

### Tests

- `introductions::tests::an_introduction_is_repeated_only_when_it_wasnt_taken`: due again as the next UTC day begins, not 24 hours after the first.
- `db::community_peers::tests`:
  - `a_reachable_peer_is_asked_again_after_an_unsuccessful_ask` and `referral_retries_are_bounded_on_the_node`: spent to the UTC day's end, asked again as the next begins.
  - `introduced_peers_and_contacts_are_tried_first`: an introduction and a contact before two referrals, oldest first, and no longer first once tried.
  - `the_days_last_tries_are_kept_for_introductions`: referrals stop at 248, introductions go on to 256, none past.
  - `only_first_tries_draw_on_the_kept_tries`: with the 248 spent, an introduction's second try waits and a new introduction's first goes.
  - `a_waiting_referral_that_introduces_itself_is_tried_first`: it's an introduction, tried first if not tried yet, its tries kept, counted in the day's 8. Past the 8 it stays a referral, and a reachable peer is only known.
  - `the_node_wide_bounds_hold`: with only referrals, 248.
- On real nodes on the simulated network:
  - `community_newcomer_door`: Kim joins through Alice's node after 8 others took its day's 8. Her 7 introductions are turned away and her node stops for the day. When the UTC day turns, her next introduction is taken, Alice's node reaches her, her next ask brings referrals, and she has 3 reachable peers other than Alice within 3 more rounds. Before the change, both her introductions and her asks stayed spent until midday.
  - `community_newcomer_first`: Jimmy's node holds 4 untried referrals. Kim introduces herself and is tried next, before any of them. Then Bob, one of the 4, introduces himself and is tried before the other 3.
- **Runs:** the runs at 250 in which a newcomer stayed short (seed 7, uncapped and capped), on the corrected code; then the measured run at 1,000 subscribers.

## Amendment (2026-12-15): the author's first spread removed, peer recovery kept

**Decided by the maintainer 2026-12-15,** on [the comparison at 100 subscribers](../testing/p12-hosting.md#the-comparison-at-100-subscribers-2026-12-14-and-15) and [the route's cost on a second seed](../testing/p12-hosting.md#what-the-route-correction-costs-on-a-second-seed-2026-12-14).

### Why

- **Uncapped, the author's first spread changed nothing.** With or without it, Alice's part of a post's copies, the time to reach 95% of the subscribers and the failed asks were the same, as at 50.
- **Capped at 20 Mbit/s, it traded delivery for Alice's part.** It lowered her part of a post's first-half-hour copies from 31% to 20%. But her posts took 21 minutes to reach 95% instead of 12, and failed asks went from 23–27 to 42–47 a subscriber a day. The extra refusals the corrected route costs under a cap landed at its share of her places.
- **Peer recovery and the author's help each lowered her part** without costing delivery or asks.

### The decisions

1. **The author's first spread is removed:** [item 4](#part-2-holders-announce-and-the-authors-first-spread), with [the maintainer's decision on it](#the-maintainers-decision-on-the-first-spread-2026-12-13). That removes the copy schedule, the fair share of the node's places for new files (that decision's point 3), and the time of each file's first post. Her node serves her new posts' files as it serves any.
2. **Holders announcing and peer recovery stay.** Peer recovery ([part 4](#part-4-recovery-sooner-a-variant-peer-recovery) of the second amendment of 2026-12-13) is on by default, part of ordinary distribution.
3. **The author's help stays an experiment** ([part 5](#part-5-the-authors-help-a-variant-part-e-as-an-experiment)), off by default, until the comparison at 250 subscribers is complete. Its future is decided then.

A holder's own first spread (item 5) is a separate variant. It's off by default and acts only with a per-file limit, so it isn't changed here.

### As built (2026-12-15)

- **Removed:** the author's schedule and share of places (`community_first_spread.rs`, the blob server in `store.rs`); the first posts' times (`community_first_posted`, dropped by a migration); `SimSettings::community_first_spread`; the counts of strangers' requests taken in her first spreads and refused in them, and the busy refusals' first-spread causes (`CommunityTraffic`, `Refusals`); `osp-hosting`'s `--no-first-spread` and its report's line; the node test `community_first_spread` and the unit tests of the schedule and the share.
- **The tests that turned it off** no longer do: `community_announce`, `community_announce_busy`, `community_author_assist`, `community_author_last`, `community_busy_author`, `community_hosting`, `community_short_waits`, `community_stalled_part`, `community_holder_spread`, and one in `community_copies`.
- **Peer recovery on:** `SimSettings::community_recover_early` is on by default. `osp-hosting`'s `--no-recover-early` turns it off for a control, replacing `--recover-early`.
- **Tests of recovery as first built** turn peer recovery off, each with a note why: `community_announce_recovery` and `community_author_last`, which test the 30 minutes, and `community_author_assist`, where only Bob's node has it. `community_recover_early` tests it on and off.
- **Kept:** a holder's own first spread, with its switch, counts and node test.

## Amendment (2026-12-13, second): the author last, and holders found sooner

**Proposed and decided 2026-12-13.** It comes from the [small worlds](../testing/p12-hosting.md#the-small-worlds-with-holders-announcing-2026-12-13) that tested [holders announce](#amendment-2026-12-13-holders-announce-inside-the-community): 23 runs at 50 subscribers, from main at 6eaf39b. The maintainer's [decisions](#the-maintainers-decisions-2026-12-13-second) on them are below, and their [answers](#the-maintainers-answers-2026-12-13-second) to its choices, which the parts follow. Parts 1 to 3 change stage 4 and are built first. Parts 4 to 6 are experiments for the runs to choose between: nothing in them is kept until the runs and the maintainer say so. Part E stays an experiment: nothing here commits the author's node to coordinating distribution for good.

### Why

What the small worlds showed, each world against the one without announcements. Every world then still sent 5% of the subscribers away each day.

- **Announcing works for asking.** Failed asks fell from 120 to 187 a subscriber a day to 30 to 50, and to 1 to 3 with the author's first spread as well. The other authors' posts reached 95% of the subscribers sooner: 9 minutes at the median, against 12.
- **But newcomers were turned away.** An announcement from an endpoint the receiving node doesn't know counts as an introduction (item 6), and a node takes 8 introductions a community a UTC day, from everyone together. Established subscribers announcing to nodes that didn't know them used those 8 up. Bob's were gone by hour 16; without announcements he took 6 all day. Kim joined through Bob at hour 21, and her introductions were refused as "too many" 14 times. Bob refers only to nodes he knows, so she got no referrals and had one peer: Bob. Every world with announcements missed the newcomers' mark (36 to 42 of 47 with 3 peers in their first day); every world without them met it (47). When two such contacts went away at hour 24, 4 newcomers whose only peer led through them got no records for 36 to 44 hours while online. That caused every slow post of the other authors, and every outage case missed.
- **Alice's node wasn't last.** Her own announcement makes her node an announced source at every node she tells, as taking an announcement doesn't check whether the sender is the file's author. A fetch then asks her among the holders, at random, not after them (item 8): 15 to 17% of her copies went that way. Recovery asks nothing about a file while a source of it is known, and her announcement counts as one. So for 24 hours, recovery never asks about her files at the nodes she told, though [as built](#as-built-recovery-and-notes-2026-12-13) says the authors' nodes don't count.
- **Most of her copies went to fetches that knew no other holder.** Of the copies Alice's node sent subscribers, 80 to 90% went to fetches offered no other known holder, and she was asked first for 85 to 98% of them (15% without announcements). Meanwhile 8 to 10 of the fetching node's peers held the file. No peer is asked at random for a new post's file, so a node knows a holder only if one of its peers picked it among 8, and recovery waits 30 minutes.
- **Her share didn't fall.** Her part of the file bytes rose from about 6% to 8% with the per-file limit, and from about 26% to 29% with none. In a world of 50, her first group is most of the world. With no limit and no announcements she already sent about 21 copies a post in its first half hour: every subscriber has the record within minutes, and only she holds the file.
- **The simulated world wasn't the one decided.** Each day 5% of the subscribers went away for 6 to 48 hours, though nodes are always on and a node offline is a fault (the maintainer, 2026-12-09). And no simulated node has an upload cap, so nothing but its places limits how fast it sends.

### The maintainer's decisions (2026-12-13, second)

1. **Ordinary distribution worlds keep every node online** from the time it joins, unless the scenario removes it on purpose. Outages, seeding then leaving, and the troll are tested as deliberate faults, in scenarios of their own. Every result and missed mark so far stays as it is, as run with the 5% a day away.
2. **Announcements mustn't keep newcomers from making peers,** whatever the uptime.
3. **The author's node is the fallback:** asked last, whatever it announced, claimed or had confirmed of its own file.
4. **Recovery sooner when only the author's node is known:** investigated, with recovery's own bounded `have` question to established peers, never random download attempts.
5. **Part E's changes as an experiment, not made permanent.** Approved for it: one named holder a file for the automatic distribution of new posts, keeping the 16 named a file a day and bounded rates of asking and retrying; download endpoints for automatic distribution apart from deliberate viewing, with what that does to privacy written down; prompt hosting notifications for automatic distribution; checks in order of need; and asking the author's node who holds a file before asking it for the file. The author's node stays the fallback, and no referral may make anyone wait indefinitely.
6. **Peer recovery and the author's help are compared,** apart and together, before part E's future is decided.
7. **Finite upload in the simulator:** investigated, with unlimited upload kept as a control. Physical upload capacity is one thing; an artificial per-file copy limit is another.
8. **The aim:** to show that the author's part falls as the community gets copies and learns where they are, with no artificial copy limits and no permanent coordination by the author.

### Part 1: unknown senders' announcements are dropped

Item 6 changes. An announcement from an endpoint that isn't one of Kim's node's established peers in the community is dropped and counted, as an unbound one is. It's no longer an introduction and spends none of the introductions' 8 a day. A subscriber that wants to be Kim's peer introduces itself as any does (§4.2); announcing gives it nothing. The rest of item 6 stands.

*Not chosen:* an allowance of their own for announcements from unknown senders. It would keep a way in that nobody needs, as every subscriber already introduces itself, and add a number to tune.

### Part 2: the authors' nodes last

Item 8 changes. A fetch offers the nodes of the file's authors after every other source, whatever it has heard of them for that file: an announcement, a claim or a copy it confirmed doesn't put an author's node among the peers. Alice's announcement still brings her post forward at the nodes she tells, but they ask her node for the file only after every other source they know. For other authors' files her node is a peer like any. Recovery counts no author's node as a known source, as built was meant to.

### Part 3: worlds without routine outages

Every ordinary world (part 1's, part 8's small worlds and any new one) keeps every node online from the time it joins. So does the standing simulator's ([ADR 0048](0048-community-standing-and-sponsorship.md) §5.6), which sent 10% of each community's members away a day (answer 5): online, dedicated nodes are the baseline throughout OSP. The marks keep their clauses for nodes away, which only the fault scenarios use now. The earlier worlds' results and missed marks stay as they ran. Made a permanent assumption for every stage on 2026-12-20 ([ADR 0006](0006-desktop-first-always-on-node.md#amendment-2026-12-20-continuous-operation-is-a-permanent-assumption)).

### Part 4: recovery sooner, a variant (peer recovery)

When a wanted new post's file has no known source but its authors' nodes, Kim's node asks a peer before it asks the author's node.

- **Due at once.** A file is due recovery's question as soon as the node wants it and knows no source of it but its authors' nodes, rather than 30 minutes after its record came. This happens once a file (answer 2); if it's still due later, the 30 minutes apply as now. It's asked more often only if the runs show the once is worth it and not enough.
- **Asked as recovery asks.** After the round's pulls, one question a round, to a reachable peer that answered a pull that round, from the community media endpoint, naming up to 8 files due. A peer is asked about a file at most 3 times, 2 hours apart. A peer that holds a file becomes an announced source. One that doesn't notes the question and, if it comes to hold the file, tells Kim first (item 9).
- **No wait.** Recovery's question goes before the round's fetches. In the same round, a peer that said yes is asked for the file, and the author's node after it. With no yes, the author's node is asked, as now. The question waits only for its answer, as any community question does.
- **No failed source again.** A peer that said yes and then couldn't send the file is held to the evidence against sources, as any is: it's left out of that file's fetches until it claims the file again.
- **Cost:** at most one question a round, which recovery already allows.
- **What it reveals:** what recovery reveals now. Kim's node subscribes and lacks a new post's file.
- **A switch,** off by default: `SimSettings::community_recover_early`.

### Part 5: the author's help, a variant (part E as an experiment)

Alice's node names a checked holder to a node that would otherwise ask her for the file, so that node asks the holder first and Alice after. This uses part E's messages and checks, with the changes below, and only for the automatic distribution of new posts' files.

- **Download endpoints of its own.** A node's automatic distribution (its pulls of records and its fetches of new posts' files for a community) leases viewing endpoints for that alone. A file its owner opened, an older file she asked for, and her private viewing go through others.
- **Prompt notifications.** A hosting notification for a new post's file that came by automatic distribution goes at once, not after a random wait of up to an hour. Every other notification keeps its wait.
- **Checks in order of need: 3 first, then 16.** Alice's node spends its 60 checks an hour first on announcers of her new posts' files that have fewer than 3 checked holders, the newest posts first. Once every new post's file has 3, it checks announcers of those with fewer than the 16 it may name a file a day, again the newest first. Then it checks as now.
- **Asking before the author.** When a fetch of a new post's file would go to its authors' nodes alone, Kim's node first asks the author's node `who_hosts`, from its media endpoint. With part 4 on too, it asks only once recovery's question has found no holder. After a busy answer for the file it asks again at once, rather than after the busy delay. It asks at most 2 questions about a file a day, a round apart at least, and at most 4 a round, as now. An answer that names nobody counts toward the 2 (answer 3).
- **One name.** For a new post's file, the answer names one holder whose check passed, from that file's set of at most 16 for the day. Names for new posts' files don't count against the 8 a day to one asker. The 16 a file a day stay the limit on what any number of askers can learn.
- **Not the same failed name again.** Alice's node keeps, for the day, whom it named to each asker for each file. A second answer to the same asker about the same file names another checked holder, or nobody if the day's set has no other. At Kim's node a named holder that couldn't send the file is held to the evidence against sources: it isn't offered for that file again until it claims it. So a name that failed is never offered twice, and neither node needs to tell the other that it failed.
- **No wait.** The named holder goes before the author's node in the same fetch. If it can't send the file, the author's node is asked next. A name never makes a file wait.
- **A switch,** off by default: `SimSettings::community_author_assist`. Part E's other settings are as built.

**What it does to privacy.** The random wait before a hosting notification blurs a link. Right after Kim's node fetches a file from Alice's through a viewing endpoint, a notification from Kim's media endpoint, which her public ID bound, lets Alice's node guess which viewing endpoint was Kim's. Through it, Alice's node can see what else that endpoint fetched from her in its life, up to an hour. A prompt notification makes that guess easy.

With automatic distribution on endpoints of its own, the viewing endpoint it points to fetched only records and new posts' files. Every subscriber's node fetches those on its own, and Kim's node announces each new file at once to 8 of its peers anyway. So Alice's node learns that Kim's node subscribes, and when it took her new post's file. It doesn't learn which files Kim opened, the older files she asked for, or her private viewing, which go through other endpoints. The relay, which sees one address behind all of a node's endpoints, could link them before and still can ([ADR 0024](0024-watching-found-posts-without-your-identity.md)).

**What can still be linked,** with the endpoints apart (the maintainer asked that it be written down). The boundary kept is that a notification, prompt or not, points only to an endpoint that fetched what every subscriber's node fetches on its own.

- **Timing across endpoints.** If Kim opens an older file of Alice's soon after her node's automatic fetch, Alice's node sees two viewing endpoints fetch from it close together. In a small community, or at a quiet hour, it may guess they're one node's. That's so today for any two of a node's endpoints. Prompt notifications don't change it, as they point only to the automatic one.
- **One automatic endpoint's life.** A viewing endpoint takes new requests for 10 minutes and lives an hour at most. Within that, Alice's node links all the records and new posts' files it fetched from her to Kim's node: what Kim's node fetches anyway as a subscriber, and announces to 8 of its peers.
- **The relay URL.** A viewing endpoint uses its node's home relay. On a relay few nodes use, that narrows whose it is, as ADR 0024 says.
- **The relay and anyone watching traffic** can link a node's endpoints, as before.

None of these shows Alice's node which of her files Kim opened, beyond what timing suggests, or anything of Kim's private viewing.

The other cost is the one the maintainer named on 2026-12-13 ([answer 2](#the-maintainers-answers-2026-12-13)): Alice's node keeps a checked list of who holds her new posts, which moves distribution back towards its author. That's why it's an experiment, kept only if the runs show it's worth it beyond part 4 alone.

### Part 6: finite upload in the simulator

**What there is.** A node with `serving.max_upload_mbps` set paces what it sends to that rate and sizes its places for large transfers from it, 2 to 8. With none set, it sizes them from the speed it measures. The simulated nodes run with none, and on one machine's loopback they measure the most, so each has 8 places and nothing paced. The test clock is the system clock plus an offset moved at each round's start, so within a round a paced transfer takes as long on the test clock as it does in real time.

**Upload alone wouldn't show.** The simulated files are 256 KiB. At 20 Mbit/s a copy takes about 0.1 seconds, so a node could send about 1,700 in a round. A cap matters only with files of a realistic size too.

**For the runs,** as the maintainer answered (answer 4):

- **Switches.** `--upload-mbps N` sets every node's `serving.max_upload_mbps`, Alice's included: her node has the same upload as everyone's. `--file-mib M` sets the size of the files posted. Each node's budget grows with the file size, so it holds as many files as now. Unlimited upload, as now, is the control.
- **Starting values:** 20 Mbit/s up, a home connection's, and files of 4 MiB, a photo's size. A copy then takes about 1.7 seconds, and a node sends about 35 a minute through all its places together.
- **Larger media, once.** A focused trial with files of 32 MiB stands for larger media: a copy takes about 13 seconds at 20 Mbit/s. It runs announcing alone and the variants the comparison keeps, capped and not, and doesn't repeat the rest of the suite.
- **Like with like.** A capped run and its uncapped control have the same file size, the same workload and the same seed. Only the upload differs.
- **Checked before it's trusted.** The simulator caps every node's wait for a peer at 1 second, piece checks included, and a holder busy pacing other transfers could miss it. Before any result with the cap counts, a trial shows how the simulator's timeouts behave with paced transfers: a node test that a holder sending at its cap still answers a piece check and a `have` question within the wait, and the trial's counts of checks and fetches timed out against a peer online. They must stay near zero, or the wait is raised for those questions first. Bytes on disk and the run's real time grow with the file size, so a trial sizes a run first.
- **Not modelled:** latency, loss and download limits.

### Testing (the second amendment of 2026-12-13)

**Node tests,** each failing without its change:

- A newcomer's introduction is taken while announcements from endpoints the node doesn't know are dropped (part 1).
- Alice's node is asked after a holder, though she announced the file and Kim's node confirmed her copy. Recovery asks about a file whose only known source is Alice's node (part 2).
- Part 4: a file whose only source is Alice's node is asked about in the round it's wanted. The peer that said yes sends it and Alice's node isn't asked. With no yes, Alice's node sends it in that round. The question is brought forward once.
- Part 5: a notification for an automatic fetch goes at once and one for an opened file waits, and the two fetches used different viewing endpoints. Alice's node checks the newest post's announcer first, and a file with fewer than 3 checked holders before one with 3. Kim's node asks `who_hosts` before the author's node and gets one name. A name that fails falls to Alice's node in the same fetch, and the next answer names another holder or none; an empty answer counts toward the 2.
- Part 6: a node with a cap sends at its rate, and while it does, still answers a piece check and a `have` question within the simulator's wait.

**Runs.** Every node online, no per-file limit (real nodes' default), the author's first spread as built unless said, and parts 1 and 2 in all:

1. **The small world at 50,** once each: to check that parts 1 to 3 fix what they should (the newcomers' mark, the slow posts) and that the variants run.
2. **The comparison,** on one seed with the same workload: announcing alone, with peer recovery (part 4), with the author's help (part 5), and with both, at 100 subscribers; then announcing alone and the variants that do better at 250, so each kept has three sizes with the small world's 50. Each with unlimited upload and, once part 6 is built and its timeouts checked, with the cap. Beside them: a world without announcements, for reference, and announcing alone without the author's first spread, with no per-file limit either, to show whether the first spread's fair share of places is still needed.
3. **Larger media:** the focused trial of 32 MiB files (part 6).
4. **The fault scenarios** (Alice's outage, seeding then leaving, the troll) on the one or two the comparison picks.

**What's measured,** for each world:

- **Delivery:** of the files subscribers wanted, how many they got, and the newcomers' mark.
- **Time:** to half and to 95% of the subscribers, for each post.
- **Bytes:** the file bytes all nodes sent, and Alice's part of them.
- **Requests:** asks for files and failed asks, `have` questions, `who_hosts` questions and names given, and piece checks, each a subscriber a day.
- **Alice's part at each stage of a post's life:** her copies and her part of its copies in the first half hour, to 3 hours (the first spread), to a day, and after; and, with the author's help, before and after the post's file has 3 checked holders, then 16.
- **Where her copies went:** how many went to fetches that knew another holder, through recovery or a name.
- **The variants' own:** recovery's questions brought forward and their answers; `who_hosts` asked before the author's node, the names given, and what came of them.

**What decides,** read against the aim (decision 8), as the maintainer put it: Alice's number of copies needn't fall as the community grows. Her part of the community's distribution must fall, and her upload must grow much more slowly than all the community's. So the comparison looks at how Alice's bytes and part change from 50 to 100 to 250 subscribers, at each stage of a post's life, beside delivery, time, bytes and requests. A variant is kept only if it does that better than announcing alone without costing delivery, time or many more requests.

### The maintainer's answers (2026-12-13, second)

1. **Unknown senders' announcements are dropped,** with no allowance of their own (part 1).
2. **Recovery's question is brought forward once a file** at first, and measured before it's asked more often (part 4).
3. **The author's help's bounds are accepted** for the experiment: 2 `who_hosts` about a file a day, a round apart at least; one named holder an answer; the 16 named a file a day kept; names for new posts' automatic distribution outside the 8 a day. An empty answer counts toward the 2 (part 5).
4. **20 Mbit/s and 4 MiB,** and Alice's node has the same upload as everyone's. A focused trial with 32 MiB files stands for larger media, without repeating the whole suite. A capped run and its uncapped control keep the same file sizes and workload (part 6).
5. **The standing simulator loses its routine absences too.** Online, dedicated nodes are the baseline throughout OSP; offline nodes belong in fault scenarios, introduced on purpose. Every result so far is kept (part 3).

### The maintainer's clarifications (2026-12-13, second)

- **3 checked holders first.** The author's help brings each new file to 3 checked holders before it goes on towards 16 (part 5).
- **No failed source again.** A failed referral mustn't send the asker to the same known failed source again and again (parts 4 and 5).
- **Timeouts checked first.** The simulator's timeouts are checked with paced transfers before its results with a cap are trusted (part 6).
- **Without the first spread too.** A world without the author's first spread, with per-file limits off, shows whether its remaining limits on her places are needed (testing).
- **The endpoints' privacy boundaries are kept,** and what can still be correlated is written down (part 5).
- **Success at scale is a falling part, not a falling number.** Alice's copies needn't fall as the community grows. Her part must, and her upload must grow much more slowly than the community's distribution. It's measured with delivery, time, bytes, requests and her part at each stage of a post's life (testing).
- **Part E stays an experiment.** No permanent coordination by the author is decided.

### Order of work

The corrections first: parts 1 to 3, with their node tests, in one change, then the small world at 50 on it. Then part 4, then part 5, each behind its switch. Then part 6, its timeouts checked and a run sized; then the comparison, overnight; then the 32 MiB trial. Each comes in its own PR. Added 2026-12-14: the correction of the route community files are fetched by, with its small world, comes before the comparison ([as built: the author's help](#as-built-the-authors-help-part-5-2026-12-14)).

### As built: the corrections (2026-12-13, second)

**Part 1.** Kim's node drops an announcement from an endpoint that isn't one of its reachable peers in the community and counts it as from an unknown sender. It no longer takes it as an introduction, so it spends none of the 8 a day.

**Part 2.** A file's authors' nodes are the media endpoints their newest profiles held name (`Core::blob_author_endpoints`).

- **The fetch** takes them out of the peers ready before it ranks them. So they come only as the authors' tier, after every peer and every named host, whatever was heard of them for the file. That tier is as built before.
- **Recovery** counts none of them a known holder. Found in building: its one question a round could also go to the author's node, if that was the first peer pulled, and her yes would find nobody new. So it isn't put to an author's node about her own files.
- **Her announcement** of her own file is still taken, and still brings her post forward, but it's no new source: it doesn't end the file's wait for a busy source.
- **Unchanged:** whether a file may be fetched now still counts her node, as a source that can send it.

**Part 3.** Part 1's world and part 8's small worlds (`osp-sim`'s `growth`, which `fails` runs) no longer send 5% of the subscribers away a day, and the standing simulator's part 1 no longer sends 10% of each community away. Alice's outage, seeding then leaving, the troll, and the fault worlds of `faults` and `grid` are as they were. Without the absences' draws, a seed's later draws differ from before, so a world before and after isn't the same workload: each comparison has its own control.

**Node tests.**

- `community_announce_admission`: 8 strangers' announcements, then a newcomer's introduction, which is taken.
- `community_author_last`: Kim's node fetches 8 files Bob's and Alice's nodes both announced. It asks Bob's node first for each, with Alice's offered after it as the author's and never asked. Then a file only Alice's announcement reached Kim's node about, with her node busy: 30 minutes on, recovery asks Bob's node, not hers, and the file comes from Bob's.
- `community_announce`: changed where Alice's node is now offered as the author's.

Both new tests fail without the change.

### As built: peer recovery, part 4 (2026-12-14)

Behind `SimSettings::community_recover_early`, off by default; `osp-hosting`'s `--recover-early` turns it on for a run. On by default since 2026-12-15 ([amendment](#amendment-2026-12-15-the-authors-first-spread-removed-peer-recovery-kept)), with `--no-recover-early` for a control.

- **Due at once, the first time.** A wanted new post's file with no known source but its authors' nodes and no named host is due recovery's question in the round its record came, as long as no peer has been asked about it yet (`community_recovery_asks` has no row for it). Once one has, the file is due only 30 minutes after its record came, as before. The rows last as long as a post is new, so the once holds for the file's whole time as a new post.
- **Asked as recovery asks.** The same question, after the round's pulls and before its fetches, to the first peer pulled that may be asked about the file and isn't its author's node, naming up to 8 files due, the newest first. A yes makes the peer an announced source, so the round's fetch asks it before the author's node.
- **Counted apart:** questions that named a file brought forward, those files, and those the peer said it holds (`recovery_early`, `recovery_early_files`, `recovery_early_held`). `osp-hosting`'s report gives them when the switch is on.

**Node test.** `community_recover_early`: Alice's, Bob's, Dan's and Kim's nodes, only Kim's with the switch on. Kim's node misses Bob's and Dan's announcements of a; back, its first round asks Bob or Dan, and a comes from the one that said yes, with Alice's node, online, not asked. b, held by nobody else, is asked about and comes from Alice's node in the same round. c, which Bob's and Dan's nodes let go, with Alice's node away: asked about at once, not again 10 minutes later, and again once 30 minutes have passed since its record came. It fails with the switch off, and with the question brought forward every round instead of once.

### As built: the author's help, part 5 (2026-12-14)

Behind `SimSettings::community_author_assist`, off by default; `osp-hosting`'s `--author-assist` turns it on for a run. It covers new posts' files (published within `community_new_for`) that a node wants by automatic distribution, not those its owner opened or a first fill picked. Part E's other rules stay as built, for every other file.

- **Checks in order of need.** Alice's node spends its piece checks (4 a round, 60 an hour, as before) first on announcers of new posts' files with fewer than 3 checked holders, then on those with fewer than 16, the newest post first in each, then on the rest, the oldest announced first, as before.
- **Asking before the author.** When a fetch of such a file would go to its authors' nodes alone (no peer known to hold it, no host named), Kim's node first asks the first of them `who_hosts`, from its media endpoint, and a name it gets goes before them in the same fetch. It asks at most 2 about a file in a day from the first, at least half a round apart (90 seconds, as one round's fetches can start later in it than the next round's), and at most 4 a round, as part E did. An answer naming nobody, a busy answer and no answer each count. With peer recovery on too, it asks only once recovery has asked a peer about the file. Each ask is kept in `community_assist_asks`. Part E's `who_hosts` after a busy author isn't made due for these files, so they get no third ask.
- **Asked at once after busy.** A file no peer is known to hold, whose authors' nodes are waited for as busy, is still picked for a fetch if a `who_hosts` about it may go then, rather than after the busy delay. A file with another known source waited for as busy waits for it, as before, and isn't asked about. When Alice's node answers, its busy wait at Kim's node ends, as any answer not busy ends one, so it's asked for the file after the name in the same fetch. If no answer comes, or a busy one, and every source is still waited for, the fetch asks nobody.
- **One name, never the same one twice.** Alice's node answers `who_hosts` about such a file with one checked holder: the first, in this asker's order for the day, of the file's set of at most 16 for the day that it hasn't named to this asker about this file that day. These names don't count against the asker's 8 a day. It keeps whom it named to which asker about which file, for the day, in memory, for at most 16,384 askers and files together; past that, a new one is named nobody that day. At Kim's node a name that fails is held to the evidence against sources, as any source is. Unlike part E's answer, an answer here doesn't end a named host's wait or lift a failed file.
- **Prompt notifications.** Kim's node's hosting notification of such a file goes at once: it's due as it's kept, and goes in the node's next round. A file the owner opened, or one already held, waits up to an hour, as before.
- **Counted:** `CommunityDiag::assist`. At authors' nodes: checks by need, answers, answers with no checked holder, names given, and names other than the asker had before, and answers naming nobody as every holder had been named to that asker or the record was full. At the asking nodes: asks, answers, empty answers, names received, failures, and asks not made by each limit. Also counted: notifications queued to go at once. `osp-hosting`'s report gives them when the switch is on; what came of the names is the named tier's attempts, part E's names included.

**Not built here: download endpoints of their own.** Part 5 has automatic distribution lease viewing endpoints of its own, apart from deliberate viewing, and its privacy section reasons from that. Building part 5 found that the premise doesn't hold. As built, a community's record pulls go through viewing endpoints, but its file downloads, automatic or opened, go through the store's connections from the node's media endpoint, whose binding the owner's public ID signed. So a holder that sends Kim's node a file can tell it's hers, whatever the notification's timing. This is read from the code (the store's pool is built on the media endpoint; community fetches pass no pool of their own); no test shows it yet. Several passages of this ADR say otherwise: the hosting notifications of 2026-12-10, "a private cache isn't hosting", the 2026-12-13 amendment's privacy notes, part 5's privacy section, and the `community_hosting` module's header until this change. Section 4.4's as built (2026-12-03) says rightly that piece checks go from the media endpoint, "as a fetch does". The maintainer decided on 2026-12-14 that the rest of part 5 goes ahead without it, and that the route is fixed as a stage 4 correction of its own: automatic and owner-opened fetches on viewing endpoints apart, with a small world to check what it costs, before the comparison at 100. Until then, part 5's prompt notifications show nothing a fetch didn't already show. Built since: [the route community files are fetched by](#as-built-the-route-community-files-are-fetched-by-2026-12-14).

**Node test.** `community_author_assist`: Alice's, Bob's, Dan's and Kim's nodes, all with the author's help, Bob's with peer recovery too, Alice's sending one copy of a file an hour. Bob's node, with no peer but Alice's to ask, fetches a from her node without asking who holds it, and its notification goes in its next round; Alice's node checks Bob's copy as one with fewer than 3 checked holders. Dan's node, which missed the announcements, is named Bob's node and fetches a from it, with Alice's node not asked. Kim's node, with Bob's and Dan's away, is named one of them, can't reach it, and asks Alice's node in the same fetch, which is busy; 2 minutes later, still within its busy wait, it asks again at once and is named the other; then its 2 for the day are used. For b, which Alice's node has no checked holder of, two empty answers use the 2. An hour later its automatic fetches' notifications go in the next round, and c, which Kim opened, is asked about by nobody first and its notification isn't one to go at once. It fails with the same name given twice, with prompt notifications off, without the wait for recovery, and without picking a file waiting for a busy author (which is how that last rule was found). The order of need is checked in `db::community_hosting`'s tests: two new files with fewer than 3 the newest first, then one with fewer than 16, then the rest; that test fails with the newest last.

### As built: finite upload in the simulator, part 6 (2026-12-14)

- **Switches.** `osp-hosting growth` and `fails` take `--upload-mbps N`, which sets every node's `serving.max_upload_mbps`, Alice's included, and `--file-mib M`, each file's size. Unset, there's no cap and files are 256 KiB, as before. A run's reports name both ("Media").
- **Budgets for the size.** A subscriber's community budget is the 11 MB it had, which holds about 40 files of 256 KiB with the records, plus room for 40 files of the larger size: 161 MB at 4 MiB. Alice's 1,024 MB grows in proportion to the size: 16 GiB at 4 MiB, which only bounds her own files. Part 8's authors and Tom get a subscriber's budget, as before.
- **The harness's sampling node** waits 10 seconds for a copy, as before, or with a cap 4 times a copy's time at it if that's longer: 13.4 seconds for 4 MiB at 20 Mbit/s.

**Node test.** `community_upload_cap`: Bob's node sends at most 20 Mbit/s and sends 3 copies of a 4 MiB file to Dan's, Jimmy's and Kim's nodes together. Meanwhile Alice's node checks a piece of Bob's copy, which passes, and a stranger's `have` to Bob's node is answered, in 185 ms here; the simulator waits 1 second for both. Bob's node sent 12 MiB in 5.5 seconds, 18.3 Mbit/s. With Bob's node uncapped it sent the same in 1.2 seconds, 86 Mbit/s, and the test fails.

**A first trial.** 8 subscribers, one day, `fails` as is, capped at 20 Mbit/s with files of 4 MiB, on a debug build. No fetch and no connection timed out against a node online; the authors' nodes checked 221 announced copies, all passed, none deferred as out of reach or busy; 30 fetches ended with a source busy and nothing sent. It took 8.4 minutes and 1.1 GB on disk. A trial on the release build at 50 subscribers sizes the comparison's runs before they start.

### As built: the route community files are fetched by (2026-12-14)

The correction the maintainer decided on 2026-12-14 ([not built in part 5](#as-built-the-authors-help-part-5-2026-12-14)). A node fetches community files from viewing endpoints, never from its media endpoint, whose binding its owner's public ID signed. The passages that said community downloads go through viewing endpoints now describe what the code does.

- **Two kinds of viewing endpoint.** For automatic distribution (new posts' files, and a newcomer's fill), each attempt from a node leases the viewing endpoint that this node's pulls and `have` questions to that node use (`ViewingFor::Peer`). So the node sending sees one endpoint doing only what every subscriber's node does on its own. For a file the owner opened, the attempt leases an endpoint for opened files from that node (`ViewingFor::Opened`), which nothing automatic uses. Private viewing keeps its own (`ViewingFor::Author`). As before, an endpoint takes new requests for 10 minutes and lives an hour at most.
- **One at a time, held while the attempt lasts.**
  - A fetch asks its sources one at a time, so it holds one endpoint at once. A node fetches at most 2 community files at once, so its community fetches hold at most 2 of its 4 viewing endpoints. Pulls, `have` questions and private viewing share the rest.
  - If all 4 are in use, an attempt waits for one to be free, within the download's deadline.
  - If none is free in time, or none can be made, the source isn't tried and counts against no one, as when the node's own connections are at their limit.
- **Still the node's own work.** What comes is noted as before: the sources that sent it are confirmed holders and partners (§4.2), and its events are kept. As before, only private viewing and fetches through carriers aren't noted.
- **What the node sending no longer sees.** It can't tell that a fetch is Kim's, unless timing or a prompt hosting notification (part 5) suggests it, and then only of the automatic endpoint. Some things still go from the media endpoint, as they must carry its binding: piece checks (§4.4), announcements, recovery questions, `who_hosts` and hosting notifications.
- **A change for followers.** The node serving can no longer tell that a fetch of a community file comes from one of its owner's followers. So followers' fetches are held to the copies of a file an hour, and take strangers' places, as any subscriber's do. No simulated subscriber follows anyone, so runs don't change for this.
- **Counted:** `CommunityDiag::route`, with these counts:
  - endpoints leased, by kind
  - leases that waited, and how long
  - endpoints that couldn't be made
  - viewing endpoints made

  Connections opened by viewing endpoints' downloads now count with the store's own (`connects`), private viewing's included.
- **The control.** `SimSettings::community_fetch_from_media` (`osp-hosting --fetch-from-media`) fetches from the media endpoint as before. Only the small world that checks the cost turns it on. Reports name the route, and runs saved before this change are read as fetched from the media endpoint.

**Tests.** The store's `a_leased_route_connects_from_a_viewing_endpoint_of_its_kind` checks:
- The node sending sees the viewing endpoint leased, never the fetching node's own.
- Automatic and opened fetches come from two different keys.
- With no endpoint to be had, the source isn't tried and nothing connects.

It fails when the lease is ignored.

The node test `community_fetch_route` checks:
- Kim's node fetches a new post's file through automatic distribution's viewing endpoint, and Alice's node is noted as having sent it.
- A file Kim opened comes through an endpoint made for opened files.
- Dan's node, with the control on, leases none.

It fails when an opened file takes the automatic kind, and when a leased fetch isn't noted.

## Amendment (2026-12-13): holders announce, inside the community

**Decided by the maintainer on 2026-12-13.** Not built yet. It comes from part 1's two runs on 441f0d3, after the bound, read with the maintainer, who added an outside review's suggestions. The maintainer's [decisions](#the-maintainers-decisions-2026-12-13), [review](#the-maintainers-review-2026-12-13), [answers](#the-maintainers-answers-2026-12-13) and [clarifications](#the-maintainers-clarifications-2026-12-13) of the same day are all in this version. Part 1 is the principle; part 2 is the change it brings to stage 4. The numbers in part 2 are starting values for the small worlds to choose, as before.

### Why

In part 1's runs after the bound (seeds 101 and 201, 1,000 subscribers, 6 days), subscribers fetch new posts' files almost blind.

- **Records arrive at once; knowledge of who holds a file doesn't.** A new post's record reached the subscribers by the end of the hour it was posted: the median and the 90th percentile, both seeds, every day. A subscriber's node first knew of a holder of the file 34 to 40 hours after the post (the median, days 2 to 4, of those that ever did), long after it had fetched the file, at 1 to 2 hours.
- **So a fetch asks peers picked at random.** On day 3, 975 of 198,609 fetches (seed 101) and 961 of 179,634 (seed 201) started knowing any holder. The rest asked up to 3 peers picked at random: 468,019 and 411,941 such asks. 84% and 81% of them were answered "not held", and 5 to 6% sent the file. That's 350 to 410 asks a subscriber a day to learn who doesn't have a file.
- **The cause.** The source order of [2026-12-07](#44-scarcity-first) asks first the peers whose copy was confirmed, or that claimed the file in a `have` answer. Those answers came from the hourly survey of copies, which [2026-12-10](#amendment-2026-12-10-ordinary-distribution-now-preservation-later) removed with the counting. Nothing replaced what it told a node, so asking at random became the way to find a source.
- **The hosts the author's node names don't fill the gap.** In 6 days it gave 538 and 561 names, in about 24,000 answers to `who_hosts`. A [hosting notification](#hosting-notifications) goes up to an hour after the copy came. Alice's node names only announcers it has piece-checked: at most 60 checks an hour, the oldest first, against about 1,000 notifications an hour. And Kim's node asks about a file once a day. So in a file's first hours the answer is almost always empty. Named hosts are also asked after the random peers: a placement made in building part E, with no reason recorded.
- **The first hour is slow.** An hour after a post, the median file was held by 16% and 12% of the subscribers online for it, against 53% and 46% on 577699d. By hour 3: 89% and 94%, against 98% and 95%. The 6-hour mark held for 50 and 55 of 59 files, against 50 and 44. A likely part of the first hour's delay, not shown: Alice's node is every file's author and only known source, all 32 of its places for strangers were taken about 15,000 times a day, and since [2026-12-12](#as-built-a-busy-source-left-out) a file waits out a busy known source's delay.

### Part 1: the community is the first distribution network

A community is a social structure, and it's the network that distributes what its members post. Kim subscribes because she shares an interest. Her node pulls the community's records from its peers, works for them and earns standing. Those relationships come from taking part, not from anyone assigning them, and they're the routes new content takes.

- **Content spreads inside the community first.** Alice posts. The subscribers' nodes take the post and fetch its file, and each becomes a source. Alice's part shrinks as they do. Subscribing already means taking part in this distribution, and being discoverable as a holder inside the community, not outside it ([2026-12-10](#who-can-be-named-as-a-holder)).
- **Push the knowledge, request the content, pull to catch up.** A node that comes to hold a file tells some of its peers. A node that needs the file, and has room for it, asks a source it has heard of. Records still come by pull, which brings them within the hour, and pulling is how a node that missed something catches up.
- **Knowledge comes from those who have the file.** A node learns where a file is from the nodes that hold it, not by asking around who doesn't.
- **Local, bounded and passing.** What a node hears of another's copy is a hint for choosing sources. It goes one hop, expires, and is never passed on or counted. It earns nothing: only work requested, needed, delivered and checked earns standing ([ADR 0048](0048-community-standing-and-sponsorship.md)).
- **Not brought back:** the survey of copies, polling catalogues, the claim hold, counting copies against a target, an index of where files are, and any part for the founder or administrators in ordinary distribution.
- **Privacy is a boundary around each activity, not an obstacle to cooperating.** What a community's nodes know of each other's copies stays inside that community, and so does what its members open.
- **Later, not in stage 4.** Someone who hasn't subscribed gets a post's file through community nodes that choose to serve the public, and is given a source rather than left to guess. Nodes in several communities link them through overlapping memberships, without carrying one community's peer knowledge into another. Both belong to the discovery stages.

### Part 2: holders announce, and the author's first spread

1. **Becoming a holder is the only trigger.** When Kim's node comes to hold a new post's file for a community, whole and checked (fetched, or already held for another of her communities), it announces it once to up to 8 of its reachable peers there, at random. It leaves out any peer it knows holds the file: one that announced it, or whose copy it confirmed. Peers whose question about the file it noted come first (item 9), within the 8: if more than 8 asked, the 8 that asked last. Files that came in the same round go in one message a peer. Nothing else makes a node announce: not receiving an announcement, not serving the file, not a pull. It never announces the same file again.
2. **Only new posts' files.** A file counts while its post is new (7 days, as now). Every subscriber's node fetches those on its own, so holding one says nothing of what Kim opened. Files she opened that aren't new posts' files, her first fill's older files and her private cache are never announced: they could tell what she watched. One leak remains: if she opens a new post before her node fetches it, her node announces it a little earlier.

   **What announcing and asking reveal.** Both go from Kim's community media endpoint, whose binding her public ID signed ([ADR 0014](0014-finding-people-and-private-messages.md)), so the peer that receives one knows it comes from her public identity, and the relay sees the address behind the endpoint ([ADR 0024](0024-watching-found-posts-without-your-identity.md)). It tells that peer that her node subscribes to the community and, at that moment, holds or lacks a new post's file. Keeping to new posts' files keeps it from telling what she opened. It isn't anonymous, and nothing here promises more than the protocol gives. An announcement goes as soon as the copy is kept, with no random wait as a [hosting notification](#hosting-notifications) has. The node that sent her the copy is a known holder and isn't told, but nodes that compare what they saw can still link the viewing endpoint that fetched it to the announcement that followed.
3. **The author's announcements.** When Alice posts, her node announces the post's files once, to all its reachable peers in the community, up to 64. Announcements are cheap next to the files. She counts no copies and keeps no list of holders.
4. **The author's first spread.** For a file she has just posted, Alice's node sends as many copies as its upload allows, not 3 an hour, then cuts back over time as the community takes over.
   - **What it may use.** Only what her node already has for serving: the places for large transfers that her upload cap gives (`serving.max_upload_mbps`), or her measured upload speed if she set none, and of those, the half for strangers. Files in their first spread take at most half of those places together, shared evenly among them. The rest stay for her other files, her other communities and everything else. Her followers and devices are served as now, and the limit on transfers to any one node stays.
   - **Cutting back over time.** For the first 30 minutes after her node first published the file, only the places limit it. Then it may send at most 64 whole copies an hour, halved every 30 minutes until that reaches the ordinary per-file limit (3 an hour in 4.6's runs), 3 hours after posting. From then on it's an ordinary file. It never falls below the ordinary limit, so a schedule that ends too soon only brings back today's behaviour early.
   - **Nothing she's told cuts it short:** not an announcement, a claim, a hosting notification or the copies she sent herself. None of them shows that anyone else can send the file, and someone could download copies and throw them away to end her spread early.
   - **Cutting back on evidence: investigated, not built first.** The time cut is built and tested alone. The runs then show whether evidence her node already gets from ordinary activity could end the spread sooner without leaving anyone waiting: the asks for the file reaching her node and the busy answers it gives, by half hour; and, while part E stays, the hosting notifications whose copies it has checked, which come up to an hour after a copy is kept (not a lasting basis, as part E is to go). Falling demand already lowers what she sends, since she sends only what's asked for; the question is whether the limit should fall sooner too.
   - **Active checks only as a variant, if needed.** Her node checking pieces of the copies its peers took would put it back at the centre of knowing who holds what, against part 1. And a piece check proves only that one endpoint could send a piece at that moment, not that 8 independent, reliable sources exist. So it's tried only if the time cut and ordinary evidence fall short, as a variant of its own, and kept only if the runs show it brings a meaningful benefit.
   - **Kept across restarts and reposts.** Her node stores, for each file, when it first published it. After a restart the schedule carries on. A new post with the same file starts no new spread.
   - **No counting.** Her node needs to know only when it posted the file.
5. **A holder's own first spread: investigated, not decided.** If every new holder is held to 3 copies an hour, a fast first generation may stall. Today subscribers almost never reach that limit, since hardly anyone knows to ask them; with announcements, they will. So the small worlds also try a variant: in its first hour holding a new post's file, a holder may send up to 8 copies of it, as many as the peers it told, within its own places, and then the ordinary limit. The choice is made from what they measure.
6. **Who may announce.** Kim's node takes announcements only from its established peers in that community: the reachable peers and partners in its peer table, each from its community media endpoint, with that endpoint's binding. A binding proves who controls an endpoint, not that it takes part in the community.
   - An announcement from an endpoint Kim's node doesn't know counts as an introduction ([§4.2](#42-community-peers-and-partners)). Within the introductions' limits (8 a community a UTC day), her node may try the sender as a potential peer. The sender becomes a reachable peer only by serving checked records.
   - Until then its announcement isn't a source. Announcing gives it no peer status, no referrals, no standing and nothing of other subscribers' copies.
   - A holder can't tell which of its peers know it, so some announcements will reach peers that set them aside. The small worlds count how many, and recovery covers the rest.
7. **Taking an announcement.** Kim's node takes one only for a community it subscribes to and hasn't paused. Then:
   - **It wants the file and lacks it:** the sender becomes an announced source of that file for 24 hours, or until it says it doesn't hold it.
   - **It already holds the file:** it remembers the sender as a source for the same time, in case it lets its copy go and Kim opens the file later. It does nothing else: no download, no announcement of its own, nothing passed on.
   - **It hasn't seen the post:** it keeps the announcement and pulls that sender's records in its next round, rather than in its turn. The record comes through the ordinary checks. An announcement that no record matches within an hour is dropped.
   - **It doesn't want the file** (not a new post's, or the subscription paused or ended): it drops it.

   **Limits.** Past any of them, new announcements are dropped and counted; nothing already kept is pushed out. The ones for many senders together stop someone with thousands of identities from overwhelming a node, however well each identity keeps its own limit. They're far above need: in part 1, a node would take about 7 announcements a community an hour.

   | Limit | Each sender | Each file | All senders, one community | The whole node |
   | --- | --- | --- | --- | --- |
   | Files announced, taken an hour | 32 | – | 512 | 2,048 |
   | Announced sources kept at once (each up to 24 hours) | – | 16 | 2,048 | 8,192 |

   The sources kept are a limit on how many a node holds at once, not on how many it takes in a day: one that expires or is removed makes room for another.
   | Announcements of unseen posts waiting | 8 | – | 64 | 256 |
   | Pulls brought forward, an hour | 1 | – | 4 | 16 |

8. **The order of sources for a new post's file:** the peers whose copy Kim's node confirmed in the last 7 days; the announced sources, at random among them; the hosts the author's node named, while part E stays; then the nodes of the file's authors. **No peer is asked at random for a new post's file.** A file with no source to ask waits for an announcement, a name or recovery (item 9). Peers are asked at random only for files no announcement covers: files Kim opened that aren't new posts' files.

   **A busy source holds up only itself** (correcting [2026-12-12](#as-built-a-busy-source-left-out)). Since then, a fetch that brought nothing while a known source was left out for its busy delay makes the file wait until that delay ends. From now on, a new source of the file becoming known during that wait (an announcement taken, a yes to recovery's question, a host named) ends the wait, and the file is looked at again in the next round, with the new source. So Alice's node being busy doesn't keep Kim's node from getting the file from Bob's.
   - **What stays:** Alice's busy delay, unchanged and not renewed, and she's left out until it ends; a busy announced source is a known source left out, as any is; the fetches a round, the sources a fetch, the per-source waits and every other limit.
   - **Bounded, whatever expires or is removed.** A source is new only if the node doesn't already keep it for that file and isn't waiting out a no from it for that file (its 2-hour wait, as now). And new sources end a file's busy wait early at most 4 times in 24 hours, whichever sources they are; past that, the file waits out the busy delay as before. The 16 sources a file keeps (item 7) don't bound this, as they're a limit at one time. So sources that come, expire or are removed and announced again can't make a node ask without limit.
   - **A file's own wait doesn't change.** After a fetch that brought nothing with no busy source left out, the file's [own wait](#a-files-own-wait) stays as decided: an announcement is an unchecked claim, and only checked bytes end it.
9. **Recovery, without dead ends.** A node can miss every announcement of a file: it was away, it joined after the post, or the holders announced to peers that already had it.
   - **Asking.** Once Kim's node has had a wanted new post's file with no source to ask for 30 minutes since its record came, it asks which of up to 8 such files a peer holds: a `have`, as the first fill asks. It asks only when it would pull that peer anyway, one peer at a time. A peer that holds a file becomes an announced source of it. Nothing is asked while every wanted file has a source, and nothing about a file it doesn't want. That keeps it apart from the survey removed on 2026-12-10: no file is asked about on a timer, and no catalogue.
   - **From the media endpoint, not with the pull.** Pulls come from viewing endpoints that live an hour at most, so a peer couldn't reach the asker later. The question names only new posts' files, which every subscriber fetches on its own, so asking from the community media endpoint tells nothing of what Kim opened. It doesn't hide who asks (item 2).
   - **Only the community's automatic distribution.** Questions and notes cover only the new posts' files a node fetches on its own for that community. A file Kim opened herself, an older file she asked for and her private viewing go as now, through viewing endpoints, and are never asked about from the media endpoint or noted. A question is about one community and is answered only from the copies held for it, as `have` is now. A note leads to an announcement only in the community it was made in, never for a copy held only for another community or in the private cache.
   - **A no leaves a note.** Bob asks Charlie, and Charlie's node doesn't hold the file. Charlie's node keeps a note that Bob asked about it, for 2 hours, and only for an established peer. If Charlie's node comes to hold the file while the note lasts, by its ordinary distribution, Bob is among the 8 it announces to, ahead of the peers picked at random (item 1). A note adds no announcement beyond the 8.
   - **A note never makes Charlie's node fetch.** It fetches the file only if it wants it anyway. If it's busy, out of room or paused, or Charlie hid that kind of content, it doesn't look for the file; if it comes to hold the file for that community some other ordinary way, as when it's no longer busy, it still tells Bob.
   - **Asking again.** A peer that said no may be asked about the same file again once its note would have ended, at most 3 times in all. So a peer that came to hold a file after a note ended can still be found.
   - **Limits:** a note covers at most 8 files; at most 256 notes a community and 1,024 a node, the oldest going first.
10. **What stays as it is.** Part E's hosting notifications and `who_hosts` stay until runs show that announcements work without them ([Testing](#testing-holders-announce)); consolidation then removes them. A file's own wait, the busy delays, the per-source waits and every other file's upload limit don't change. Record synchronization doesn't change: records still come by pull. Nothing here touches standing, scarcity or what's let go.

**The cost.** At 20 posts a day, a holder sends at most 8 announcements a file: about 160 a node a day. That's against about 1,500 pulls a node a day now, and against the 350 to 410 random asks a subscriber a day it replaces. Alice's announcements add up to 64 a post. Recovery asks nothing, and opens no connection, while announcements reach everyone.

**Also found: short waits never begin.** [A file's own wait](#a-files-own-wait) gives a peer's "not held" a 15-minute wait instead of 2 hours, while the file is known to exist from checked bytes of an earlier fetch that then failed. Ordinary distribution doesn't produce those. In part 1 after the bound, in part 8's runs and in the small worlds at 20, 50 and 100 subscribers, 18 runs in all, no short wait ever began. Announcements would leave them nothing to do; consolidation reviews them. *(Added 2026-12-18: with upload capped they did begin later, 1 or 2 in three runs at 250 and 488 in the last run at 1,000, and the maintainer kept them: [the counts](../testing/p12-hosting.md#short-waits-in-the-last-runs-2026-12-18).)*

### Not chosen

- **Telling peers of copies only in the answers to their pulls,** this review's first proposal. A node pulls about 62 times an hour across about 47 reachable peers, so it hears from each peer about every 45 minutes, and the news would take tens of minutes a hop.
- **Sending the file itself.** The receiver may already have it, or lack room.
- **Passing announcements on.** Lists of holders would travel beyond one hop, and the messages would multiply.
- **Announcing to every peer,** except the author's: up to 64 a holder a file, most of them, later on, to nodes that already hold it.
- **Pushing the records too.** Pulls already bring them within the hour.
- **A "not held" answer naming another holder.** A fetch comes from a throwaway viewing endpoint, so the answering node can't tell a community peer from a stranger, and would be naming holders outside the community. And a node without the file rarely knows a holder.
- **Sizing Alice's first spread by the copies there are.** That's counting again.
- **Taking announcements from any endpoint with a binding.** A binding doesn't show that its holder takes part in the community.

### Aims

Each is judged by the runs' measurements.

1. **No random asks for new posts' files.** Asks of peers that don't hold a new post's file fall from 350 to 410 a subscriber a day to few, mostly announcements gone stale.
2. **A fast first hour.** The median new post is held by at least half the subscribers online for it an hour after it's posted, and no mark met now is missed.
3. **Alice's part stays within the marks, and falls for each file.** Her share of the file bytes from day 3 stays at most 10%, and her day 5 upload at most twice day 1's. Most of the copies she sends of a file go in its first hours.
4. **The cost stays bounded.** Announcements sent, taken and dropped a node a day; recovery's questions and notes. All against the asks they replace.
5. **Recovery works.** A subscriber back from being away, or a newcomer, gets the new posts' files within an hour of being online, without random asks.
6. **Nothing counts copies, and announcing earns nothing.**
7. **It works without part E.** The same marks are met with hosting notifications off.
8. **The community carries the file without Alice.** When she goes away soon after posting, once her first spread has seeded some peers, the file still reaches 95% of the subscribers online for it.

### Testing: holders announce

- **Node tests:**
  - a node announces once on becoming a holder, never on receiving an announcement;
  - to at most 8 peers, leaving out those it knows hold the file;
  - only new posts' files: never opened older files, the first fill's or the cache;
  - the author's announcements;
  - taking an announcement when the file is wanted, already held, its post unseen, or not wanted;
  - only from established peers, and an unknown sender only as an introduction;
  - every limit in the table, each sender's and those of many senders;
  - announced sources come before named hosts and the authors' nodes, and no peer is asked at random for a new post's file;
  - recovery only after 30 minutes with no source, only when the node would pull that peer anyway, at most 8 files, from the media endpoint;
  - recovery only for new posts' files the node fetches on its own: no question or note for a file Kim opened, an older file or the cache; a question answered only from the copies held for that community;
  - a note: Charlie comes to hold the file and tells Bob, within his 8; no fetch because of a note; a note ends after 2 hours; a peer is asked again at most 3 times;
  - the author's first spread: no hourly limit for 30 minutes, then the halving; never below the ordinary limit; nothing she's told cuts it; at most half her places for strangers; the schedule carries on after a restart, and a new post with the same file starts no new spread;
  - a busy source holds up only itself: a file waiting out Alice's busy delay is fetched from Bob in the round after Bob's announcement is taken, while Alice's delay stays as it was and she's left out until it ends; an announcement doesn't end a file's own wait; a source kept already, or waiting out a no, isn't new; at most 4 early ends a file in 24 hours, however sources expire and come back.
- **Recorded in the runs:**
  - announcements sent and taken, and those dropped, by why: each limit, an unknown sender, the file already held, its post unseen, and the pulls brought forward;
  - fetches by source, the announced among them;
  - recovery's questions and answers, the notes kept and the announcements they brought;
  - Alice's copies of each file by half hour since posting, and the step of her schedule; and, for the investigation of an evidence cut, the asks for the file reaching her node, her busy answers and part E's checked notifications, by half hour;
  - the files whose busy wait a new source ended, and what came of the fetch, and the new sources past the 4 a day;
  - for each new post, the share of subscribers holding it at each hour after posting, as this review read from the hourly records;
  - the time from a post's record to a node's first known source.
- **One change at a time first, in the small worlds** (20 to 50 subscribers: part 8's world as is, with the troll and with the outage), so each improvement can be told apart:
  - announcements alone;
  - the author's first spread alone, cut by time only;
  - both;
  - both with holders' own first spread (item 5);
  - announcements with no per-file limit, the default real nodes run with ([the maintainer's decision](#the-maintainers-decision-on-the-first-spread-2026-12-13)): whether announcements alone move the load off Alice as asks for her copies fall;
  - all against the same worlds on main.
- **Then, only if needed:** an evidence cut, if the time cut falls short and ordinary activity gives credible evidence early enough; Alice's own checks after that, as a variant of their own.
- **Alice goes away after seeding.** In a world of its own: Alice posts, her first spread runs for some minutes, and her node goes away for a day. Then once more with part E off.
- **Then 100 to 250 subscribers, then part 1 at 1,000:** seeds 101 and 201 overnight, with the same marks, and a run with hosting notifications off (aim 7).

### The maintainer's decisions (2026-12-13)

1. **Two parts:** the principle, then the change to stage 4.
2. **Part E stays for now.** First establish that announcements work on their own; consolidation then removes the redundant mechanism.
3. **The author's first spread.** Her node announces to more of its peers at first, as announcements are cheap next to the content, while her bandwidth scheduler decides how many transfers she can reasonably serve, and her part falls as the network forms. No copy counting, and none of the machinery removed lately comes back.
4. **An announcement reaching a node that holds the file** is remembered as a source for a while, if useful, and nothing else: no download, no forwarding, no announcement of its own. Only becoming a holder starts an announcement.
5. **Recovery for missed announcements,** bounded: a node can announce to peers that all hold the file while others know no source.
6. **No implementation** until this amendment is reviewed.

### The maintainer's review (2026-12-13)

1. **Fan-out:** 8 for an ordinary holder, up to 64 for the author.
2. **Announcement limits:** 24 hours, 16 sources a file and 32 files a sender an hour, as starting values, with limits on many senders together, per community and per node: someone with thousands of identities mustn't overwhelm a node while keeping each identity's limits.
3. **Admission:** authenticated, established community peers, with a bounded way in for unfamiliar endpoints through introductions. An unfamiliar endpoint gets no peer status, standing or knowledge of other subscribers' copies by announcing.
4. **Recovery:** after 30 minutes, about up to 8 wanted files, with protection against dead ends. If Charlie's node said no and later holds the file, it tells Bob. If Charlie's node wants the file it looks for it as usual; if it's busy or not interested it doesn't, but still tells Bob if the file comes to it. Bob's question is kept only a short time.
5. **The first-hour aim:** 50%, without weakening any existing mark.
6. **The author's first spread is part of this amendment.** Her node sends by its upload capacity at first, not 3 copies an hour. The allowance falls with the time since posting and with credible local evidence that other sources exist, whichever cuts more, with no copy counting, and unverified announcements mustn't cut short the only real source. It respects the owner's bandwidth and transfer limits and a fair share between files and communities, and neither a restart nor reposting the same file starts it again. Whether later holders gain from a smaller first spread of their own is investigated.
7. **Testing:** announcements and the first spread apart before together; Alice going away after seeding peers; part E off before it's retired.
8. **Unchanged:** record synchronization. **Deferred:** outsiders' discovery.

### The maintainer's answers (2026-12-13)

The five choices are approved with these qualifications, made in this version:

1. **The first spread's numbers:** approved as starting values, with the cut by time.
2. **Alice's checks: investigated separately.** Knowledge of copies should travel through the community, and Alice's node checking which peers took her content moves back toward distribution centred on the author. The time cut is tested first, then whether credible evidence from ordinary network activity can support cutting sooner. Active checks come only as a separate variant if needed, and aren't kept for good unless shown to bring a meaningful benefit. A piece check proves that another endpoint can send a piece at that moment; it doesn't establish that 8 independent, reliable distribution nodes exist ([item 4](#part-2-holders-announce-and-the-authors-first-spread)).
3. **The limits on many senders together, and on notes:** approved.
4. **Recovery from the community media endpoint:** approved, so Charlie's node can tell Bob when the file comes rather than Bob asking again. It applies only to the automatic distribution of new community content: private viewing, older content the owner asked for and other communities stay apart. A media endpoint's binding can reveal its public identity, and the amendment promises no anonymity beyond what the protocol gives (items 2 and 9).
5. **Notes:** kept 2 hours, and a peer asked again at most 3 times: approved.
6. **The busy-source rule is corrected** ([item 8](#part-2-holders-announce-and-the-authors-first-spread)). A file that gains a source through a new announcement is looked at again without waiting for an unrelated busy source's delay to end. Alice's own busy delay and the overall limits stay, but her being busy mustn't keep Kim from getting the file from Bob, nor govern the rest of the distribution network.

### The maintainer's clarifications (2026-12-13)

Made while building, with the order of building and testing [above](#testing-holders-announce) approved:

1. **Bob is within Charlie's 8.** A note puts Bob first among the 8 peers Charlie's node announces to; it never adds a ninth ([item 9](#part-2-holders-announce-and-the-authors-first-spread)).
2. **Sources kept aren't sources taken.** The 16 announced sources a file keeps are a limit at one time, not 16 new sources a day. Sources expiring or being removed mustn't allow unlimited attempts to get round the wait for a busy source, so that has a bound of its own ([item 8](#part-2-holders-announce-and-the-authors-first-spread)).

### The maintainer's decision on the first spread (2026-12-13)

Made before building item 4. The burst at first and the per-file limit later are two separate things: with no per-file limit, a node already sends a new file as fast as its serving capacity allows, and there is nothing to lift.

1. **With a per-file limit configured:** the burst and the time cut, as approved (item 4).
2. **With none,** as real nodes run by default: no copy count, only the existing bandwidth and connection limits.
3. **A fair share of serving capacity** is separate from copy limits: a newly published file mustn't monopolize the node's upload, whether a copy limit is configured or not.
4. **No 3-copies-an-hour limit on real nodes** until measurements justify it.
5. **A small world with announcements and no per-file limit,** the production default ([Testing](#testing-holders-announce)). If falling demand for Alice's copies shifts the load as intended, real nodes may need no time-based throttle; if not, that's the evidence for a production policy.

### As built: announcements (2026-12-13)

The first part of the build: items 1 to 3 and 6 to 8, with the busy-source correction. Recovery and its notes [follow](#as-built-recovery-and-notes-2026-12-13), then [the author's first spread](#as-built-the-authors-first-spread-2026-12-13) and [a holder's own, a variant](#as-built-a-holders-own-first-spread-a-variant-2026-12-13); then [the switches and records the small worlds need](#as-built-the-small-worlds-switches-and-records-2026-12-13). Everything here runs only with `SimSettings::community_announce` (`community_announce.rs`, `db::community_announce`), on since recovery was built. Off, the node does as before this amendment: the comparison.

- **The message.** `announce` (community, at most 32 files, the sender's media endpoint binding), answered `announced` whatever the answering node made of it.
- **Queued once.** A file is queued when the node comes to hold it for the community, fetched or already here, or when the owner posts it, and only while its post is new. The queue keeps it while the post is new, so it's never announced twice, a repost's included. At most 1,024 wait to go.
- **Sent after the fetches.** Each round, after a community's fetches, its files due go out: each to up to 8 of its reachable peers (64 for the owner's own posts' files), at random, leaving out any known to hold it (confirmed, a fresh claim, or announced) and any in a busy delay. A holder's copy that went meanwhile isn't announced. Files for the same peer go in one message; at most 8 messages go at once. A file is marked sent whatever becomes of the messages. So the owner's announcements go in the round after she posts, within 3 minutes.
- **Taking.** As items 6 and 7 say. Only a reachable peer's announcement is taken (partners are reachable peers); any other bound one is an introduction, through the introductions' own limits. The limits on files taken an hour (each sender's, the community's, the node's) and on pulls brought forward are kept in memory by clock hour, so a restart starts them again; the tables of sources kept and of unseen posts' announcements are bounded in the database.
- **An unseen post.** Its announcement waits an hour at most. The sender's records are pulled at the start of the community's next round, as an extra pull, not one of its places. Announcements whose records have come are taken at the start of the next fetch phase.
- **A sender that had said no.** An announcement ends its wait for the file, so it's asked, but keeps its strikes: if it says no again, it waits longer. It isn't a new source for the busy wait. An announced source that says no isn't one any more; one out of reach stays and waits, as any source does.
- **Source order.** The announced come after the confirmed and the claimed, at random among them (`SourceTier::Announced`). With announcements on, a new post's file explores no peer.
- **A busy source holds up only itself.** A file's own wait is kept apart from a wait for a busy source (`own_until_ms`). A new source, announced, matched from an unseen post's announcement or named by the author's node, ends only the latter, at most 4 times a file in 24 hours (`community_busy_wait_ends`).
- **Counted** in `CommunityDiag::announcements`, the selection's announced tier and `conns.announce`.
- **Node tests:** `community_announce` (the author's announcement, an unseen post's pull brought forward, announced sources asked, no peer asked at random, a holder announcing once to those not known to hold the file, nobody announcing again); `community_announce_busy` (a file waiting for Alice's busy delay comes from Bob's node in the round after his announcement, Alice left out; it fails without the change); `community_announce_admission` (an unknown sender's announcement is an introduction, an unbound one and one for another community are dropped, an old post's is not wanted); and database tests of the queue, the bounds and the 4 early ends a day.

### As built: recovery and notes (2026-12-13)

The second part: item 9, and noted peers first in item 1. With it, `SimSettings::community_announce` is on by default.

- **Due.** A new post's file is due a question when the node wants it (not held for the community, and not one the owner opened or asked for), its first record came 30 minutes ago or more, and no source of it is known: no peer whose copy was confirmed in 7 days, that claimed it in 2 hours or announced it in 24, unless it's waiting out a no, and no host the author's node named. The authors' nodes don't count: the community carries the file. The newest posts' files first, from the newest 64.
- **Asked.** After a community's pulls, at most one question a round: to the first of the reachable peers that answered a pull, in turn, that may be asked about a file due, naming up to 8. It's a `have`, sent from the community media endpoint. A peer is asked about a file again only 2 hours after it was last, 3 times in all, whatever the answer; a question with no answer counts. A file the peer holds is taken as an announced source, as an announcement is, so it can end a busy wait (item 8). A no records nothing else: with announcements on, nobody is asked at random for a new post's file anyway.
- **Noted.** A node answering a `have` from one of its reachable peers (so from a media endpoint) notes the new posts' files it has seen and lacks, 8 at most a question, for 2 hours: at most 256 questions' files a community and 1,024 the node, the oldest going first. The answer is the same as before. A note makes the node fetch nothing.
- **Told first.** When the node announces a file, the peers whose questions about it are noted come first, the latest first, among the peers it may tell (reachable, not busy, not known to hold it), within the 8 or the author's 64; the rest are picked at random. Its notes go once it's announced.
- **A file's own wait isn't ended** by a source recovery finds, as by none an announcement brings ([a file's own wait](#as-built-a-files-own-wait): only checked bytes end it). A node that tried the authors' nodes while they were away has the file wait 15 minutes, then 30, and so on; a source found meanwhile is asked once that wait ends. The small worlds show what it costs.
- **Counted** in `CommunityDiag::announcements`: questions sent and unanswered, files asked about, held and not held, rounds with files due but no peer to ask; files noted, notes pushed out, peers told first. The questions' connections are counted with announcements' (`conns.announce`).
- **Node tests:** `community_announce_recovery` (a node out of reach while a file was announced asks after 30 minutes, not before, gets it from the peer that said yes, and asks nothing once it's held; it fails without recovery); `community_announce_notes` (a peer with no room says no, notes the question, fetches nothing for it, and once it holds the file tells the asker first; the asker gets it from that peer); and database tests of asking again and of notes' bounds. The older tests whose fixtures count on peers asked at random for new posts' files, or on nodes that never announce, set `community_announce: false`, each with a note why.

### As built: the author's first spread (2026-12-13)

*Removed 2026-12-15* ([amendment](#amendment-2026-12-15-the-authors-first-spread-removed-peer-recovery-kept)); kept here as it was built.

The third part: item 4, with [the maintainer's decision](#the-maintainers-decision-on-the-first-spread-2026-12-13) (`community_first_spread.rs`, `db::community_first_spread`, the blob server in `store.rs`).

- **When it starts.** When the owner posts a file, her node keeps the time of that file's first post (`community_first_posted`, one row a file, kept). A restart carries the schedule on; a new post with the same file starts no new spread. A file is in its first spread for 3 hours from then.
- **Copies.** With a per-file limit configured (`SimSettings::community_file_copies_an_hour`), a stranger's request for a file in its first spread isn't counted against a copy limit for 30 minutes; then the limit is 64 whole copies an hour, halved every 30 minutes, never below the ordinary limit, which it is from 3 hours on. The hour's count is the one the ordinary limit keeps, so what went in the first 30 minutes counts against the 64. With no per-file limit, the default, no copy is counted, as for any file.
- **A fair share, either way.** A stranger's large transfer of a file in its first spread takes two more places besides the usual ones: one counting that file's transfers, and one of the places the first spreads share, half the places for strangers' large transfers, rounded up (with the most places, 8, that's 2 of the strangers' 4). A file with as many transfers in progress as its even share of those places (the places over the files in their first spread being sent, at least one) is busy at once for the next request; a request that gets its share but finds the shared places full waits as any request does. Her followers and devices are served as always, and the limit on transfers to one node stays.
- **Nothing she's told cuts it short.** Only the time since the first post does.
- **A switch:** `SimSettings::community_first_spread`, on by default, off for the small worlds' comparisons and for the tests of an author's node busy at its per-file limit.
- **Counted** in `CommunityTraffic`: strangers' requests for files in their first spread taken, and those refused busy as past the hour's copies or as the file's share was in use.
- **Found while building: the share can leave places idle.** The rule caps the first spreads at half the strangers' places even when nothing else uses the other half. A node has 2 to 8 places for large transfers. With 2, strangers have 1 and the first spreads 1, as before. With 3 or 4, strangers have 2 and a lone new file now gets 1 transfer at a time where it had 2; with 5 to 8, it gets 2 of 3 or 4. So in her first minutes Alice's node can send a lone new file more slowly than before. The small worlds show whether that matters; letting a first spread use strangers' places that nothing else is using would avoid it, if they show it does. Two older tests met it: in `community_stalled_part` and `community_short_waits`, two nodes fetch Alice's new file from hers at once, and one of them now waits. They, and the four tests of an author's node busy at its per-file limit for a file she just posted (`community_announce`, `community_announce_busy`, `community_busy_author`, `community_hosting`, and one in `community_copies`), turn the first spread off, each with a note why.
- **Node test:** `community_first_spread`. With an ordinary limit of 1, Alice's node sends a new file to two nodes within minutes, and 3 hours later, the file posted again, one copy an hour. It fails without the first spread. Unit tests cover the schedule, the copies counted through it, the even share of places and the first post kept.
- **Not built:** the evidence cut and Alice's checks, which come only if the runs ask for them (item 4, and the maintainer's answers).

### As built: a holder's own first spread, a variant (2026-12-13)

Item 5, for the small worlds to try; off unless `SimSettings::community_holder_first_spread` turns it on.

- **The rule.** With a per-file limit configured, a node that came to hold a new post's file for a community less than an hour ago may send strangers up to 8 whole copies of it an hour, as many as the peers it told, or the ordinary limit if that's more; then the ordinary limit. Within its own places, with no share of its own. The owner's own posts' files keep their first spread. With no per-file limit, nothing changes.
- **When it came to hold it:** when the file was queued to be announced, which happens only for new posts' files, once, when the node comes to hold one for a community.
- **Counted** in `CommunityTraffic`: strangers' requests taken in a holder's first spread, and those refused busy as past its copies.
- **Node test:** `community_holder_spread`. With a per-file limit of 1, Bob's node sends a new post's file to Dan's and Kim's in its first hour holding it; with the variant off, Kim's finds it busy.

### As built: the small worlds' switches and records (2026-12-13)

What the [testing](#testing-holders-announce) needs from the simulator, `osp-hosting`:

- **Switches** for `growth` and `fails` (part 8's world): `--no-announce`, `--no-first-spread` and `--holder-spread`, and for `fails` also `--no-notifications` (part E off). `--file-copies 0` is the world with no per-file limit, the default on real nodes. Saved with each run and named in its report. A run saved before these were built reads back as having none of them.
- **Alice goes away after seeding:** part 8's fourth case, made only with `--case seeding`. At hour 50 Alice posts the outage's 5 files and nobody is handed them, as a taker is in the outage. Her node stays online 30 minutes, the first spread's time with no copy counted, so subscribers pull the records and fetch from her as usual. Then it goes away for 24 hours as in the outage. The part's report gives, for each file, her copies before she went and how many subscribers online held it 1, 3, 6, 12 and 24 hours after the post and 9 hours after her return, and the time to 95% of them. No marks are set for this world. With `--no-notifications` it is the run with part E off.
- **Recorded in each run's report**, in a section of its own:
  - holders' announcements sent, taken and dropped, by why; recovery's questions and answers; the notes;
  - Alice's node's strangers' requests taken in her first spreads, and refused as past the hour's copies or past the file's share of the places; a holder's own first spread, taken and refused;
  - announced sources offered, and the files they sent (fetches by source, as before);
  - the time from a post to a subscriber's first fetch attempt at a known source other than its author's node (confirmed, claimed, announced or named), and which. It counts from the post rather than from the record's arrival, which for a subscriber online comes within a round. The attempt stands in for when the source became known, as a source is tried in the round after it is taken.
  - for each new post with 6 hours left in the run, its author's node's whole copies to subscribers by half hour since posting, together and the most for one post; and the share of the subscribers online holding it at each hour's end for 6 hours, median and 10th percentile over the posts.
- **Not yet:** the asks for a file reaching Alice's node, her busy answers and part E's checked notifications by half hour. They are for the investigation of an evidence cut, which comes only if the time cut falls short.

## Amendment (2026-12-12): a bound on the files the owner opened

**Decided by the maintainer on 2026-12-12** ([the decisions](#the-maintainers-decisions-2026-12-12)), from [part 8's measured run](../testing/p12-hosting.md#part-8s-results-2026-12-12) on main at 2500b8e. Built in #467 ([as built](#as-built-the-bound)).

### Why

[Room in order](#room-in-order) puts the files the owner opened above the copies her node fetched on its own, and only another file she opened can take their room. Nothing bounds how much room they take. In part 8's world each subscriber online opens about 5 files a day: 3 posted in the last 48 hours and 2 older. Over a week, the files Kim opened fill most of her community's room, and her node stops helping new posts spread.

In part 8's measured run without the troll (with him, the figures are the same or worse):
- At the end of the 7 days, the median subscriber held 26 files it had opened and 3 copies it had fetched on its own. 6 of the 50 held only files they had opened. This is read from each node's database at the end.
- Kim's room for files shrank as well, from 43 files on day 2 to 29 on day 6. The community's records took the rest of the 11 MB, most of it membership vouchers ([below](#also-found-vouchers-take-a-third-of-the-room)).
- New posts still came, but didn't stay. On day 5, every new post reached 95% of the subscribers online at some hour in its first 6, as before, and was let go within hours for the next ones. Held 6 hours after posting, by the median post: 100% and 97.8% of the subscribers online on days 3 and 4, 87.0% on day 5, 29.8% on day 6.
- From hour 148, some subscribers had no copy left that a new post could take: all their room was files they had opened. Wanted files found no room 6,581 times on day 6 (20,513 with the troll), and never before.

So the longer Kim uses the community, the less her node does for it. Someone who opens more files a day would get there sooner. Part 1's runs on 577699d came before this rule, so their new posts weren't affected by it.

### The rule

**The files the owner opened may take at most half of a community's room for media, in bytes.** Room for media is the community's share of the budget less what its records take: essential, the owner's own and ordinary. The parts of stopped transfers are media and count within it, as copies do. Should a later stage set room aside ahead of media, it comes off first too.

- Within that half, nothing changes: the files Kim opened come first, take room from the automatic copies, and no automatic copy takes theirs.
- Past it, the files she opened least lately lose their places until the rest fit in half, by their bytes. Each becomes an ordinary copy in the turnover order, by when it was last used. Nothing is deleted then: it goes only when room is needed, like any copy. Copies are never let go on a timer (2026-12-09).
- Opening it again gives it back its place, as the most lately opened.
- If the records grow and the room for files shrinks, the half shrinks with it, and the least lately opened lose their places first.
- It all happens on Kim's node. Nothing is published, and what she opened stays private.
- Saving a file on purpose is how she'd keep one (the app's stage 6 then; stage 9b since 2027-01-02). This bound doesn't apply to saved files.

In part 8's world on day 6, Kim's node would keep about half of its room, 14 of its 29 places, for new posts' copies, against 3.

### Not chosen

- **Protection that lapses after a few days.** It doesn't bound someone who opens many files in a day: 30 files opened in a morning fill the room just as surely. It could be added on top later.
- **A fixed number of files.** Files differ in size, and budgets differ.
- **No protection at all**, with opened files ranked with the automatic copies by last use. Simplest, but a file Kim opened an hour ago could go for a new post, and she'd fetch it again to reopen it. It undoes [what counts as use](#what-counts-as-use).
- **A larger budget.** Discovery stays fair by keeping copies by relationship, not by giving more room (2026-12-02).

### Also found: vouchers take a third of the room

This is separate from the rule, and [investigated](../testing/p12-hosting.md#membership-vouchers-storage-2026-12-12) from existing measurements. At the end of the week, records took 3.85 MB of a subscriber's 11 MB, and 3.55 MB of that was 2,057 membership vouchers ([ADR 0048](0048-community-standing-and-sponsorship.md)). The posts' records were 0.29 MB. Vouchers are signed from day 3, about 500 a day across the 50 members, and those still valid are essential records, so no copy can take their room. In the small worlds after 5 days, one subscriber held 0.46 MB of vouchers at 20 members, 2.1 MB at 50 and 3.6 MB at 100. Part 1's community has 1,000 members. [Records grow without bound](#room-in-order) until stage 12 trims them by age.

### Testing

- **Node tests:**
  - new posts still get room after Kim opens files for many simulated days while new posts arrive;
  - the least lately opened file loses its place first;
  - opening a file again protects it again;
  - losing its place deletes nothing;
  - the half shrinks with the records.
- **An hourly count in the runs,** by subscriber: the room taken by records, by files opened and by automatic copies.
- **An exploratory run:** part 8's world as is on the branch, 7 days. New posts' reach by day, and the room split at the end, against this run.
- **Then part 1,** on the merged code: seeds 101 and 201, overnight, with the same workloads, clock and marks, the upload limit of 3 and notifications on. Part 1's two controls aren't run again. Part 8's three cases aren't run again either: only the exploratory run above, unless it or part 1 shows that the bound changes what the troll or the outage measures.

### The maintainer's decisions (2026-12-12)

1. **50%, measured in bytes,** not in files, against the community's room for media left after its records and any other room set aside ahead of media. The least lately opened go first. The share is reconsidered only if later measurements show it unsuitable; no runs are made to choose between 40%, 50% and 60%.
2. **The bound alone, with no time limit.** It solves the problem shown without another timer, setting or mechanism to maintain.
3. **The vouchers' storage is investigated from existing measurements before part 1 runs again.** Part 1 stays paused until the maintainer has reviewed this amendment and that investigation.
4. **Approved with it:** node tests over long horizons, and the runs' hourly room split by subscriber ([Testing](#testing)).

### As built: the bound

Built as decided, in #467. Kim's node works out which opened files keep their place each time it chooses copies to let go: the most lately opened first, until the next would take their bytes past half the room for media.

- **One file larger than half the room has no place.** By the rule, nothing fits, so a single opened file over half the room is an ordinary copy.
- **Two defects the bound brought out, both fixed.** A node test found them: 10 simulated days in which Kim opens 2 of each day's 3 new files.
  - **A fetch kept every opened copy.** As a fetch's bytes come, it lets go of the copies chosen for it. It kept any opened copy unless it was itself fetching an opened file. So an opened copy past the half, chosen to go, stayed, and the fetch stopped for lack of room. Now a copy stays only if Kim opened it after the copies were chosen.
  - **A file opened while held came back.** Once its copy went, Kim's node wanted it again, as if she had opened a file it lacked. So a copy the bound let go came straight back and pushed out a new post. Now a file opened while held counts as had then, and is wanted again only if she opens it again.
- **The node test fails without the bound,** with the half set to 100%: on the fourth day, opened files take 6 MB of Kim's 7 MB room for media, and the day's posts find none.
- **The exploratory run** of part 8's world as is ([results](../testing/p12-hosting.md#the-bound-in-part-8s-world-2026-12-12)): new posts' 6-hour mark held for 141 of 141 files from day 3, against 84 of 141 before; the files Kim opened took about half the room; owners' opened files came as before.

## Amendment (2026-12-12): authors in turn, and a busy source left out

**Decided by the maintainer on 2026-12-12**, after the trace of part 8's troll at 100 subscribers ([results](../testing/p12-hosting.md#the-trace-of-the-trolls-slow-posts-2026-12-12)). Both corrections are built, with a regression test each.

### Why

The trace found two causes of slow posts.

- **One author's batch took every fetch.** A node fetches at most 2 files a round in a community, and the new posts' files it hasn't tried go newest first. Tom's 20 files nobody could send were the newest, so for about half an hour they took both of every node's fetches, and the other authors' posts waited. An author posting files nobody can send, batch after batch, could hold up every node's new posts for as long as he went on.
- **A busy author's file waited on itself.** An author's node at its per-file upload limit answers busy, and the next fetch leaves it out for its busy delay. When the peers asked instead all said no, the fetch counted as bringing nothing, since only the sources asked were judged, so the new post waited 15 minutes and then 30. That goes against "busy stays apart from no" ([a file's own wait](#a-files-own-wait)). It happens with or without a troll.

The trace gave no evidence for the other two corrections considered: bounded random variation on file retries, and ranking a new post whose first fetch failed above files that failed for days. Both are deferred.

### The decisions (the maintainer, 2026-12-12)

**Authors in turn.** Among the new posts' files the node hasn't tried, the authors with files waiting take turns, each author's newest first. Safeguards:

- The turns go on from round to round, not starting again each round.
- An author alone with files waiting may take both fetches.
- Files the owner opened keep their place first.
- The starvation guard stays.
- An author whose files can't be fetched just now is passed over without spending a fetch: the round stays work-conserving.
- What the node keeps for it is bounded and per community.
- Turns go by the signed author identity, not by media endpoint: several nodes of one author give no extra turns.

**A busy source left out counts as busy** when judging whether a fetch brought nothing. Safeguards:

- The busy delay must still be going on, and the source must otherwise be one the fetch would ask for that file.
- Leaving a busy source out doesn't renew its delay.
- Once the delay ends, the usual rules apply.
- It must not let the node ask other peers without limit, nor get round any existing limit.

### As built: authors in turn

- `db::distribution_wanted` takes the untried new posts' files with their authors in turn: each author's newest, then each one's second newest, and so on. An author is the record's signer (`community_live.actor`, checked against the signature); for a file in several posts, the signer whose key sorts first. Within a turn the authors go in key order, starting with the first key after the last turn's author. So one author's many files neither come first nor fill the 64 files looked at a round.
- Each community keeps one key, the author whose file took the last turn in a round (`Core::author_turns`), and the next round's turns start after it. It goes on until the node restarts.
- The round goes down that order as before. A file that can't be fetched now (no source, sources busy, no room) is passed over and the next file in the order is looked at, so no fetch is spent on it. The files the owner opened still come first; the failed files still come after the untried, the one tried longest ago first, with the starvation guard's place.

### As built: a busy source left out

- As a fetch starts, the node notes the known sources of the file it leaves out only because their busy delays are going on (`Core::busy_left_out`):
  - the ready peers known to hold it (confirmed or claimed);
  - the hosts the author's node named for it;
  - the nodes of its authors, as their profiles name them.
  Each is one the fetch would otherwise ask: not this node, none whose latest word on the file is against it. A peer explored at random is no known source.
- If the fetch brings nothing and one of those delays is still going on when it ends, the fetch counts as busy. The file's own wait isn't begun or doubled. Instead the file waits until the first such delay ends (`db::note_busy_source_wait`; a longer wait going on stands), so while the source is busy the node asks other peers for the file once per delay at most, not every round. A busy delay is 3 minutes, doubled after each busy answer up to 30.
- Nothing touches the source's delay. When it ends, the file can be fetched, the source is asked as any is, and its answer counts as usual: busy again, no wait; no, or nothing, the file's own wait.
- The failed-ask diagnostic counts these fetches (`waited_for_busy`). The run reports show them beside the files' own waits.

### Node tests

- `community_author_turns`:
  - `an_author_posting_files_nobody_holds_takes_only_his_turns`: Tom posts the newest files, which nobody holds, and two more before every round. He takes one turn in four with three honest authors, every four turns in a row have each author once, and the honest files all come in 6 rounds. With the old order, Tom takes both fetches of the first round and the test fails.
  - `an_author_alone_takes_every_fetch`: Bob's files take both fetches of each round, while Tom's, too large for the room, pass their turns.
- `community_busy_author`, in a file of its own as it moves the test clock: an author's node at its upload limit answers busy. The next fetch asks a peer that says no and leaves her node out. The file waits only for her delay, and no own wait begins. When her delay ends she is asked, and is busy again. When she goes offline, the next fetch begins the file's first own wait, 15 minutes. It fails without the change, with the own wait begun on the second fetch.
- Database tests for the order of turns and the wait for a busy source.

## Amendment (2026-12-11): records before copies, the owner first, and a file's own wait

**Decided by the maintainer the same day:** [the answers](#the-maintainers-answers-2026-12-11). All of it is built ([room in order](#as-built-room-in-order), [what counts as use](#as-built-what-counts-as-use), [when copies go](#as-built-when-copies-go), [a stopped transfer's part](#as-built-a-stopped-transfers-part), [a file's own wait](#as-built-a-files-own-wait)); the small worlds come next, in the [order of work](#order-of-work).

### Why

Part 8's harness, run on a small world ([#453](https://github.com/Jayotis/open-social-p2p/pull/453): 20 subscribers, 5 days), and part 1's measured run show four things the [2026-12-10 amendment](#amendment-2026-12-10-ordinary-distribution-now-preservation-later) doesn't handle. None of them is a fault of the test world. After a few days, a busy community whose subscribers' room is full is the ordinary case.

1. **Copies shut out records.** A community's records and files share its budget ([§4.5](#45-one-budget)). An ordinary record comes in only while the budget has room. Otherwise it's passed over, and the community is behind until room comes back. Room comes back only through turnover, and turnover lets a copy go only for a wanted file. Kim's node can want a file only once its post's record has come. So once Kim's room is full of copies, she stops seeing new posts, and nothing ever makes room.
   - In the small world, all 15 ordinary subscribers ended the run behind. 14 of them saw nothing posted after hour 75, and the other nothing after hour 91.
   - From day 3, 472 of 720 pairs of a subscriber and a new file never saw the post at all, and 556 on day 4. Every post that did arrive had its file within the hour.
   - Part 1 shows the start of it on day 5: 560 of 20,000 pairs.
   - Records are small. 215 of them took 0.26 MB of an 11 MB budget, so one 256 KiB copy makes room for about 200.
2. **The owner's own post is refused.** The same gate refuses Alice's own post when her community budget is full of others' copies. Part 8's first small run stopped on it; its authors now have Alice's larger budget as a workaround. Her node serves her first.
3. **A file nobody holds costs in proportion to the peers.** The wait after a no is one source's for one file ([item 4](#stage-4-ordinary-distribution)), so Kim's node asks every peer in turn for a file nobody has. With only 20 subscribers, Tom's 20 files cost 2,182 failed asks a subscriber on day 2, twice the mark of 1,100. For the rest of the run, each was picked again about once an hour at each subscriber. More peers would cost more.
4. **The same wait delays new posts that are still spreading.** With the per-file upload limit, few subscribers hold a new post's file in its first hour. Kim's peers answer "not held" because they haven't fetched it yet, and each answer starts a 2-hour wait, then a 4-hour one.
   - In part 1, 9 of the 59 files judged missed the 6-hour mark. Their holders jump exactly 2 hours and 6 hours after posting: file 99 had 24, 28, 214, 509, 564 and 620 holders, then 957 at hour 6.
   - Most of the subscribers that were late had the file an hour after the mark.
   - Without the limit, every subscriber has a new file within its first hour, and nobody waits.

Also found, and less serious:
- **Old wanted files never get room.** Turnover never lets a copy go for a file wanted since before the copy was last used, and a send to another node counts as use (`note_community_served`). So once every copy Kim holds has been used since, a file her node missed earlier can never get room. It's looked at again every round and counted as "no room": about 10,000 a day across the small world's 20 subscribers.
- **Copies go before the fetch they make room for.** In the small world's troll run, subscribers let go of 2.4 times as many copies on day 3 as without him, and 7.6 times as many on day 4. That may be Tom's unavailable files pushing out good copies. The runs don't yet record which file each copy went for ([below](#what-the-runs-record)).

### The decisions (the maintainer, 2026-12-11)

Part 8's world and marks stay as they are: a busy community is ordinary, and nobody cuts the posts to make the marks reachable. Each rule below is built with node tests, and its numbers are chosen in small exploratory worlds before 4.6's measured runs resume.

#### Room, in order

Within a community's budget, room goes in this order, highest first:

1. **Essential records:** the founding record and deletes, as now, with their reserve.
2. **The owner's own:** her posts' records. Their files already sit outside the budget ([item 1](#stage-4-ordinary-distribution)).
3. **The community's other records:** what the node knows exists.
4. **Files the owner opened.**
5. **Copies fetched automatically:** a new post's first spread, the first fill, distribution.

How room is taken:
- **Nothing goes over the budget,** and nothing lower in the order takes room from anything higher.
- **A record that doesn't fit lets copies go,** from the bottom of the order and least lately used first, once it has passed its checks. That's how an essential record removes ordinary records now. So Kim's node always sees new posts, and Alice can always post.
- **If what's left is all the owner's own content and records,** her node tells her, as it does now when a community wants more room than its share. It never deletes her posts, and never publishes a record whose media it couldn't store.
- **Records still grow without bound** until stage 12 trims them by age. That's unchanged.

Saving a file on purpose would rank with opening it, or above; the app's stage (6) decides. *Since 2027-01-02 that is stage 9b's, with the saving itself.* Keeping files for good belongs to the preservation stage (9b).

#### What counts as use

Today, a copy used since a wanted file was posted or opened isn't let go for that file, and a send to another node counts as use.

Decided (choice 2, a):
- **Only the owner opening a file protects it** from a file wanted earlier.
- **A send still counts in the order,** least lately used first, but protects nothing. So serving no longer gives a copy priority over every file wanted before it, and a node that missed a file can still get it.
- **Copies still stay while there's room.** They're let go only when it's full, never on a timer (2026-12-09).

#### When copies go for a file

Today, the copies a fetch needs room for go when it's picked, before anything arrives.

Decided (choice 3): copies go for a file only once a source sends it, and only as much as what has come needs. A fetch nobody sends lets nothing go, so a troll's files can't push out good copies.

Safeguards against transfers that stop or lie:
- **Room goes with checked bytes, never ahead of them.** Each piece is checked against the file's hash as it comes, as now. Copies go only as the checked part outgrows the free room, the least lately used first. A source that sends a little and stops, or sends slowly, frees no more room than it sent. Nothing goes over the budget meanwhile.
- **A transfer that stops keeps what came.** Its checked part is kept for the next try, as a failed fetch's is now, and it counts in the budget like a copy. A part that nothing has been added to for a set time goes before any whole copy, so a stalled transfer can't hold room for long.
- **Bad data ends it.** A piece that fails its check ends that source's sending at once, and nothing more goes for it. What came before and passed its check stays. The source is judged as a piece check's bad data is now ([§4.4, as built](#44-scarcity-first)): its claims go, it isn't a partner of the community for 30 days, and its claims aren't taken for 7. This is new for a fetch: today, a fetch's bad data counts only in the node's record of that peer.
- **Slow isn't dishonest.** A source that stalls, runs out of time or can't be reached is only stopped, and waits as now. Nothing is held against it.
- **A copy let go stays gone.** It isn't held back in case the fetch fails. It can be fetched again later, like any file.

#### A file's own wait

The source's wait stays ([item 4](#stage-4-ordinary-distribution)): a source that said no for a file isn't asked for it again for a while. Above it, each file gets a wait of its own:

- **A cycle asks at most a set number of sources** for the file, however large the community.
- **After a cycle that ends with no source sending and none busy,** the file waits before any source is asked again: longer after each such cycle, up to a cap. A source not yet asked waits with it.
- **Credible evidence the file exists ends the file's wait early, once.** Credible means this node checked it against the file's hash: a piece the node received, from any source, or a source's claim to hold the file that passed this node's piece check ([§4.4](#44-scarcity-first)). These don't count, as they cost nothing to fake:
  - a busy answer, which says nothing of what a peer holds ([§4.2, busy peers](#42-community-peers-and-partners));
  - a claim or a hosting notification not yet checked;
  - holders the author's node names;
  - the author's post itself.
- **Old word isn't new evidence.** Evidence from a source already counted doesn't end the wait again, and a failed early try doesn't undo the waiting built up so far.
- **Short waits for a file known to exist** (choice 4). While a new post's file has credible evidence, a peer's "not held" starts a short wait for that peer, not the 2-hour one. A peer that hasn't fetched the file yet is asked again soon, so new posts aren't held back for hours. The retries are bounded:
  - each peer gets at most a set number of short waits for one file;
  - they apply only while the post is new;
  - after them, or without credible evidence, "not held" starts the 2-hour wait, as now.
- **A source's own claim, or the author's node naming it, still ends that source's own wait,** as now (part F, as built): asking it is how the claim is checked. A source that answers "not held" just after claiming the file has its claims refused for 7 days, as now. Neither counts as evidence for the file's own wait.
- **Busy stays apart from no.** A busy peer may hold the file, so a cycle that ends with a peer busy doesn't make the file wait longer. But busy is no evidence that the file exists.
- **Files Kim opened still come first,** failed or not, and their asks are bounded the same way.
- **The starvation guard stays,** so an honest author's files aren't forgotten.
- **The waits stay within the community,** as the source's wait does.

The intervals, the number of sources in a cycle, the cap, the number of short waits and how long a stalled part is kept are chosen from small exploratory worlds, not here. The small worlds also show whether a node finds credible evidence soon enough for a new post: for instance, whether a holder at its per-file upload limit still answers a piece check. If it doesn't, what else counts is the maintainer's to decide.

#### What the runs record

To trace what's still open, the nodes record:
- each copy let go, with the file it made room for (`TurnedOver` gains the wanted file);
- each record passed over for room;
- each subscription's behind state at each hour's end.

The harness reports them by day.

**As built in the harness (2026-12-11).** Each `osp-hosting fails` run's report has a section "Room, records and waits", by day. The part's report sums it by case. It shows:
- copies let go for a record's room, or for a wanted file's by why that file was wanted;
- whether each such file came: fetched, or here already as a copy let go but not yet collected, held again with no source asked;
- records passed over, and the owner's own refused;
- subscriptions behind at each hour's end;
- wanted files with no room;
- parts kept and let go;
- fetches cut to the cycle's sources, file waits, evidence and short waits.

The six numbers are options of `osp-hosting fails`, saved with each run. The authors have a subscriber's budget: the small worlds confirmed the owner's own post is no longer refused with it, so their larger one is gone (2026-12-12).

### Order of work

1. Part 8's harness ([#453](https://github.com/Jayotis/open-social-p2p/pull/453)), reporting a comparison with a control that never reached the target as inconclusive, never met.
2. This amendment, decided by the maintainer on 2026-12-11.
3. Separate PRs, each with node tests:
   - room in order, with the owner's own post;
   - what counts as use, and when copies go;
   - the file's own wait.
4. Small exploratory worlds at 20, 50 and 100 subscribers, to choose the numbers: ordinary distribution, a troll, an honest outage, and full budgets. Run 2026-12-11, [results](../testing/p12-hosting.md#part-8s-small-worlds-2026-12-11-and-12). The maintainer then set three more steps before 4.6 resumes (2026-12-12):
   - trace the troll's two slow posts at 100 subscribers, from the nodes' decisions, before any change to when files are retried or in what order;
   - a small world built to bring about the three numbers that never came into play (8 sources a fetch, the short waits, a stalled part), whose values stay as they are, provisionally;
   - fix what these show.

   The trace (2026-12-12) found two causes, fixed by the [amendment of 2026-12-12](#amendment-2026-12-12-authors-in-turn-and-a-busy-source-left-out). The node tests built for the three numbers ([results](../testing/p12-hosting.md#the-three-numbers-brought-about-2026-12-12)) found one defect, fixed: a stalled part was kept while its file waited out its own wait ([as built](#as-built-a-stopped-transfers-part)). The 100-subscriber troll case and its control ran again on the fixed code and met the marks ([results](../testing/p12-hosting.md#the-troll-at-100-subscribers-on-the-corrected-code-2026-12-12)), so the measured runs follow, with no broader exploratory round.
5. 4.6's measured runs resume, parts 1 and 8 first, with their marks unchanged but for part 8's "No failed file is starved", amended 2026-12-12 to judge delivery apart from turnover.

Part 1's runs of 2026-12-10 and 11 finish and are reported as they ran, on the code before this amendment.

### The maintainer's answers (2026-12-11)

1. **The order of room:** as proposed.
2. **What counts as use:** (a), only the owner opening a file protects it.
3. **When copies go:** once a source sends, with safeguards against transfers that stop or lie ([above](#when-copies-go-for-a-file)).
4. **New posts and "not held":** short source waits, with bounded retries and credible evidence that the file exists ([above](#a-files-own-wait)).

The draft counted a busy answer, the author's node naming holders and an unchecked claim as evidence. With answer 4 they no longer count: only what this node checked against the hash.

### As built: room in order

The first of the three PRs. What counts as use, when copies go and the file's own wait are unchanged until theirs.

- **Records before copies.** An ordinary record that fits its community's room, but not the budget left, lets the community's copies go. That happens in the record's own transaction, and only once the record has passed every check, so nothing goes for a record that fails one. The automatic copies go before the files the owner opened, the least lately used first, and never the author's own files. Copies go whole, so a little more may go than the record needs. Each copy that goes is recorded (`TurnedOver`, with `for_record`) and counted. A record that even the copies can't make room for is passed over as before, and counted; its community is behind.
- **Catching up counts the copies.** A community behind is given its passed-over records again once its free room, copies counted, is a tenth of its room or a small record, whichever is larger. So a community that fell behind only because its copies filled the budget catches up.
- **The owner's own record** takes the budget left and the community's copies, as any record does; then room other communities hold past their shares, as an essential record does; then the community's other ordinary records, never hers. If only her records and essential ones are left, her node refuses it and tells her: "no room for it: this community's share holds only your own posts and records it can't do without; raise its budget". That's counted, and the community isn't marked behind for it.
- **The owner's records go last** wherever ordinary records are removed: for an essential record, and when a community's records are trimmed to its share.
- **Turnover for a wanted file** lets go of the automatic copies first. An automatic copy never takes the room of a file the owner opened; only a file she opened does.
- **Recorded:** copies let go for records, records passed over, and the owner's records refused, in the node's counters. Which wanted file each copy went for (`TurnedOver` gaining the wanted file) comes with the PR on when copies go, and each subscription's behind state by the hour with the small worlds' harness.

Node tests: `a_budget_full_of_copies_still_takes_new_posts_and_the_owners_own`, `an_automatic_copy_never_takes_an_opened_files_room` (in `tests/community_distribution.rs`), `records_take_room_from_copies`, `opened_files_go_after_the_automatic_copies` and `the_owners_records_go_last_and_never_for_her_own`. Part 8's authors had Alice's budget as a workaround until the small worlds confirmed the owner's own post is no longer refused there; they now have a subscriber's (2026-12-12).

### As built: what counts as use

The second PR splits in two: what counts as use first, then when copies go, with its safeguards.

- **Only the owner opening a copy protects it.** Turnover for a wanted file never lets go of a copy the owner opened since that file was wanted. A copy that came since, or was sent to another node since, is no longer protected: it only sits later in the order, least lately used first. So a file Kim's node missed earlier still gets room once every copy has been used since.
- **Each copy let go names the file it went for** (`TurnedOver`'s `wanted`; none when it went for a record).
- Unchanged until the next PR: the copies a fetch needs go when it's picked, before anything arrives.

Node test: `only_opening_protects_a_copy_from_a_file_wanted_before` (fails as built before: file 3 got no room).

### As built: when copies go

- **Copies go as checked bytes come.** When a wanted file doesn't fit, its fetch is handed the copies that may go for it, picked as before. None goes when the file is picked. As each run of its bytes passes the hash check, the free room it was given takes them first; once they outgrow it, the next copy goes, least lately used first. With none left to go, the fetch stops there (`Outcome::NoRoom`, which says nothing about the source).
- A fetch nobody sends lets nothing go, so a troll's files can't push out good copies. A fetch that stops has let go only what its checked bytes needed.
- A copy the owner opened after it was picked stays, and so does one gone already, for a record say: neither makes room for it.
- A file already on disk for another reason takes all its room at once, as a file that came whole.
- What went is deleted from the disk once the round's fetches end.
- **Bad data was already handled.** The "why" above says a fetch's bad data counts only in the node's record of that peer. In fact a fetch already did what a piece check does: a source whose bytes fail the hash, for a file any community names, is no partner of those communities for 30 days, its claims aren't taken for 7, and its work stops counting (`ContentStore::record`, tested by `bad_data_of_a_community_file_marks_its_sender_in_the_community`). Its sending ends there, so nothing more goes for it.
- A transfer that stops keeps what came: see the next section.

Node tests: `a_fetch_nobody_sends_lets_nothing_go` and `a_fetch_that_stops_frees_no_more_than_what_came_needed` (both fail as built before: file 1 went when the file was picked).

### As built: a stopped transfer's part

- **A stopped transfer keeps its part.** When Kim's fetch of a community file stops partway, the checked bytes that came stay on disk for the next try, which asks only for the rest. Her node keeps the part in memory, as a follower's fetch does: after a restart the store collects it.
- **A part counts in the budget,** as a copy does: in what the community holds, and in what it wants with the rest of the file. Its file's next pick takes only the rest. No record takes a part's room: records take only whole copies' room.
- **A stalled part goes first.** A part that has had no new bytes for a set time is the first to go for another file's room, before any whole copy, and goes as that file's bytes come, as copies do. A try that brings nothing doesn't restart its time. A stalled part whose own file may be tried in the same round stays, because that try may bring the rest. A file waiting out its own wait may not be tried, so its part goes as stalled (fixed 2026-12-12: before, a ready peer that might be a source kept the part, so in a community of any size a stalled part almost never went first).
- The set time is a sim setting, `SimSettings::community_part_stall`, 6 hours by default (`PART_STALL`), which outlasts a failed file's first two waits (2 and 4 hours, part F). The small worlds choose it.
- **When parts go anyway:**
  - a community left: its parts go at the fit;
  - a community behind on its records: its stalled parts go at the fit, as its records come first;
  - the disk under its floor: parts go first, the longest without new bytes first;
  - a community over its share after the owner lowered a limit: its parts go first, before any copy.
  - A part also goes when its file comes whole, or when its fetch stops because the subscription stopped.
- **The record.** Each part let go is recorded (`PartLetGo`, with the file it made room for, if any), and counted in the distribution diagnostic: parts kept, and parts let go with their bytes. The owner's view counts parts in what a community holds.

Node tests: `community_stalled_part` (2026-12-12, step 5 of the order of work) at the 6 hours as built, against a control whose parts never stall; it found the waiting file's part kept, and fails without the fix. And `a_stopped_fetch_keeps_its_part_and_a_stalled_one_goes_first`, in a file of its own as it moves the test clock. Its first run found the case of a stalled part whose own file is tried in the same round, after the file whose room counts on it: the part went for that room while its own file resumed from it, which put the budget over by the part. The test fails with either rule turned off: stalled parts first, or a part whose file may be tried left out.

### As built: a file's own wait

- **A cycle asks at most a set number of sources.** One fetch of a community file asks at most `SimSettings::community_cycle_sources` sources, 8 by default, in the order they're ranked: known holders, a few peers at random, the hosts the author's node named, then the authors' nodes.
- **A fetch that brought nothing makes the file wait.** That is a fetch where some source was asked, none sent a checked byte and none was busy. No source is asked for the file until its wait ends, not even one never asked. The wait is `community_file_wait` (15 minutes by default), doubled after each such fetch up to `community_file_wait_cap` (8 hours). A fetch with a source busy adds nothing, and nor does one where a source sent part of the file before it stopped.
  - The wait sits apart from the failed file's place behind the rest (part F). A claim or a name from the author's node puts a failed file back in its place, as before, but ends neither the file's own wait nor the doubling.
  - It goes when the file comes, a week after its last fetch that brought nothing, or when the community is left.
  - Files the owner opened wait the same way. The starvation guard picks only among files not waiting.
- **Credible evidence.** Each source that sent checked bytes of a file in a fetch that didn't complete counts once, by community. Evidence from a source not counted before ends the file's wait at once. The same source's again ends nothing. The doubling built up stays: the next fetch that brings nothing waits longer.
  - In ordinary distribution today, nothing brings evidence while a file waits. No piece check of a claim runs, and a waiting file isn't fetched. So for now evidence comes only from a fetch before the wait, and serves the short waits. Whether a claim should be piece-checked, a busy holder's say, is the maintainer's to decide once the small worlds show whether evidence comes soon enough.
- **Short waits.** While a post published in the last 7 days names the file and the node holds evidence of it, a peer's "not held" makes it wait `community_short_wait` (15 minutes), not the 2 hours. That happens `community_short_waits` times at most for the file (3). Short waits count no strike: the first ordinary wait after them is the one the peer's strikes say. A failure to reach a peer still waits as before.
- **The record.** The failed-ask diagnostic counts fetches cut to the cycle's sources, fetches that brought nothing, picks passed over as the file waited, sources first counted as evidence and waits they ended, and short waits.
- All five numbers are starting values the small worlds choose.

Node tests:
- `a_file_waits_after_a_fetch_that_brought_nothing`, in a file of its own as it moves the test clock. It fails with the file's wait turned off, and with the short waits turned off.
- Database tests for the doubling and the cap, for evidence ending a wait once per source, and for the short waits' bound and strikes.
- A unit test for which fetches brought nothing.
- Two earlier tests now say how a file's own wait meets them. In `community_failed_asks`, the troll's files come once 8 hours pass, as each fetch of theirs that brought nothing made them wait longer, and Alice's new post is no evidence they exist. `community_sources`' test of a file no peer holds runs Kim's node with no file's own wait: it tests what a source's word does alone, and with the wait the file would wait 15 minutes after Bob's no, claim or not.

## Amendment (2026-12-10): ordinary distribution now, preservation later

### Why

Stage 4 as accepted gave every subscriber two jobs: help spread a community's content, and keep all of it alive after its author has gone. The second job is why every subscriber counts every file's copies. Each round, Kim's node asks 3 of its peers which of up to 256 of the community's files they hold, each peer once an hour, so every subscriber ends up asking every other about the whole catalogue every hour: about 1,100 questions a node a day at 60 subscribers. It then checks the answers a piece at a time. None of those questions is demand. Jimmy asks Kim about a file he usually holds already, to count it.

Two rules exist only because of the counting. If Kim answers "not held" within 10 minutes of saying she holds a file, Jimmy takes it for a lie and ignores her claims for 7 days. The claim hold of 2026-12-09 tried to keep honest nodes clear of that rule, and in a busy community it stopped them letting anything go ([results](../testing/p12-hosting.md#the-claim-hold-and-the-per-file-upload-limit-2026-12-09-and-10)).

The maintainer's review of 2026-12-10 gives the two jobs to different people, as [Doc 20 §7](../20-p12-organic-communities-working-design.md#7-replication-growth-and-fading) and [Doc 23 P12.3D](../23-p12-3-subscriptions-synchronization-and-hosting.md) first set out: founders/admin and moderators maintain the community, and subscribers host within their resources.

### Who does what

| Who | In stage 4 | In the preservation stage, later |
| --- | --- | --- |
| **Alice, the author** | Her node always keeps her own files. | Tells the administrators when she's leaving, and whether she's deleting her posts. |
| **Kim, a subscriber** | Keeps what she fetched, serves it to anyone, and lets it go freely when she needs the room. Nobody counts her copies. | The same. |
| **Jimmy, a volunteer** | As Kim. | Offers storage, takes on files the administrators ask him to keep, and keeps them until he's released from it. |
| **The administrators** (Founder/Admin, Doc 20) | Not there yet: stage 9 founds communities. | Know which files need keeping and who keeps them, ask volunteers, and check that what's kept is still kept. |

These are responsibilities, not kinds of node: one node can have several.

### Stage 4: ordinary distribution

Stage 4 covers ordinary distribution, actual demand, finding sources, the first spread of new content and storage turnover. It also shows that content goes on being served by participants while its author is temporarily offline.

1. **The author keeps her files.** Alice's node holds the files of her own posts under an own-post hold as well as the community's, so turnover, a lower community budget or the disk floor never takes them; only her delete does. A post is hers on her node when it was written through it rather than received from a peer, and the hold is tied to that post: a delete takes it only when signed by the post's author, however it arrives. Unsubscribing or pausing keeps the files, served as her own posts are: leaving isn't deleting. They don't use the community budget, and the per-file upload limit counts them (built in part A, 2026-12-10).
2. **The first spread.** Kim's node fetches a new post's media when its record arrives, within her budget, as followers' nodes do for authors they follow ([Doc 13](../13-hosting-roles-and-follower-swarm.md)). Alice's node sends at most a set number of whole copies of one file an hour (amended 2026-12-09); stage 4's run sets the number. As built in part B (2026-12-10): a post published in the last 7 days is new (`SimSettings::community_new_for`, which 4.6's run may change), its files fetched newest first, each once; one let go later comes back only if Kim opens it. Older files come when she opens them, or in her first fill.
3. **Demand.** A file's demand on Kim's node is what happened to it there lately: downloads other nodes made of it, and Kim herself opening it. Being asked whether she holds it isn't demand, and neither is a piece check. Her node counts this for itself and publishes none of it. As built in part B: it keeps, for each community file, when it was last used, sent whole to another node or opened, and when it came. Until the app reads communities (stage 6), only tests and `osp-sim` open files.
4. **Finding a source.** Kim knows a file exists from its post's record, which reaches every subscriber while the file itself doesn't. Her node asks first the peers that sent it a checked copy lately, then those that said lately that they hold the file, then a few peers at random, as amended 2026-12-07. Asking a peer for the file is the question: a peer that holds it starts sending, and one that doesn't says so at once, as briefly as it would answer "do you hold it?". So no question goes before a download, and nobody asks about the whole catalogue on a timer (choice B below). When none of them has it, she asks Alice's node. Nothing in ordinary distribution asks a directory: records, profiles, sources and hosting notifications all come from the community's own nodes, so a directory being down changes no download.

   **Asks that fail** (the maintainer's second review, 2026-12-10). Nothing in ordinary distribution doubts a node's honesty. A peer that says it doesn't hold a file, or can't be reached for it, isn't taken for a liar, whatever it said before in a first-fill answer or a hosting notification: the 10-minute rule and the claim hold stay off. Only bad data counts against a source. What stays is the evidence against sources, kept for each file and bounded: a source that said no for a file, or couldn't be reached for it, isn't asked for that file again for a while. As built, that's 2 hours, and on its own it lets a file nobody has cost a lot. A troll could post a video and pull her node's network cable to watch the nodes get confused (the maintainer's example). Each subscriber would ask every reachable peer, up to 32, and her node, again every 2 hours while the post counts as new: about 400 failed asks a node a day for that one video, a third of what the timed survey asked. So the wait grows (part F): a second no from the same source for the same file waits 4 hours, a third 8, and after that 8 hours each time, starting values 4.6's spec may change. The wait is one source's for one file, never the file's across all sources: a source that hasn't turned the file down is asked at once, so a new peer is tried as before, and so is fresh word that someone holds it. The wait ends when that source says it holds the file, sends a checked copy of it, or is named by the author's node; the waits on an author's node end when a newer post or profile of hers arrives, as she's back. The video then costs a node under 170 failed asks the first day and about 100 a day after.

   A file the node tried and failed to fetch waits behind the wanted files it hasn't failed on, so a troll's files don't take the places the rest need: a node fetches at most 2 files of a community a round. Three things keep that from going too far (the maintainer, 2026-12-10). The files Kim opened always come first, failed or not. Fresh word that someone holds a failed file (a peer's claim, a name from the author's node) puts it back in its place at once. And a failed file isn't starved by new posts arriving all the time: in every 4th round with failed files waiting, the first place goes to the one tried longest ago, among those with a source it may ask (a starting value 4.6's spec may change). The price falls on an honest author back from a long outage: her file can take up to 8 hours longer to spread. 4.6 measures that recovery, and a troll posting many files, not only one.

   **As built in part F (2026-12-10)** (`db::community_copies`, `db::community_failed`, `community_distribution.rs`). A word against a source for a file is a no (a fetch's "not hosting", a `have` answer without it, a piece check it couldn't back), an attempt that couldn't reach it, or one that failed otherwise: a connection kept from before that no longer answers is how a node first meets a pulled cable, so it counts as out of reach. Only a word that comes once the last wait ended makes the wait longer; one while it waits starts the same wait again. A source's words against a file are counted for a week after the last, as long as a post counts as new. The wait ends, and they're forgotten, when that source claims the file (a first-fill answer, or a `have` answer when counting), a piece of it checks out, a download from it completes, or the author's node names it; for the author's node, when a record or profile of hers published after the word comes from a peer. A fetch that a source answered busy doesn't make its file a failed file: a holder busy now isn't a file nobody can send, and busy waits are their own ([§4.2](#42-community-peers-and-partners), busy peers). The order applies to new posts' files, and to the first fill's, which has no guard as it ends; the guard's place is the first after the files Kim opened. A node counts its guard's rounds in memory, so a restart begins the count again. Under ADR 0051's variants B to E the known-holder test reads the same waits. Counted in `CommunityDiag::failures`: failed asks by cause and outcome; waits by length, and words while waiting; waits ended early, by why; files failed and failed again, lifted by a claim or a name, and recovered, with the time since their first failure; rounds with failed files waiting, the guard's rounds and picks, and its rounds with nothing to pick. The decision `FailedPicked` records each failed file picked again, and whether the guard picked it. `osp-hosting growth` joins each fetching node's `Fetch` and `Attempt` decisions to count the whole files sent by why the receiver wanted them, follows each copy's last use to show what last kept the copies turnover let go and those still held at the end, and reports failed asks a subscriber a day against the timed survey's 1,100. Node tests: `community_failed_asks` (a troll's six files and the cable; the waits growing; an untried file before the failed; a claim lifting one; the guard; the author back, and a file Kim opened first) and `community_large_catalogue` (600 files: 3 questions, 256 known, 344 unknown, the room filled, the fill ended).
5. **Reaching the author.** The post's signature names Alice. Her signed profile names her node and its media endpoint, with a binding the endpoint signed (ADR 0024): it's how her followers reach her, so no new address is published. Kim's node gets the profile from its peers, with no directory: a peer that serves a community's records also answers, for an author of posts it holds, with the newest signed profile of hers it holds, and Alice's node answers with her own. A node that takes a post whose author's profile it lacks asks the sender for it, so the profile spreads with the posts. Kim checks it as a follower checks an author who moved (ADRs 0009, 0010): signed by Alice, newer than any she holds and not dated ahead of her clock, by a key Alice hasn't revoked, with the endpoint's binding. When Alice changes her node or endpoint, her newer profile replaces the old one as it spreads. If her node doesn't answer where Kim's copy says, Kim asks her peers for a newer profile before giving up on it. Built in part D (2026-12-10). Posting in a community is consent to have the author's profile passed on to that community's participating nodes, and to nobody else (the maintainer, 2026-12-10); `discoverable` still governs only directories and listings. So a node answers `profiles` only for a question from a community media endpoint that carries that endpoint's binding (ADR 0024), the check part E's holder naming uses too, and only for someone with a live post in the community there. After each round's pulls of a community, a node asks one of its reachable peers at random, from its media endpoint, about up to 16 authors of posts it holds whose profile it lacks or whose node didn't answer. An author is asked about again an hour after the first ask, then twice as long each time, up to a day, until a newer profile comes, so an author with no profile anywhere costs little. Profiles passed on are kept apart from followed people's (`community_authors`), out of every list and search, and go when the author's last post there goes. A fetch offers the authors' media endpoints after every peer (`SourceTier::Author`), under the same evidence against a source as a peer, and a file no peer may send but an author's node may is still picked. An author's node that couldn't be reached, or whose attempt failed (a kept connection gone quiet, say), makes the profile stale, and the peers are asked about her once due. With counting on, none of this runs, so the earlier runs repeat as they were. Counted in `CommunityDiag::profiles`, `conns.profile` and the selection's author tier. Alice's node serves the file, or when it's busy names holders as [below](#who-can-be-named-as-a-holder).
6. **A newcomer's first fill.** When Kim's node first subscribes to a community, or comes back after unsubscribing with its room empty again, it surveys the community's files once and fills its room with the files fewest of its peers hold. The survey goes in steps within the allowance the timed survey had: 3 questions a round, each peer asked at most hourly, 256 files to a question. It asks about each file a set number of peers, not all of them, and stops when the room is full or every file has been asked about once. A file counts as scarce only once that many peers have been asked about it and few said they hold it. A file not yet asked about is unknown, not scarce, and isn't fetched as scarce. With 100,000 files and 8 peers a file, covering everything once would take about 3,100 questions over two days, and a newcomer's room usually fills long before. The timed survey asked about 1,100 questions a node a day, with no end. A newcomer with a small circle asks every peer it has, each at most hourly, so its survey goes slower: with 3 peers, 3 questions an hour. A file asked of fewer peers than the set number stays unknown until new peers join the circle, and they're asked in turn. The survey's progress is kept across restarts. It's one bounded operation: it ends when the room is full, when every file has been asked about the set number of times, or at a deadline after subscribing, whichever comes first, and it never starts again for that subscription. 4.6's spec sets the number of peers a file, the order and the deadline. The copies make the newcomer useful early: a member who wants one of those files may get it from her node, and serving it, requested, needed and checked, is the work that earns standing (ADR 0048). Asking and holding earn nothing. The answers are hints, not counts: a peer that later says it no longer holds a file isn't doubted for it, as it lets copies go freely. A peer that lies can only change which files a newcomer fetches first (choice C below). As built in part C (2026-12-10), with provisional numbers 4.6's spec may change: a file counts once 3 peers were asked about it (`FILL_PEERS`), and the deadline is 48 hours of the node's online time (`community_fill_for`), so a node switched off doesn't lose its fill. Files are asked about a few at a time: those already asked of the most peers first, so some become known early. The fill begins as a subscription becomes active with its declaration made. It asks about the community's files that the node doesn't hold, never had and that aren't a new post's, which the first spread fetches anyway. It fetches after new posts and opened files, the files fewest peers hold first, in the room left; the files it found count in what the community wants, so its share grows within the fair split, and the owner isn't told the community wants more room. The first file that doesn't fit ends it, and turnover never makes room for it. It ends as covered only after a peer's whole list of posts has been read once, as a large community's records come over several rounds. The answers also serve as the claims sources are picked by (§4.4, amended 2026-12-07), and with counting off nobody is doubted for them. Unsubscribing forgets the fill, so subscribing again later begins a new one.
7. **Turnover.** When Kim's room is needed for a new post or a file she opened, her node lets go first of the copies used least lately, the oldest first. A copy from her first fill counts as used when another node downloads it from her, so scarce files still wanted stay and those nobody asks for go first. Turnover happens at once, with no wait and no check, as nobody is counting anyone's copies. The owner's limits, the disk floor, an author's delete and unsubscribing let copies go as they do now. As built in part B: a copy used since the wanted file was posted or opened isn't let go for it, so turnover never trades a file in use for an older one; a wanted file no copy can go for is passed over, and the owner sees that the community wants more room than its share.
8. **The author temporarily offline.** While Alice's node is away, her files stay reachable from the subscribers that hold them. Stage 4 shows this for content in circulation. It doesn't promise it for every old file: once all the subscribers' room has turned over, an old file may be on its author's node only, until the preservation stage.

**The measured run (4.6), amended.** Beside new posts spreading, turnover and the author and founders temporarily offline, it measures:

- A newcomer's first fill, in a community with a large catalogue: far more files than its room holds and than one question covers. The questions it sends, within the allowance; how many files it found scarce and how many it left unknown; and how soon its room fills and the fill ends. Part F adds a node test of the same.
- With Alice's node offline, so it names nobody, a file Kim wants that only subscribers outside her peers hold: whether and how soon she gets it.
- How well the bounded introductions connect the community: of the subscribers holding a file, how many a newcomer can reach after 1, 7 and 30 days. Introductions and referrals keep their limits. Reasoning about how few steps apart the nodes are is a guess; these two marks are what test it.
- Transfers by cause, three kinds kept apart (second review). **Viewing demand:** Kim opening a file, and the fetches that causes. **Automatic prefetch:** the first spread of new posts and the first fill, and their fetches. **Distribution transfers:** the copies each node sends to others, counted by why the receiving node wanted them. The sending node doesn't know why and isn't told: a request carries no reason, so serving a file reveals nobody's viewing. The run's harness sees both ends and joins them. Built in parts B and C: each node counts files picked and fetched, and their bytes, by cause, and the copies turnover let go (`CommunityDiag::distribution`); each fetch and each copy let go is a recorded decision (`Fetch` with its cause, `TurnedOver`); part 1's report shows them by day. Each first fill counts its questions and answers and how it ended with what it knew (`CommunityDiag::fills`, decision `FillEnded`), and the online time it took. Part F adds the sends by the receiver's cause.
- What keeps a copy (second review). Turnover keeps the copies used lately, and a copy counts as used when another node downloads it, for whatever reason. So for each copy turnover let go or kept, the report shows what last counted as its use: its owner opening it, a send for someone's viewing, or a send for someone's automatic fetch. It shows how much of what stays was kept by automatic fetches alone: whether popular content stays because it's wanted, or only because nodes fetch it on their own. Turnover's rule doesn't change until this is measured (part F).
- Asks that fail ([item 4](#stage-4-ordinary-distribution)): a node's failed asks a day, by why the file was wanted and how each ended (not held, unreachable, busy), against the timed survey's 1,100 or so questions a node a day. With a troll that posts many files, not just one, and pulls the cable: the failed asks of all nodes together, and how much the troll delays other authors' new posts against the same world without the troll. With an honest author offline for a day and back: how soon after her return the subscribers that want her files have them, and whether any failed file waits past its starvation guard (part F).

The run's authors post as their nodes' identities, with valid signed profiles, so authors' profiles (part D) and hosting notifications (part E) are exercised; part E makes `osp-hosting` post that way.

Introductions stay as bounded as they are: nobody needs to reach every subscriber. The structured diagnostic events that explain each mark are built with each part's code, not after the runs: each mark reads from counters and recorded decisions the run writes, not from a script written afterwards.

**The aims, amended.** Aim 1 becomes: *content doesn't depend on its author or the founders being online.* Content in circulation stays reachable from subscribers while they're away, and nothing goes through them once a subscriber has other peers. Surviving an author's departure moves to the preservation stage. Aim 2 becomes: *content spreads by real demand.* New posts reach subscribers quickly without overloading their poster, a newcomer's first fill goes to the files with the fewest holders, and turnover lets go of what's least wanted first. Keeping scarce files for good moves to the preservation stage. Aims 3 to 5 stay as they are.

### Who can be named as a holder

Subscribing is taking part in the community's distribution, within the limits Kim sets, with no separate consent for each file (the maintainer, 2026-12-10). It makes her node discoverable as a holder inside the community, not outside it. Doc 20 keeps community replication apart from private viewing: the line falls at subscribing, not at each file.

| Who | Named as a holder |
| --- | --- |
| A private visitor, reading without subscribing | Never. It downloads privately, through throwaway endpoints, and holds nothing for others. |
| A subscriber | To the community's participating nodes only, within the limits referrals have. |
| A resharer that hosts | Outside the community too, under Doc 13's rules. |
| A preservation volunteer | In the published list of keepers, for the files it agreed to keep (stage 9b). |

When Alice's node is busy, it names a small random sample of subscribers that recently announced they hold a complete copy for community distribution (amended 2026-12-10, [below](#hosting-notifications)), by their relay-only community media endpoints and nothing else. It names them to any node that asks as a participant, by the participation 4.2 already establishes: from its own community media endpoint, as a node sending `introduce` does, with that endpoint's binding, as `profiles` is asked ([item 5](#stage-4-ordinary-distribution), part D). That includes a newcomer that isn't yet Alice's peer: restricting names to existing peers would hold newcomers back, and recognized membership isn't needed (the maintainer, 2026-12-10). The sample is small, rate-limited across all files together rather than per file, and stays the same to that asker for a bounded period, as a day's referrals do, so asking again, or about other files, doesn't keep exposing new holders. A private visitor is pointed only at hosts public by choice, as Doc 13's interim rules point strangers. A name is a lead, not proof: Kim moves on when that node no longer has the file.

#### Hosting notifications

Amended 2026-12-10, from the maintainer's proposal. Kim's node downloads through throwaway viewing endpoints, so Alice's node can't tell who took a copy from it, and it doesn't need to. Once Kim's node has obtained, checked and kept a complete file for community distribution, it tells Alice's node so in a separate hosting notification from its stable, relay-only community media endpoint, with that endpoint's binding, as a follower's node tells an author it holds a copy ([Doc 13](../13-hosting-roles-and-follower-swarm.md), ADR 0025). Downloads stay on viewing endpoints, and nothing in a notification says which download it followed. That doesn't make the two unlinkable. A notification soon after a download from Alice's node lets her node guess which viewing endpoint was Kim's, and so the other fetches that endpoint made in its life. The relay, which sees the same IP address behind both, can link them outright (ADR 0024). Those are fetches of that community's files from Alice's node, mostly ones Kim's node announces anyway. To blur the timing, a notification waits a random time of up to an hour after the copy is kept, a starting value. It works the same whether the file came from Alice's node or from another subscriber, so Alice's node learns of the distribution swarm as it grows, not only of those it served.

A hosting notification is a community-scoped, bounded and expiring hint for finding sources. It isn't a promise to keep the file, and it earns no standing (ADR 0048). Only a subscriber's node sends one, for a file it holds for that community; a private visitor never does. Nothing in it is periodic: no catalogue polling comes back, and neither does the claim hold.

It reuses the follower swarm's mechanism where it fits. The social protocol's `hosting` itself can't be reused as is: it goes to the author's public node, carries the sender's person profile, which would name the subscriber by identity, and covers posts in the author's outbox only. The community protocol gets its own pair of questions between media endpoints, bound as `profiles` is: `hosting` (community, file) and `who_hosts` (community, file). What carries over: the author's node checks a piece of the copy from the announced endpoint before it first names it, as it checks a resharer's, within an hourly allowance of checks, and a copy whose check failed isn't named; announcers are kept in a bounded table a file, as hosting resharers are; the names given are a draw that holds for the day; and the fetching node takes named hosts as sources of that one file, as a follower takes the hosts an author names.

The bounds, starting values 4.6's spec may change:

- **Sending.** One notification a file, when Kim's node comes to hold it for the community, to the media endpoint the author's newest profile held names (part D), after a random wait of up to an hour. One whose author's profile hasn't come yet waits for it, up to 7 days. One the author's node doesn't answer is tried again at most 3 times, an hour apart, then dropped. Before each try, Kim's node checks that it still holds the file for the community, subscribed and not paused; if not, the notification is dropped. None is sent when a copy goes: the announcement expires on its own. Notifications waiting to go are a bounded queue, at most 1,024 a node, the oldest dropped first past that.
- **Checking.** Alice's node checks a piece of an announced copy before it first names it, at most 60 checks an hour, the oldest announcement first. One not yet checked is never named; one still unchecked when its 7 days end expires unchecked. A check that fails drops the announcer, and it isn't named for that file.
- **Keeping.** Alice's node keeps up to 64 announcers a file, each for 7 days from its notification, and drops the oldest first past that. There are no rechecks: a copy announced again starts its 7 days again.
- **Naming.** Kim's node asks `who_hosts` after Alice's node answered busy for a file. Alice's node names at most 3 of the announcers whose check passed, by a draw that holds for the day for that file and asker, from that file's set for the day of at most 16, and at most 8 names a day to one asker across all files, as referrals are bounded. Kim's node tries them for that file only, under the evidence against sources, and moves on when one no longer has it.

**What the binding check proves, and what it doesn't** (the maintainer, 2026-12-10). `hosting`, `who_hosts` and `profiles` are answered only for a question that carries a media endpoint's binding (ADR 0014), from that endpoint. The binding is signed by both the endpoint's key and the public ID's, and the question must come from that endpoint, so it can't be forged or borrowed: the asker holds that endpoint's key, and some public ID's key bound it, and a throwaway viewing endpoint, which has no binding, gets nothing. That's endpoint authentication, not proof of community participation. Subscriptions and their declarations stay on the subscriber's node (4.1), so Alice's node can't check that the asker subscribed, holds anything or is anyone's peer, and anyone can make a public ID, a media endpoint and a binding in a moment, at no cost. The check keeps out private and casual viewers, not a determined scraper. A scraper with many fresh keys is held back only by the bounds: names come 3 to an answer and 8 a day to one asker, and each file's names for the day come from a set of at most 16 of its announcers, so however many keys ask, at most 16 a file are named in a day. It still learns of more subscribers over the days than one honest asker would. A hosting notification is likewise no proof that its sender subscribed; the piece check shows only that it serves the file. Checking participation itself waits for stage 6's membership, and isn't part of stage 4.

Measured with it, in 4.6 (part E's diagnostic events): notifications queued, sent, retried and answered, and dropped by why (no longer held, queue full, out of tries, no profile in time); received, checked (passed and failed), unchecked at expiry, kept and expired at the author's node; `who_hosts` questions and the names given; at the asking node, names received, their attempts by outcome, stale names (no longer hosting, or unreachable), and files completed from a named node; and the author's upload of her community files, against a control with notifications off.

**As built in part E (2026-12-10)** (`community_hosting.rs`, `db::community_hosting`). A notification is queued when a community fetch completes, or finds the file already held, to the node of each other author of a post using the file, and goes after a random wait of up to `SimSettings::community_hosting_delay` (an hour). A paused subscription's notifications wait with it, and unsubscribing forgets them. The author's node checks at most 4 announced copies a round within its 60 an hour; one out of reach or busy is checked again an hour later. `who_hosts` becomes due when a failed fetch found an author's node busy, whether it was asked as a peer or as the author's node, and is asked once the busy wait ends: at most 4 a round, and once a day a file. Named hosts are a source tier of their own (`SourceTier::Named`), after the peers and before the authors' nodes, for a day. Viewing endpoints are kept apart by what they're for (`ViewingFor`: an author's posts watched privately, or a community peer's), so the same key can't share one. None of it runs with counting on. With `community_hosting_notes` off, subscribers neither send nor ask: the control, `osp-hosting growth --no-notifications`. Counted in `CommunityDiag::hosting`, `conns.hosting` and the selection's named tier; the decisions `Named` and `AnnouncerChecked` are recorded with the run's others. `osp-hosting`'s founder now posts as her node's owner, with its signed profile, so parts D and E run there.

**Accepted:** a participating node can, over time, learn of a good part of a community's other participants this way, as with referrals ([4.2](#42-community-peers-and-partners), "What referrals don't stop"). The bounds slow it and make it cost participation; they don't prevent it.

A file Kim opens as a subscriber is held and served like any other community file, and named only inside the community. Holding a file isn't proof that she watched it: her node also fetches new posts and its first fill on its own.

**A private cache isn't hosting** (second review, 2026-12-10). What a node keeps from watching privately is its `cache`, served to its owner's devices only ([ADR 0024](0024-watching-found-posts-without-your-identity.md), ADR 0012). It's never announced and never named, and it earns nothing. A `have` answer covers only community holds (`holds_for_community`), so a cached copy never answers one. Community hosting is only what a subscriber's node holds for a community it's subscribed to: served to whoever asks for it, announced to the author's node, and named only inside that community. Downloading or opening a file never makes a node a host by itself; subscribing does, for that community's files only. Kim subscribed to Gardeners and watching a Knitters post is a private visitor to Knitters, as anyone is. Her node's community fetches and its private viewing never share a viewing endpoint: as built, community fetches lease them per peer endpoint and private viewing per author. That makes it harder to tie a hosting notification to what she watched privately, not impossible: the relay sees every one of her node's endpoints come from the same IP address, and timing can still suggest links (ADR 0024 lists what each party sees). Part E's tests check that only a subscribed node's community holds are announced, and that the two kinds of viewing endpoint stay apart.

### The preservation stage

Long-term preservation, authors leaving and the administrators' coordination move to a stage of their own after founding, with their own ADR ([Doc 42](../42-p12-build-plan.md)). Settled now (the maintainer, 2026-12-10):

- **Administrators coordinate preservation; they don't control distribution.** Participants go on exchanging records and media directly with every administrator offline, and no download goes through an administrator.
- **Leaving isn't deleting.** A signed delete is honoured and spreads. An author leaving, or her node shutting down, starts the preservation of what she leaves published. She tells the administrators first if she can.
- **Two kinds of storage, kept apart.** Ordinary storage is the community budget, Kim's to turn over freely. Preservation storage holds files a volunteer agreed to keep. It has its own limit, isn't turned over by demand, and is let go only when the commitment ends or the owner lowers the limit: the owner's limit is still a limit. Administrators' nodes need some of it too.
- **Accepting a hosting request earns no standing.** ADR 0048 stands: only serving a member something its node requested, needed, received and checked counts. Accepting an assignment, downloading the files, offering storage and passing availability checks don't. Administrators must never be able to make members by handing out hosting work.
- **Where a departed author's files are kept is published.** The administrators publish which files of departed authors are kept, and by which nodes, as a community record every subscriber syncs. Kim looks a file up on her own node and asks a keeper, so the administrators never learn who wants what, and it works with every administrator offline.
- **A receipt isn't a hosting commitment.** Stage 6's receipt signers are natural helpers in a new post's first spread, but signing a receipt and taking on a file to keep are separate acts. A member short of storage can still sign for a legitimate post. Stage 6 sets the rules.

Left for its spec:

- **An author who vanishes without warning.** Alice's disk fails before anyone copied an unpopular file. How the administrators notice (her node away for days: an offline node is a fault), what they can still find, and how much protection a community gives a file before anyone leaves, such as one kept copy of each file once it's a few days old. What each level costs.
- **Administrative succession.** What the administrators know (files needing keepers, commitments, departures) is kept by every administrator, so losing one loses nothing. A vacancy is filled by stage 8's replacement election, and coordination waits meanwhile while commitments go on being kept.
- **Checking keepers.** The copy counting and piece checks built for stage 4 come back here, for administrators and volunteers, about committed files only.
- **Steering credit.** An administrator who chooses who keeps rare files also chooses who serves them when a member later downloads one, and serving counts as work. How keepers are chosen so that can't grow sock-puppet members.
- **The keepers list** (approved in principle in the second review, 2026-12-10). A keeper's consent to have its endpoint published; each entry an authenticated commitment, and who signs it; expiry and renewal; withdrawing, and changing endpoints; administrators replacing stale commitments; an author's signed delete overriding preservation; conflicting or outdated entries. The list is a lead for finding a source, not proof that a keeper is online or still holds the file: Kim moves to the next keeper. Ordinary distribution never waits on the list or on an administrator.

### What becomes of the code and tests

**Stays for stage 4,** as built, with its tests running as now:

- Subscriptions, pausing, unsubscribing and declarations (4.1). Peers, partners, referrals, introductions and busy peers (4.2, `busy.rs`). Holds and serving (4.3). The budget and records within it (4.5, `community_budget.rs`). Tests `community_sync`, `community_holds`, `community_peers`, `community_budget`, `community_leaving`, `community_rejoining`, and stage 5's.
- Picking sources (`rank_sources`), a checked download confirming a copy, and the evidence against sources with its retry controls: a peer that said it doesn't hold a file avoided for that file (for longer each time, part F), the penalty for bad data, busy waits and the referral retry. Test `community_sources`.
- Room for several files at once (`ROOM_FILES`) and the per-file upload limit (`FileSends` in `store.rs`), with the files wanted now being new posts, opened ones and a newcomer's first fill.
- The `have` question and the claims it records, asked once for a newcomer's first fill, and fetching the files with the fewest holders first, ranked by what peers said rather than by confirmed copies.
- Authors' profiles passed on, and authors' nodes as the last sources: how often a fetch falls back to the author's node, and how often her profile goes stale.
- Hosting notifications and the holders a busy author names ([hosting notifications](#hosting-notifications)): their traffic, the hosts discovered, stale announcements, successful referrals, and how much they take off the author's upload.
- Part 1's harness (`osp-sim` `growth.rs`), the diagnostic counters (`community_diag.rs`, `diagnostic.rs`, `graph.rs`, `selection.rs`) and the fixed test clock.

**New for stage 4,** built in this order, one PR each, each with its diagnostic events:

1. The own-post hold on the author's community files (part A).
2. The timed survey and counted releases off for ordinary subscribers, with turnover by recent use in their place and transfers recorded by cause (part B). They go together: with the releases off and nothing else letting go, a subscriber's room would fill and take no new posts. Built 2026-12-10: counting is `SimSettings::community_counting`, off by default and on in the tests and `osp-sim` worlds that study it; `osp-hosting growth --counting` runs part 1 as the earlier runs did.
3. The first fill, its bounds and its progress kept across restarts (part C, built 2026-12-10).
4. Authors' profiles passed on by peers, and asking the author's node (part D, built 2026-12-10).
5. A busy author's node naming holders within the community, from hosting notifications (part E, as [amended](#hosting-notifications)), and `osp-hosting`'s authors posting with signed profiles (built 2026-12-10).
6. The second review's controls and measures (part F): the wait that grows on a file's failed asks, with files turned down waiting behind the rest ([item 4](#stage-4-ordinary-distribution)); sends counted by why the receiving node wanted them, and what last kept each copy; failed asks counted by cause and outcome; and a test of a newcomer joining a community with a large catalogue. Tests: a troll's many files, opened files first, fresh word lifting a failed file, and the starvation guard (built 2026-12-10).

Then 4.6's revised acceptance spec, for the maintainer's review before any measured run, then the run.

**Moves to the preservation stage,** kept in the code and in CI, and off for ordinary subscribers (`SimSettings::community_counting`, since part B):

- The survey on a timer (`survey_copies`): `have` to 3 peers every round about up to 256 files. The estimating checks (600 a day, 2 a file), claims and confirmations (`db/community_copies.rs`), and the 10-minute rule.
- Letting go of a counted copy: the random delay of up to 72 hours, the fresh `have` and piece checks before it goes, and a cancelled release kept 7 days (`run_due_releases`, `release_checked`). Also the target of 3 confirmed copies.
- ADR 0051's scarcity variants (`scarcity.rs`, `db/scarcity.rs`), none chosen.
- Tests `community_copies`, `community_scarcity` and `community_claim_hold`. The fault world, the grid, estimates at scale and the late-files diagnostic in `osp-sim` (`faults.rs`, `grid.rs`, `scale.rs`, `estimates.rs`, `late.rs`), with the liars and partial-file hosts they model.

**Superseded for stage 4:**

- Every subscriber counting every file's copies all the time. Fetching by fewest copies stays only for a newcomer's first fill, from what peers said once.
- Scarcity ranked over age and popularity (Doc 23's row on old unpopular and new scarce content): turnover now goes by demand and age.
- Letting go first the copy with the most confirmed copies elsewhere.
- The claim hold, off by default since 2026-12-10.
- The parts of 4.6's marks that test scarcity: part 4 (many nodes letting go at once), part 5 (subscribers telling lies), and estimates and decisions. They come back, rewritten, in the preservation stage.

Every result in [the measured run's report](../testing/p12-hosting.md) stays, as the record of the design that was tried and why it changed.

### Choices in this amendment

The maintainer answered all three on 2026-12-10.

- **A. Where the preservation stage goes.** **Right after stage 9**, as stage 9b. Founding brings the first real administrators and stage 8's vacancy elections, and every later stage, and the integrated run, can then count on preservation. Not chosen: after stage 11, once vacancies and confidence reviews have their full rules.
- **B. A file Kim wants with no holder she knows of.** The maintainer asked how Kim can know of a file nobody has. She knows it from its post's record, which reaches every subscriber, but not who holds it. And, as the maintainer put it, the ask for a file should be the download: **Kim asks peers for the file itself**, and one without it says so as briefly as it would answer a question. Not chosen: a separate question about the one file first.
- **C. What a subscriber fetches beyond new posts.** **New posts as they arrive, and once, when it first subscribes, the files its peers hold fewest copies of** ([item 6](#stage-4-ordinary-distribution)). In the maintainer's words, the best time to poll is on first joining a community: a newcomer wants to earn standing, and polling shouldn't go on forever. Older files otherwise come when opened. Not chosen: filling the room from the newest posts back, and new posts and opened files only.

### The maintainer's acceptance (2026-12-10)

Accepted, with these clarifications, made above:

- **Naming holders** ([who can be named](#who-can-be-named-as-a-holder)). Alice's node names them to any participating node, newcomers included, by the participation mechanisms that exist; recognized membership isn't needed. Samples are small, rate-limited across files, stable for a bounded period, and name relay-only media endpoints only. Participants gradually learning of other participants is accepted and stated.
- **The first fill** ([item 6](#stage-4-ordinary-distribution)). It allows for small circles and the hourly allowance a peer, keeps its progress across restarts, and stays one bounded operation.
- **Sources.** The evidence against sources and the retry controls stay.
- **Measuring** ([4.6](#stage-4-ordinary-distribution)). Automatic transfers are counted apart from viewing demand, and the diagnostic events are built with the code.
- **Holding isn't proof of viewing.**
- **Stage 9b's** detailed design waits for that stage.

### The maintainer's second review (2026-12-10)

Accepted with part E's [hosting notifications](#hosting-notifications), part F and the waiting of failed files behind the rest. The maintainer approved the direction and asked for seven points. What each changed:

1. **An unfamiliar author's profile.** Already so: Kim gets it from her peers, with the posts ([item 5](#stage-4-ordinary-distribution), built in part D). Added: nothing in ordinary distribution asks a directory.
2. **Privacy boundaries.** Added: [a private cache isn't hosting](#who-can-be-named-as-a-holder). Only a subscribed node's community holds are announced or named; downloading or opening a file never makes a host; community fetches and private viewing don't share viewing endpoints. Part E's tests check it.
3. **The first fill.** Already bounded, incremental and within the old survey's allowance; it stops when the room is full, and unknown isn't scarce ([item 6](#stage-4-ordinary-distribution), built in part C). Added: a test with a large catalogue (part F), and 4.6's newcomer joins one.
4. **Files beyond Kim's peers.** Already measured. Added: Alice's node is offline for that mark, so it names nobody, and the referral limits stay as they are.
5. **Asks that fail.** Already: no 10-minute rule or claim hold, and the evidence against sources stays. Added: [the wait grows](#stage-4-ordinary-distribution) on a file's repeated failed asks, and files turned down wait behind the rest, so a troll who posts and pulls the cable can't make the nodes thrash (the maintainer chose this over measuring first). 4.6 counts failed asks against the old survey's.
6. **Three kinds of transfer.** Added: viewing demand, automatic prefetch and distribution transfers counted apart, and what last kept each copy, so the run shows whether popular content stays because it's wanted.
7. **The keepers list.** Approved in principle. Added to stage 9b's spec: consent, authenticated commitments and expiry, beside withdrawal, endpoint changes, conflicts and deletes. Ordinary distribution never waits on the list or an administrator.

Each mechanism comes with the structured events that explain its marks (part F builds those for points 3, 5 and 6).

The maintainer accepted it with these clarifications, made above:

- **The growing wait is one source's for one file,** never the file's across all sources. New sources and fresh word that someone holds a file are used at once.
- **Opened files keep their priority,** and **failed files aren't starved** by new posts arriving: one place in every 4th round. 4.6 measures recovery after an honest author's outage.
- **A troll posting many files,** not one: 4.6 measures the failed asks of all nodes together and the delay to others' posts.
- **Endpoint authentication isn't participation:** [what the binding check proves](#hosting-notifications) and what it doesn't, with a cap of 16 names a file a day.
- **Timing:** separate endpoints make linking harder, not impossible; a notification waits a random time of up to an hour.
- **Kept from before:** a bounded queue of notifications, an hourly allowance of checks, announcements that expire, and a check that the file is still held before each notification goes.
- **The run's authors post with valid signed profiles,** so parts D and E are exercised.
- **4.6's revised acceptance spec** goes to the maintainer before any measured run.

## Context

Stage 2 lets records travel between nodes that carry a community, but "carry" is a table that tests and a development command fill in. Stage 4 turns it into what an owner chooses: Kim subscribes to a community, and her node pulls its records, keeps a share of its media and serves it to the others, while her phone is in her pocket or off. Four things come with that. Her node finds other subscribers without depending on the founders. It keeps the copies that are scarce, not the popular ones. It lets a copy go without many nodes letting the same one go at once. And it does all this within one storage budget Kim sets, however many communities she joins.

### What stage 4 must establish

Stage 3's kept evidence followed its rules exactly and still lost every recurring relationship at a full store, until the drop order was rebuilt around what it was for ([3.4's results](../testing/p12-discovery.md)). Stage 4's rules are judged the same way: by whether they serve these five aims, not only by whether they run as written. The measured run (4.6) tests each one directly.

1. **Communities survive without their founders.** Content stays reachable from subscribers while the author and founders are offline, and nothing goes through them once a subscriber has other peers.
2. **Scarce content gets replication first.** Files with the fewest confirmed copies are fetched first and let go last, and widespread files don't crowd them out.
3. **Small communities get fair resources.** A busy community can't take a small one's share of storage, sync turns or fetch places, or delay ordinary OSP work.
4. **Subscribers keep control of their hardware.** The owner's budget is a limit, not a target. Pause, unsubscribe and a lower budget take effect whatever the community needs.
5. **Useful work never grants authority by itself.** Partners and checked work are kept on the node as a record of work. They make no one a member, a Reader or a moderator, and give no vote. Standing is stage 5's, from vouches.

What the code has today, checked on main at fc2577e:

- **Carrying** (`db/community.rs`, `community.rs`): `community_carried` lists each community with the peers to pull from. Every 3 minutes the node pulls each community from each listed peer, scopes in a fixed order, at most 10 pages a peer. `osp community carry <id> --from <endpoint>` fills it, behind `community-fixtures`.
- **Records with media:** none. `fixture_note` is text. Community posts with media come with stage 6's placements.
- **Partners** (`db/partners.rs`, ADR 0023): per swarm, keyed by the media's author. At most 4 partners and 16 nodes on record a swarm. Each direction's faded bytes and its days in the last 30 are kept apart. A fetch gives partners 1 of its 3 places (`PARTNER_PLACES` in `sync.rs`, after the gate run of 2026-11-29); the other 2 go to nodes not worked with.
- **Holds** (`holds` table, ADR 0026 step 1): one row per reason a file is kept: hash, kind and an ID (`post`). The kinds are own, replica, distribute, prefetch and cache. A file's bytes go with its last hold. Endpoints serve from lists: the media endpoint the public list (own, replica, prefetch when shared), the hosting key the distribute list, the owner's devices anything held.
- **Quotas** (`storage` in `config.toml`): `replica_quota_mb` (10 GiB) and `cache_quota_mb` (5 GiB). Each counts the files held under it, so a file held twice counts in both and is on disk once. Own media has no quota.
- **Piece checks** (`store.rs`, ADR 0025): a random 1 KiB chunk from a node that says it holds a file, checked against the file's hash. A node without that chunk can't pass.
- **Disk:** `health.rs` reads the free space and reports a problem under 2 GiB.
- **Node profiles** ([Doc 18](../18-node-capability-profiles.md)): not built. There's no profile storage limit to take a budget from, which Doc 42's leaning for choice 1 assumed.

## Decision

### 4.1 Subscriptions

**A subscription is a row on Kim's node,** in a new table `community_subscriptions`: the community, its state, when it began, and the budget limit she set for it, if any. It replaces `community_carried`. The fixture command `osp community carry` becomes `osp community subscribe` and goes on making only test communities until stage 9.

| State | Pulls records | Fetches media | Serves records and media | Keeps its holds |
| --- | --- | --- | --- | --- |
| Checking | the founding record only | no | no | none yet |
| Active | yes | yes | yes | yes |
| Paused | no | no | no | yes |
| (none: unsubscribed) | no | no | no | released |

- **Subscribing** is a request from Kim's app or `osp`, naming the community and at least one node to reach it through: where she found it. Her node pulls the founding record from that node and checks it through ADR 0045's checking path. Until stage 9 the check is the test-only one: a `fixture_founding` in a build with `community-fixtures`. If it passes, the subscription is active. If it fails, or no contact answers within 10 minutes, the row is removed and nothing else is left: no holds, no peers, no declaration (Doc 23's gate).
- **Subscribing twice does nothing new.** An active subscription stays as it is. Subscribing to a paused one resumes it.
- **Pausing** stops all of the community's network work at once, serving included, and keeps its holds and records. Transfers in progress for the community stop: a fetch of a file wanted only by the community is cancelled, and a serve of a file the node holds only for the community is cut off. Transfers for anything else go on, including a file the community shares with a reshare or a followed author's post. Other nodes asking a paused node get the answer for something it doesn't have.
- **Unsubscribing** takes effect at once, before anything is sent. The node stops pulling, fetching and serving the community, releases its community holds (bytes go if no other hold keeps them), forgets its peers and cursors for it, and signs a withdrawal, public too if Kim held recognized membership (below). It doesn't wait for anyone. Records are removed as 4.5 says, so subscribing and unsubscribing again and again leaves nothing that builds up. Partner records stay and fade as they do now, so work Kim did isn't wiped if she comes back within their 30 days. Nothing is restored automatically if she does.
- **Viewing, opening or discovering a community never subscribes,** and never adds the viewer to anyone's peers (4.2). Only the subscribe request subscribes, and it's never sent as a side effect.
- **The phone isn't needed.** All of it runs on the node.

**The participation declaration** (Doc 36, decision 35). On subscribing, the node signs a `participation` record with Kim's identity: the community, nothing else, and the usual `actor` and `published`. On unsubscribing, it signs a `withdrawal` naming the declaration. Both are in the membership scope, which stays closed: they're kept on Kim's node and served to nobody. Building them now means a subscription has its declaration from the first day, and stage 6 doesn't have to reach back to subscriptions made before it. A declaration is a low-cost statement, not Sybil resistance (decision 35), and grants nothing.

**Subscribing stays private; leaving membership doesn't** (the maintainer, 2026-12-04). Subscriptions, pauses and unsubscriptions of someone who never held recognized membership in the community stay on their own node: the declaration and its withdrawal are never published, and stage 6 doesn't change that without the maintainer. Leaving *recognized* membership is different. Other nodes count Kim as a Reader from her public vouchers, so a private withdrawal would leave her standing, and anything it lets her do, running on every node until they expire. So when Kim unsubscribes and her node's view shows she has held recognized membership in the community (founding standing or vouchers) since her last public withdrawal, it also signs a public `membership_withdrawal` and queues it for delivery: since the node stops all of the community's work at once, the withdrawal is pushed to peers it knew, with bounded retries, until three hold it, without Kim staying subscribed or hosting anything. When she subscribes again, it signs a `membership_reactivation` naming it, once the community has caught up and at least 24 hours after the withdrawal (leaving never waits). Both are [ADR 0048](0048-community-standing-and-sponsorship.md#leaving-and-rejoining)'s, built with 5.3. Pausing signs neither.

### 4.2 Community peers and partners

Kim's node keeps three kinds of relationship with the nodes of a community, each established by something different:

| Relationship | What establishes it | What it's used for |
| --- | --- | --- |
| **Potential peer** | A contact: where Kim subscribed, a founder listed in the descriptor (stage 9), or a referral | Tried, in a bounded newcomer place, until it answers or its tries run out |
| **Reachable peer** | Kim's node reached it and it served at least one record of the community that passed the checking path, in the last 14 days | Pulled from and fetched from; the only peers Kim refers to others |
| **Working partner** | Independently checked useful work, ADR 0023's record | Tried first, in 1 place of 3 |

**Asking isn't any of these.** A node that sends Kim's node `ids`, `get` or `have` gets its answer and nothing else: it isn't added to any table, isn't referred and isn't counted. So a private viewer, or anyone reading the community's open records, never becomes a peer anyone can be pointed to by asking.

**Potential peers.** At most 32 a community. Each gets at most 3 tries, at least a day apart. One that answers with a checked record becomes reachable. One that doesn't answer in its 3 tries is dropped and not taken again from a referral for 30 days. When the table is full, a new referral is dropped, not an old one waiting for its tries, so a stream of referrals can't push out the ones still waiting. At most 8 potential peers come from any one referrer a day.

**Node-wide,** at most 1,024 potential peers and 256 tries a day, shared among the communities in turn, so subscribing to many communities doesn't multiply the work without end. A full node-wide table drops new referrals as a full community table does.

**The owner can always add a contact,** with `CommunityContact { community, endpoint }` (in `osp` and the app's advanced settings). It becomes a potential peer whatever a referral's 30-day exclusion says, and lifts it. If the tables are full it takes the place of the newest referral still waiting. A failed referral never stops Kim reaching a node she chose herself.

**Reachable peers.** At most 64 a community and 4,096 on the node. One that hasn't served a checked record for 14 days is forgotten. When the table is full, the one with the oldest checked answer goes.

**Referrals:** a `peers { community }` request on `osp/community/0`. Bob answers with up to 8 of his **reachable** peers, chosen at random each day and the same 8 all day to anyone asking, so asking again learns nothing new. He answers only nodes that are reachable peers of his own, so a node has to have served Bob checked records of the community before he refers anyone to it. Never potential peers, and never nodes that only asked. A referral is a lead: never evidence of work, never a partner, never permission for a direct link (ADR 0018). Every peer is reached through its media endpoint, which is relay-only (ADR 0045 choice 5), so no address is given out.

**What referrals don't stop.** An operator running many identities, each subscribed and serving real records so it's reachable to many subscribers, collects 8 referrals a day per identity and per subscriber it's reachable to. Over time that can list a good part of a community's subscribers, by media endpoint. The bounds slow it and make it cost real serving; they don't prevent it. Subscribers are told that other subscribers can see their node carries the community (4.7). How far this matters is part of the P15 review of Sybil resistance in community discovery ([roadmap](../06-roadmap.md)). Stage 4 adds no reputation system for it: it uses only the bounded newcomer places, independently checked work and earned relationships OSP already has.

**Partners.** ADR 0023's tables, with the community as the swarm: the swarm key is `community:` and the community ID, so it can never be mistaken for an author's key. Two kinds of work make a partner:

- **Media:** a complete download of a community file, every chunk checked, either way, as now.
- **Records:** a `get` answer whose records all passed the checking path and that Kim lacked. Records she already had, or that failed, count for nothing. Each record counts as its size in bytes. A record counts only if a recognized member's standing is behind it. A voucher or a receipt is checked after it's stored, and counts with what came beside it once it's found valid ([ADR 0048](0048-community-standing-and-sponsorship.md#which-records-are-work), amended 2026-12-30 and 2026-12-31).

The rest is ADR 0023's: at most 4 partners and 16 on record per community, each direction and its days kept apart, fading with ADR 0011's record. Stage 5 reads "served me, on which days" from this record for vouching; stage 4 only keeps it. A partner is a record of work and nothing more (aim 5).

**Who Kim pulls from and fetches from:** in each round, 3 places: 1 for a partner, 1 for a reachable peer she hasn't worked with, and 1 for a potential peer due a try, at random among each kind. A place with no one of its kind goes to a reachable peer. A busy or absent node gives its place to the next at once, as in ADR 0023. The same rule picks sources for a file. So a newly referred node gets its first chance within a day or so of being referred, without waiting to be seen answering first. (As built, a file's sources are its reachable peers, picked as amended in [4.4](#44-scarcity-first) on 2026-12-07.)

**Nothing about Kim's partners or peers is sent anywhere** but the 8 referrals above, which name peers and say nothing about work.

#### As built (accepted 2026-12-02)

Three details this section left open, decided while building 4.2 and accepted with the maintainer's clarifications:

**1. Which endpoint asks.** Kim's private viewing and her ordinary pulls (`ids`, `get`) keep their throwaway viewing endpoints, so Bob can't tell a pull is hers. Community referrals use her node's stable, relay-only media endpoint: Bob can only refer to, and answer, a node he knows by that endpoint, and Kim has consented to taking part by subscribing. Neither endpoint shows Kim's IP address or her machine's identity.

**2. Introductions, so two new subscribers find each other.** Bob can't learn of Kim from her pulls, and he refers only to his reachable peers, so a newcomer would wait for someone else to name her: two subscribers who found the community through the same contact would never reach each other. So when Kim asks a reachable peer for referrals, she first sends `introduce { community }` from her media endpoint. Bob takes her as a **potential** peer, nothing more, within the bounds referrals have: none if his table is full, none of a peer lately excluded, and at most 8 introductions a community a day, all introducers together. He tries her in his newcomer place; she becomes reachable to him only by serving him a checked record, and only then is she referred, and told of others when she next asks, a day later. `peers` stays a question that changes nothing, so a private viewer is still in no table. An introduction is a lead, like a referral: it's never evidence of work, never standing.

**3. What keeps a peer reachable, and what earns standing.** A quiet community sends nothing new, so a peer would stop being reachable after 14 days though it's there. So when Kim's node picks a potential peer, or a reachable one that hasn't served her anything checked for a day, it first asks for the founding record and checks it. That keeps the peer reachable. It isn't work: repeatedly exchanging a record both nodes hold must never build standing, which stage 5 reads as evidence.

| Activity | Keeps a peer reachable | Earns partner standing |
| --- | --- | --- |
| Serving a valid founding record Kim already holds | Yes | No |
| Serving a record Kim lacked that passes the checking path (the founding record while subscribing included) | Yes | Yes, its size |
| Serving media Kim lacked, every chunk checked (4.3) | Yes | Yes, as ADR 0023 |
| Answering `peers` or `introduce` | No | No |
| Sending an introduction or a referral | No | No |

**Bounded work.** Each community's round has its 3 places, each trying at most 3 candidates when one is busy or absent: at most 9 attempts a community a round, and communities take turns at the front each round. A potential peer's attempt is one of its 3 tries, a day apart, and one of the node's 256 a day. A reachable peer that didn't answer isn't picked again for an hour. The partner place draws only on reachable peers, so the same applies to partners. The founding-record check rides on the connection the pull opens, at most once a day a peer and only for a peer picked into a place, so at most 4,096 a day on the node. Referrals and the introduction are asked of a reachable peer once a day once it has answered with a referral, and again sooner after an unsuccessful ask, as amended below.

**Amended 2026-12-07: retrying an unsuccessful ask for referrals.** The diagnostic's newcomers who stayed short of peers made 178 referral asks in their first day, and 176 were answered empty: Bob answers only reachable peers of his own, so the first ask usually comes before he has tried Kim, and she waited a day to ask again. Now, after an unsuccessful ask (an empty answer, a failed connection or out of time), Kim asks that peer again at least an hour later, up to 6 times a peer and community in a rolling 24 hours: never more than 7 unsuccessful asks in any 24 hours. Once a peer answers with a referral, it's asked a day later, as before. Retries draw on the node's 64 a rolling 24 hours, every community together; first asks don't. A retry is the same exchange as a first ask, `introduce` then `peers`, so Bob's bounds on introductions apply to it unchanged: it resets no introduction limit, potential-peer limit or exclusion. What triggers an ask doesn't change: a pull from that reachable peer that served a checked record. Nor do the limits on referrals taken, 8 a referrer a day, or on who is answered.

**Amended 2026-12-07: busy peers (run D).** A node with all 32 of its places for strangers taken closes a new connection as busy, and one serving all the community requests it takes at once answers busy. As built until now, nothing that asked heard the first as busy. The connection pool's own close hid the peer's reason, so a piece check filed it as out of reach and dropped the copy's confirmation, and source picking then left the holder out for 2 hours. A download filed it as failed, a pull's peer waited an hour as unanswered, and a potential peer's try counted toward its exclusion. Run C's diagnostic found 1,209 of day 5's 1,455 "out of reach" piece checks were of peers online. Now each kind of answer means only what it says:

| Answer | What it means | What Kim's node does |
| --- | --- | --- |
| **Busy** | The peer is occupied for now | Asks that endpoint again later, after the wait below |
| **Not hosting** | The peer doesn't hold the file | Notes it against the file, as in 4.4 |
| **Out of reach** | No answer | The connectivity rules as they are |
| **Bad data** | Bytes that don't match the hash | The penalties of 4.4 and 4.5, as they are |

- **One wait for each endpoint,** shared by every protocol and community, since they share the places that were full. After a busy answer, Kim's node asks nothing of that endpoint for 3 minutes. Another busy answer at the end of a wait doubles the next wait, up to 30 minutes, and any answer that isn't busy ends the wait. Busy answers to asks made before the wait began leave it as it is. Each wait is jittered by up to a fifth, so nodes turned away together don't come back together. The waits are kept in memory, so a restart forgets them at the cost of one busy answer each.
- **Pulls:** a reachable peer that answered busy isn't counted as unanswered, so it doesn't wait the hour. It waits out its delay instead, and its place goes to the next candidate at once, as before.
- **Potential peers:** a busy answer spends one of the peer's 3 tries and one of the node's 256 a day. It never counts toward an exclusion. If all 3 tries failed without a busy answer, the peer is excluded for 30 days as before; if any of them was busy, the peer is dropped with no exclusion, and a later referral can bring it back.
- **Referrals:** a peer in its wait isn't asked for referrals, and no turn is spent on it. A busy answer is an unsuccessful ask, retried as above.
- **Piece checks:** a busy check changes nothing about the copy. A confirmed copy stays confirmed until it expires as usual, and the peer gets no 2-hour leave-out from source picking. Checks of a peer in its wait aren't made, and none of the day's estimating budget is spent on them.
- **`have`, in the survey and before a release:** a peer in its wait isn't asked. A busy answer notes nothing about its claims or the file.
- **Fetches:** a peer in its wait isn't offered as a source until the wait ends. A file whose known holders are all in their waits (or, with no holder known, every peer that might send it) isn't picked for now. That's not the same as having no source: the file is picked again once a wait ends, and the room isn't spent exploring peers in the meantime.

The 32 places for strangers stay as they are: the network works within each node's limits. Nothing here is held against a busy peer.

**Amended 2026-12-07: introductions apart from asks for referrals (run E).** Runs C and D2 found newcomers' introductions turned away. A subscriber takes 8 introductions a community a UTC day, and settled subscribers, introducing themselves again with every ask for referrals, took them within about 2 hours: in run D2, 60 of the 71 newcomers that stayed short of peers were turned away by their contact every time. Bob can't tell a newcomer from anyone else, and a node that says it's new can't be believed, so nothing changes on his side. Kim's node changes what it sends:

- **An introduction is an ask of its own.** `introduce` no longer goes with every ask for referrals. When Kim's node pulls a checked record from a reachable peer, it introduces itself if an introduction is due, and asks for referrals if that ask is due (as amended above), on one connection from its media endpoint when both are.
- **Kim introduces herself while she needs peers.** While she has fewer than 4 usable reachable peers in the community (reachable, with no unanswered pull in the last hour), introductions are due. Once she has 4, they stop, and her asks for referrals go on. They start again once she has had fewer than 4 for an hour. Every peer counts the same, whoever runs it: no endpoint is told apart, the founder's included. 4 is a threshold to try: one more than the 3 peers a newcomer is to find, so a founder among them doesn't stop the introductions early.
- **Bob's answer says what became of it:** accepted (taken as a potential peer), already known (a peer of his already, potential or reachable), or deferred (not taken now: his 8 for the day are taken, his tables are full, or he won't take it). Deferred doesn't say which.
- **Accepted and already known stop repeats for 24 hours.** Kim doesn't introduce herself to that peer again until the answer is 24 hours old. Then she may, if she still needs peers, so a peer that has dropped her since can take her again. After a deferred introduction, one left unanswered, or an answer from a node built before this, which says nothing of what became of it, she may introduce herself to that peer again an hour later, at most 7 times in a rolling 24 hours: as many as a first ask and its 6 retries sent before. A peer in its busy wait isn't sent one, and a busy answer is an unanswered one.
- **Nothing else changes.** Bob's bounds stand: 8 introductions a community a UTC day, 32 potential peers, exclusions. An introduction is still only a lead. None of the answers makes Kim reachable to Bob, a partner or anything toward standing: Kim's node notes an answer only to decide when to introduce itself again. The answers, and when Kim last had 4, are kept in memory, so a restart forgets them at the cost of an introduction each.

**Amended 2026-12-16: [a newcomer's way in](#amendment-2026-12-16-a-newcomers-way-in).** Kim's 7 introductions to a peer, her 7 unsuccessful asks of a peer and her node's 64 retries count by the UTC day, not a rolling 24 hours. Bob tries a peer that introduced itself, or that his owner added, before the leads referrals brought, and keeps the day's last 8 tries for those first tries. A referral that then introduces itself becomes an introduction.

### 4.3 Community holds

- **A new hold kind, `community`,** whose ID is the community ID. One hold per file and community: a file used by three records in one community is one hold. A file used by two communities has two holds and is on disk once.
- **A file is held for a community only while a live record of that community uses it.** When an author's delete takes the last such record, the hold goes, at once and without the stagger (4.4). A hold for another community, or another kind, stays.
- **Serving:** the media endpoint's public list gains files under a community hold of an active subscription. Community content is public (ADR 0045's rights table), so anyone may fetch such a file by its hash, as with a hosting reshare. A paused or ended subscription's files leave the list at once. A file on disk only for another reason isn't served because a community also uses it.
- **For stage 4's tests and run,** `fixture_note` gains an optional list of media references, behind `community-fixtures` like the rest of it. Stage 6's placements use the same hold code.

### 4.4 Scarcity first

**What Kim's node counts.** For each file a live record of an active community uses, the peers *confirmed* to hold it: those that served her a complete, checked download of it, or passed a 1 KiB piece check of it, in the last 7 days. A peer saying it holds a file is a claim, not a copy. Kim counts herself apart: "copies elsewhere" never includes her own.

**This is a local estimate of availability, not redundancy.** A piece check shows that an endpoint could hand over one random chunk when asked. It doesn't show the endpoint holds the whole file, that it will keep it, or that it's independent of the others. Five endpoints could be one operator's, or serve from one disk. Nothing in stage 4 claims more than "copies confirmed lately, as Kim's node sees them". The exploratory run measures how wrong the estimate can be (4.6). It found retirements passing on one operator's endpoints counted as separate copies, and files lost when he went: a known limitation, carried to P15 (choice 2).

- **`have { community, blobs }`**, a new request on `osp/community/0`: up to 256 hashes, answered with which of them the node holds under that community's hold. It gives claims. It answers as for anything else a node doesn't have for files held only under other holds, or under a paused subscription.
- **Piece checks have two budgets, kept apart** so estimating never uses up what releasing needs:
  - **Estimating,** to rank what to fetch: at most 2 checks per file a day, and 600 a day for the node.
  - **Releasing** (below): up to the target plus 2 checks for the file being released, at the moment it's checked, and at most 8 releases being checked at once on the node. With the target of 3 (choice 2), that's 5 checks a release and at most 40 at once.
- A failed check is a mark against that peer, as in ADR 0025.

**What to fetch.** Files a community wants and Kim doesn't hold, fewest confirmed copies elsewhere first, at random among equals so subscribers don't all fetch the same one. A file with no claim at all and a file with no confirmed copy are both scarce. Old or unpopular files aren't ranked lower for being old or unpopular. Fetching stops at the community's share of the budget (4.5) or when every wanted file has at least the target number of confirmed copies elsewhere (choice 2).

**Amended 2026-12-07: picking a file's sources.** The diagnostic's run A found that nearly every failed fetch asked only peers that had already said they don't hold the file, and that one node picked the same file up to 212 times in a day. As built until now, a fetch asked every reachable peer in random order, whatever Kim's node had heard of each. Now, when Kim's node fetches a file:

1. It asks first the peers whose copy it confirmed in the last 7 days, then those that claimed the file in a `have` answer in the last 2 hours, at random among equals.
2. Then at most 3 peers it knows nothing current of, at random, so a new peer, or one not asked lately, can still be found to hold it.
3. It leaves out a peer that said in the last 2 hours that it doesn't hold the file (a `have` answer without it, a piece check it couldn't back, or a fetch it said it doesn't host), or that couldn't be reached for it. A claim or a passed piece check after that brings the peer back at once. A word against the file that is newer than a confirmation outweighs the confirmation here.
4. It doesn't pick a file that every ready peer is left out for, and goes on to the next. The file is picked again once a peer claims it or a piece of it checks out, a new peer is ready, or the 2 hours pass. A file already on disk for another community needs no source and is picked as before.

Two hours is two `have` periods, so a peer asked each hour stays out while it keeps saying no. None of this is held against a peer: not holding a file is its right, and its claims, partner standing and reachability stay as they were. Only the order of sources changes, and which files are picked. What confirms a copy, the target, the estimating budget and the referral limits don't change. A fetch's "not hosting" doesn't end a confirmation in the count of copies, as a `have` answer without the file does: the count belongs to scarcity, which this amendment leaves alone. The 2 hours and the 3 peers explored are provisional, measured by run C.

**Letting a copy go.** There are three ways, kept apart:

| Why | What the node does |
| --- | --- |
| **The node's own optimizing:** a community's share is full and a scarcer file wants the room | Waits, checks again, keeps scarce copies (below) |
| **The owner lowers the budget or a community's limit** | Releases at once to fit the new limit, choosing by scarcity: the most confirmed copies elsewhere first, the scarcest last. Scarcity decides the order, never whether the owner's limit holds |
| **Disk under the 2 GiB floor, an author's delete, or unsubscribing** | Releases at once, as below and in 4.1 and 4.3 |

**The node's own optimizing** (Doc 34, decision 16):

1. Pick the held file with the most confirmed copies elsewhere, if that's at least the target.
2. Wait a random delay, uniform over 0 to 72 hours (choice 2).
3. Check again, fresh: a new `have` to its peers, then piece checks of the claims, within the release budget above. Confirmations from before the delay don't count.
4. First check the room is still needed: plan the community's room again now, as the owner may have raised the budget, the scarce file been deleted, other copies let go or the share grown during the wait. If it isn't needed, the copy stops waiting and stays, and may be picked again later. Then let it go only if at least the target number of other endpoints pass a check now. If fewer do, for any reason (peers offline, too few claims, checks failed, the budget ran out), the release is cancelled, the copy is kept, and the file isn't picked again for 7 days. The node never assumes a copy confirmed earlier is still there.

At most 8 files of one community waiting at once, so the checks after the delay stay bounded. A file that doesn't fit holds the free room for itself only while letting go of copies with the target could make it fit; otherwise smaller files use the room, and the larger file is first again whenever room comes, so an oversized file never leaves the share unused. Status says when a wanted file can't get room: the community wants more room than its share.

**Amended 2026-12-09: room for several files at once.** As built until now, the plan held room for one wanted file at a time: one copy waited to be let go for it, and the next file waited behind that copy. In part 1's world at 60 subscribers, with 20 files posted a day, the nodes' budgets were full from day 2, and they freed about 40 files' room a day against the 60 copies the new files needed, while 9 in 10 of the copies held were past the target. Files posted once budgets were full fell short of 3 copies, and under ADR 0051's variant B got none at all. Now the plan holds room for up to 8 wanted files at once, in order, each while copies that could go cover it, so up to 8 copies wait side by side: the 8 above. The first file takes the free room as before, and the owner is told the community wants more room only when the first can't get it. With room for 8, every file reached 3 reachable copies in part 1's world under variants A and B and in ADR 0051's fault world, and no copy let go left its file under 3 copies ([results](../testing/p12-hosting.md#room-for-several-files-2026-12-09)). The delay, the new plan of the room and the fresh checks don't change. A copy is still let go only when its room is needed for a file the community wants, never for being over the target.

**A failed check is judged by what it shows,** so an unreliable connection never makes someone a bad participant: bytes that don't match the hash cost the peer its partner standing for 30 days; a claim it can't back minutes after making it costs it its claims for 7 days; a peer out of reach loses the confirmation and keeps its claim, with nothing held against it; and a peer that let its copy go since it claimed it, as it's free to, loses only the claim.

**Amended 2026-12-09: a copy stays a while after its node says it holds it.** With room for several files, more copies are let go, and an honest node could let one go minutes after naming it in a `have` answer: a peer checking that claim heard "not held" within 10 minutes and took it for a claim it couldn't back (up to 5 times a run in ADR 0051's fault world). Now a copy waiting to be let go stays until 11 minutes after its node last named it in a `have` answer, or after the node started, as it may have named it before a restart: a minute past the 10, for clocks and the network. Its release is put off, not cancelled: when the hold is over, the need is planned again and the copy checked as before. The owner's limits and the disk floor still let copies go at once, as they free room the node doesn't have.

**Amended 2026-12-10: the hold is off by default.** Every `have` answer naming a copy started its hold again, whoever asked. Each subscriber asks each of its peers about every file once an hour, so in part 1's world at 60 subscribers a node was asked about 45 times an hour and named each copy it held about every 80 seconds: a copy waiting to go almost never saw 11 quiet minutes. There, 80 copies were let go instead of 518, and 21 of 100 files ended under 3 reachable copies, 9 with none. In the fault world, where a node is asked about 11 times an hour, releases came hours late and fewer new copies were made ([results](../testing/p12-hosting.md#the-claim-hold-and-the-per-file-upload-limit-2026-12-09-and-10)). The hold stays as a setting for tests, off by default, so an honest node may again answer "not held" within 10 minutes of naming a copy: at most 4 times in a 7-day fault-world run without the hold. The cause is that every subscriber polls every other, which the maintainer's review of 2026-12-10 takes up apart.

**Amended 2026-12-09: many copies of a new post, few from its poster.** With room for 8 files, once budgets were full, about 16 nodes copied each new file within an hour of its posting: each counted no confirmed copy of it yet, and none knew the others were copying it too. That came to about 24 whole copies sent a file posted in a day, 6 of them by the poster's node, against a target of 3. The extra copies stay: new posts are what people come to view, the copies serve them and earn their holders credit, and storage isn't short. What's limited is the poster's upload: a 100 MB video sent 6 times in its first hour is 600 MB from one home connection. So a node sends at most a set number of whole copies of one community file an hour, counted in bytes, so parts of it count too; past that it answers busy for that file, and the node fetching goes to another holder, as it does for any busy one. Piece checks and the owner's followers and devices aren't held to it. It's a sim setting, off as built, until runs set the number.

**Disk under the floor.** The node lets go of community copies with the most confirmed copies elsewhere first, without the delay or the check, until it's back over the floor, and says so in its status. Community holds never push out own posts, replicas or distributions. They come below them, above prefetched copies and the cache.

This mitigates many nodes letting the same file go together; it doesn't guarantee any number of copies.

#### As built (2026-12-03, for the maintainer's review)

Details this section left open, decided while building 4.4:

**1. The budget before 4.5.** 4.4 needs a share to be full, and an owner's budget to lower, before 4.5 builds the budget whole. So 4.4 adds `storage.community_quota_mb` (10 GiB, choice 1) counting community media only, shared by 4.5's level cut: each community wants what it holds plus the files it would fetch, those under the target. A community can then let go of well-copied files for its own scarce ones, and one over its share as others grew lets copies go by the staggered path. 4.5 adds records to the want, the reserve, the per-community limit and the requests.

**2. Who is asked, and how often.** Each round asks up to 3 of a community's reachable peers `have`, each at most once an hour, about up to 256 of the community's files picked at random, so every file's count is refreshed in turn. `have` goes from a throwaway viewing endpoint, like a pull, as it's a question that changes nothing. Piece checks go from the media endpoint, as a fetch does. Each round checks at most 16 claims a community, the files with the fewest confirmed copies first, within the day's estimating budget.

**3. What confirms a copy, and what a failed check costs.** A passed piece check, or a peer sending part of a complete download whose every chunk was checked. Copies are counted per community, as `have` answers per community. A failed check is classified as the store classifies downloads: a hash mismatch is bad data; the piece not found, or refused, is not held (iroh-blobs sends a refusal on this path as `ERR_INTERNAL`, which a node's own fault sends too, so not held never means dishonest by itself); a reset for its limits is busy; anything else is out of reach.

| Check shows | Claim and confirmation | Held against the peer |
| --- | --- | --- |
| Bad data | Dropped | Not a partner of the community for 30 days, its claims not taken for 7 |
| Not held, claimed in the last 10 minutes | Dropped | Its claims not taken for 7 days, its partner standing kept |
| Not held, an older claim | Dropped | Nothing: it may have let the copy go since |
| Out of reach: a timeout, a relay or connection failure | Confirmation dropped, claim kept to be checked again | Nothing |
| Busy | Unchanged (heard as busy from run D on: see 4.2, busy peers) | Nothing |

A peer that answers `have` without a file no longer counts as holding it, and loses nothing. A peer whose claims aren't taken isn't asked `have` meanwhile. It stays a reachable peer either way.

**4. When the owner is told.** "Wants more room than its share" shows when a community's scarcest wanted file doesn't fit and no copy of it waits to be let go. A cancelled release keeps its copy for 7 days, so from the next round the community shows it. Under the disk floor, the status says copies are being let go, and nothing is fetched until the disk is back over it. Copies another hold keeps are never let go for the disk: they would free nothing.

**6. Oversized files and the recheck before letting go** (the maintainer's review, 2026-12-03). The planning rule and the recheck in "The node's own optimizing" above. At release time the community's plan is made again: what it holds past its share, and what its scarcest blocked file lacks. Copies due are checked only up to that need; the rest stop waiting.

**5. Order within a round.** Pulls and the survey of copies go first for every community, then the shares are cut with the copies just counted, then each community's fetches, then the releases due, at most 8 at once. The owner's limits are met at the start of each round and at once when the budget is set.

### 4.5 One budget

- **One setting, `storage.community_quota_mb`** (choice 1), counting every file under a community hold and every community record the node keeps. It's a limit: the node keeps what it holds for communities within it at all times except while it's releasing after the owner lowered it. Like the other quotas, it counts holds: a file held by two communities counts in each of their shares, and once on disk.
- **Shared out by need, the same way tags share the evidence store** (ADR 0046 §3.2a): each community wants the bytes of its records plus the files it would fetch or keep under the target, and the budget is cut level from the top, so a community wanting less than an even share keeps all of it and the rest is shared among the larger ones. A busy community can't take a small one's room. Kim never has to divide it herself.
- **A limit per community,** optional, in megabytes, set from the app's advanced settings. It caps what that community wants. It never raises a share past the budget or past the disk.

**Records within the limit, until stage 12.** Stage 12 brings record retention: which old records a node may drop and keep proof of. Until then stage 4 can't trim a community's records by age or use, so it bounds what comes in:

- **Essential records** are those other records are checked against: the founding record, certified governance (stage 7), deletes, and records another kept record depends on.
- **The essential reserve is a fifth of the community's share, inside it,** never storage on top. A share under 1 MiB has a reserve of a fifth of that, and a share of 0 has none: a community can get nothing. Ordinary records may use the reserve while essential records don't need it. When an essential record needs the room, ordinary records are removed from it in the order below.
- **When a community's records fill its share,** the node stops taking its ordinary records: its cursors stop, and new ordinary records aren't fetched. Essential records still come in while the reserve has room, or can be given room by removing ordinary records. Media is let go first to make room for records, by the rules above, since records are what a community is checked by.
- **When the reserve is all essential records,** the node takes nothing more for that community, and its status says so: "this community needs more room than its share to stay up to date". It doesn't go over.

**Removing records,** when the owner lowers the budget, a share shrinks as others grow, or the reserve is reclaimed:

1. **Only records nothing kept depends on,** so a record that checks something still kept is never removed before it. Deleted records' targets first, as they're never shown anyway, then the oldest. This repeats, so a reply goes before its parent.
2. **Deletes and other essential records stay** while any of the community's records stay. A delete isn't forgotten while the content it removed could still be held or come back.
3. **If essential records alone don't fit,** the subscription is paused and all the community's records are removed, the founding record last. If even the founding record doesn't fit, it goes too. Pausing never lets a community keep more than its share: the owner's limit comes first. Status says why, and resuming needs more room.
4. **Each removal resets Kim's own cursors** for that community to 0, so when she has room again her pulls fetch, by the have/want comparison, only what she removed. **It picks no new epoch** (amended 2026-12-25 by [ADR 0049](0049-community-threads-and-replies.md#60f-sync-for-discussion), change 3). As first built each removal picked one, once for the batch, so peers pulling from Kim started over against what she now had. They don't need to: a record she takes back gets a new, later place in her list ([ADR 0045 §2.4](0045-community-records-and-sync.md#24-sync-ospcommunity0)).

**A community whose records were removed shows nothing until it has caught up.** After step 3, or a resubscription, the node checks the founding record again (the Checking state of 4.1) and shows and serves none of the community's content until it has caught up: for each scope Kim may read, the list of at least one reachable peer read to its end. Scopes she may not read, and closed kinds, aren't waited for, and one peer is enough, so an unavailable peer or a scope out of her reach never keeps the community from recovering. Until then the app shows it as synchronizing, or as unavailable while no peer answers, and the node goes on trying in its ordinary pull rounds. So a delete removed with everything else comes back before the content it removes can be shown again.

**After unsubscribing,** a community's records are removed but for its founding record and Kim's own declaration and withdrawal (with no new epoch, since 2026-12-25). Those remains count against the budget like any record. The node keeps them for at most 100 former subscriptions and within the budget: when either limit is reached, the oldest former subscription's remains go first. Removing them is only removing records. Whether Kim is subscribed lives in `community_subscriptions`, which an unsubscription empties and only her own subscribe request fills, so removing them doesn't undo a withdrawal, restore any role or authority, or subscribe her again.

**No community gets its own worker.** Pulls stay in the one 3-minute loop, one community after another, at most 10 pages each per peer, so twenty communities catching up at once take turns, and a small community's turn comes as often as a large one's. Ordinary follower sync has its own loop and isn't behind them. Media fetches go through the store's background fetches, at most 2 community files at once for the whole node, taken from the communities in turn. They count within `serving.max_upload_mbps` and the existing download limits like any other transfer, behind followed authors' media and anything an owner opened.

#### As built (accepted 2026-12-03, with the maintainer's corrections)

Details this section left open, decided while building 4.5, then corrected in the maintainer's review the same day (items 5 and 8–12):

**1. The share and the room for records.** Each community wants its records, the files it holds and those it would fetch, capped by the owner's limit, and the budget less former subscriptions' remains is cut level, as in 4.4. Records are admitted against the community's *ceiling*: the share it would have if it wanted more, never past its limit. A community wanting only its records would otherwise have a share exactly equal to them and could never take another. The reserve is a fifth of the ceiling. Records growing into the ceiling raise the community's want, so the next round's cut gives it that share. A community whose ordinary records were passed over for room wants all it may have, up to its limit, so the cut gives it its share and others' records past theirs go at once (item 2). Its files past the share then go by the staggered path: media goes first, as this section asks.

**2. Records go at once only when the room is needed:** when the owner lowered the budget or a community's limit, or when what's held leaves another community short of its share. Otherwise a file another community would fetch, which doesn't exist on the node yet, could remove records. Files past a share as others grew still go by 4.4's staggered path.

**3. "The cursors stop" is built as passing over.** When a community's records fill its room (less than 1 KB free, a small record's size; each record is still let in by its own size), ordinary records it lacks aren't fetched, and its cursors move past them, so deletes later in the same list still come in. The community is marked behind. Once it has room again (a tenth of its room, at least 1 KB), its cursors start over, and the have/want comparison fetches only what was passed over. Stopping the cursor itself would have left every delete after the first ordinary record unfetched while the community was full.

**4. What's essential.** On arrival: the founding record and deletes. When removing: these, the owner's own declarations, and any record another kept record depends on. A new table, `community_deps`, records what each record depends on beyond its founding record. Today that's only a withdrawal's declaration; later kinds, such as replies, fill it.

**5. Catching up.** While a community catches up, its founding record is still served: peers check theirs against it, and it can't let a deleted record back. Nothing else is shown or served, files included. Catch-up waits for the administration and content scopes, the ones open kinds use. A community with no peer that answers stays unavailable: no peer means no catch-up (item 11). Resuming a community paused for room puts it back in Checking if its founding record went. A Checking subscription the owner resumed doesn't expire after 10 minutes, and isn't removed by a peer that lacks the founding record. It shows as unavailable instead.

**6. Remains are the founding record, the declaration being withdrawn, and its withdrawal,** and, from 5.3, Kim's own public membership withdrawals and reactivations (ADR 0048), which stay essential like her declarations. Earlier declarations go, so subscribing to the same community again and again doesn't pile them up. Remains give way first: past 100 former subscriptions, or while the subscriptions' wants need the room. Both limits are applied at unsubscribing as well as each round. A former subscription made by subscribing again catches up before it shows anything. Communities with records but no subscription when the migration runs become former subscriptions and are trimmed to remains.

**7. Requests.** `CommunityLimit { community, mb }` and `osp community limit` set the per-community limit. `CommunitySubscriptions` now gives each subscription's catch-up state (synchronizing or unavailable), its records' and files' bytes, its share, its limit, its files and how many are under the target, and the messages for the owner. Pause, Resume, Unsubscribe and Contact were already there from 4.1 and 4.2. The quota itself is still set in `config.toml`; the config request comes with 4.7.

**8. Room is given before a record is checked, and taken from others only after.** Every record, the owner's own included, gets its room before it goes through the checking path, so two records can't both count on the same bytes. Anything removed to make that room (ordinary records, other communities' records past their shares, former subscriptions' remains) is removed in the record's own transaction, and only once its signature, dependencies and authority have checked out. A record that fails a check removes nothing. A record that would wait for one it depends on can't be checked yet, so it may wait only in room it has as it is. With no room at all, a record is only checked and stored nowhere.

**9. The limit holds without exceptions.** The owner's own records count and are refused like any other when there's no room. A subscription can't be made without room for its founding record and its declaration. A community not yet given room (one still checking, or one the owner founds) takes from the budget left, then from former subscriptions' remains, oldest first. A subscription also takes from the ordinary records other communities hold past the shares they'd have with it among them. Only essential records and the owner's own take room from others at once; an ordinary record waits for the round's fit. Records waiting for one they depend on count, by their size, from when they arrive. They keep that room when they're stored, so they count once. Room is computed when the node starts, so nothing comes in before it.

**10. Out of date.** When an essential record that has passed its checks finds no room, an active community is marked out of date. It shows and serves nothing but its founding record until it has room and has caught up again. Its cursor stops before that record, so the record comes once there's room. The owner sees "out of date: needs more room than its share to stay up to date", and `CommunitySubscriptions` gives `out_of_date` as its catch-up state.

**11. What a sufficient catch-up is.** A community whose records were removed has caught up when, in each scope it may read, at least one peer's list has been read to its end, with every record listed stored or refused for good. Then a delete the node held can't be undone by a peer that never had it: removing a delete, when a community is paused for room or left as a former subscription, leaves a tombstone of its target's and author's IDs. A target that arrives later is stored and never shown or served. When the delete itself comes back, the tombstone goes. Tombstones count against the budget (192 bytes each) as essential. If even the founding record and the tombstones don't fit, all go, and the community starts again as a new subscriber would. Deletes the node never held can't be known from any one peer; as for any subscriber, they win when they arrive. A peer's list isn't trusted to be complete.

**12. Bad data in a community's file** (4.4's rule, for downloads). Bytes that don't match the hash, from any download of a file a community uses or holds, cost the sender its partner standing in that community for 30 days, and its claims there for 7. A connection failure costs nothing.

### 4.6 The measured run

In `osp-sim` on the simulated network, with real nodes. The marks go in `docs/testing/p12-hosting.md` before it runs, written against the five aims above, not only the rules.

**First an exploratory run, labeled as such,** to fix the target and the delay (choice 2) and to see how the estimate behaves when it's wrong. It tries targets of 3, 5 and 8 copies and delays of up to 6, 24 and 72 hours, with:

- **Partial-file hosts:** nodes holding part of a file. A piece check of a random chunk passes as often as the share they hold, so they're sometimes counted as copies.
- **Stale confirmations:** nodes that pass a check and then drop the file or go offline.
- **One operator, many endpoints:** several endpoints serving from one store, counted as several copies, and then all going at once.

It records how often a file was counted as having the target and then had no reachable copy.

**Estimates at scale.** It also measures whether the scarcity estimate stays useful when a community has thousands of files and the node can make only 600 estimating checks a day (2 a file): how long a file's count stays unknown or stale after it changes, how quickly a file that lost its copies is found scarce again, and how often a fetch or a release is decided on an estimate older than a day. The limits stay as they are until this is measured.

**Then the measured run.** Scenarios, from Doc 42 and Doc 23's table:

- One community growing from 20 to 1,000 subscribers: the founder's upload, peers and traffic per node as it grows, and whether newcomers and newly referred peers get work.
- One node in 20 communities of different sizes and media, all catching up at once: each one's share, the small ones' sync turns and fetches, and ordinary feeds' response times beside them.
- The author and the founders offline: what's still reachable.
- Many nodes letting copies go at once, with and without the stagger, and under disk pressure: files left with no confirmed copy.
- Subscribers telling lies: claims with no copy, and failed piece checks. They mustn't keep a real copy from being fetched.
- Owners lowering their budgets, records filling a share, and one node subscribing and unsubscribing over and over.
- One node unsubscribing under normal and disk pressure, and one coming back.

Each reports availability (a file has a reachable confirmed copy) and reachability (a fetch of it succeeds), and the node's CPU, memory, disk and traffic.

### 4.7 The app

Behind the Front Page switch in Advanced, as stage 3's screens.

- **The subscribe sheet** says plainly what Kim's node will do before she says yes: it keeps part of this community's posts and media, up to her community budget, and sends them to other subscribers, using her upload; other subscribers can see that her node carries this community and which of its files it holds; it doesn't tell anyone what she reads, doesn't reshare anything under her name and doesn't make her a member. It names the budget, with a link to change it.
- **Each subscription** shows its state and a Pause, Resume and Unsubscribe button, what it holds, and any message from 4.4 and 4.5 ("wants more room than its share", "needs more room to stay up to date", "paused: its records need more room than its share").
- **The community budget** sits under You → Home node, with the space used, each community's share, and the advanced limits. Lowering it says that copies will be released, the scarcest last.

Requests: `CommunitySubscribe { community, contact }`, `CommunityPause`, `CommunityResume`, `CommunityUnsubscribe`, `CommunityContact { community, endpoint }`, `CommunitySubscriptions` (each with state, held bytes, records' bytes, files, files under the target, problems) and `CommunityLimit { community, mb }`. The quota goes through the existing config request.

## Tests

- **4.1:** subscribe, pause, resume, unsubscribe through every state; subscribing twice changes nothing; a founding record that fails its check, or no answer for 10 minutes of test clock, leaves no row, hold, peer or declaration; unsubscribing releases only that community's holds and stops serving at once, before the withdrawal is signed; pausing during a transfer stops the community's fetches and serves and leaves an unrelated transfer, and one of a file also held for a reshare, running.
- **4.2:** a node that only asks (`ids`, `get`, `have`, `peers`), as a private viewer would, is in no table, is never referred and makes no partner; a contact becomes reachable only by serving a checked record; a potential peer gets its tries, at most 3, a day apart, in the third place; a full potential table drops the new referral; at most 8 from one referrer a day; referrals go only to reachable peers and name only reachable peers, 8 at most, the same all day; the tables stay within 32, 64, 4,096 and 1,024 potential node-wide, with at most 256 tries a day; an owner's contact is taken despite a failed referral's exclusion and a full table; partners are made by checked records and checked media and not by records already held; a busy partner's place goes to the next; a community swarm key never matches an author's. As built: an introduction makes only a potential peer, at most 8 a community a day; two new subscribers with one contact in common find each other and go on without it; a founding record served again keeps a peer reachable and never makes a partner; a reachable peer that didn't answer waits an hour. As amended 2026-12-07: an unsuccessful ask for referrals is retried at least an hour apart, at most 6 times a peer in a rolling day, a successful one a day later; retries stop at the node's 64 a rolling day while first asks go on; a retry changes no other table. A fetch asks confirmed holders, then fresh claims, then at most 3 peers nothing current is known of, and leaves out a peer whose latest word is against the file; a file whose only peer said no isn't picked again until a claim comes, and that peer stays reachable with its claims taken. Busy peers: a connection closed as busy is heard as busy by a piece check, a download and a community request, on a pooled connection as well as a new one; a peer's wait is 3 minutes, doubling to 30, ended by an answer; a potential peer whose tries ran out with one busy is dropped, not excluded. Introductions (run E): a node with fewer than 4 usable reachable peers introduces itself, one with 4 doesn't, and starts again after an hour below 4; an accepted or known introduction isn't repeated to that peer for 24 hours, a deferred or unanswered one is, an hour apart, at most 7 a peer a rolling day; an asker that only asks for referrals is no potential peer; an answer from a node built before says nothing of what became of it.
- **4.3:** a file in two communities and a reshare is on disk once with three holds; releasing one leaves the others and their serving; an author's delete releases the community hold and not a replica of the same file; the media endpoint doesn't serve a file under a paused subscription or held only in the cache.
- **4.4:** fetch order by confirmed copies, unknown first; a claim without a passed piece check isn't a copy; a failed check is judged by what it shows, bad data penalized, a fresh claim not backed doubted, an unreachable peer not held to account; an oversized file doesn't leave the room unused, and holds it only while letting go could make it fit; a copy whose room isn't needed after its wait stays; the two check budgets are separate and a release can use up to the target plus 2; a release whose fresh checks find fewer than the target is cancelled, with earlier confirmations ignored; a lowered budget is met at once, scarcest last, with no file having the target; disk pressure, deletes and unsubscribing skip the wait; the 8-file bound.
- **4.5:** the level cut gives a small community all it wants; a per-community limit holds; quotas count holds, disk counts files once; the reserve is inside the share, a fifth of it, and 0 for a share of 0; ordinary records use free reserve and are removed when an essential record needs it; records filling a share stop ordinary intake and leave essential intake within the reserve; a reserve full of essential records stops intake with the status message and nothing over; removal never takes a record a kept one depends on, or a delete while records remain, takes deleted targets first, picks a new epoch and resets Kim's cursors, and a raised budget brings back exactly what was removed; a community whose essential records or founding record don't fit is paused with nothing over the limit, and after it's resumed shows nothing until caught up, so a target never shows before its delete comes back; 1,000 subscribe-and-unsubscribe cycles leave at most 100 former subscriptions' remains, within the budget, oldest first, and removing them leaves Kim unsubscribed with no role; a batch removed in one transaction advances the epoch once; catch-up completes with a scope Kim may not read and one peer offline, and shows synchronizing, then unavailable with every peer offline; with 20 communities, at most 2 community files fetched at once.
- **On the simulated network, with real nodes:** Kim subscribes through Bob and ends up pulling from and fetching from peers other than Bob, with Bob and the founder offline; a newly referred node is tried within a day; a lying peer's claims don't stop a real copy being fetched; Kim unsubscribes and Alice's node, pulling from her, finds what it needs elsewhere; twenty communities catching up on one node leave the small ones' records arriving and the feed responsive.

**Exit (from Doc 42):** the rows of Doc 23's table (part G) that don't need standing or governance, judged against the five aims: a subscriber's phone disconnects and its node goes on; the author or founders offline; growth to 1,000 subscribers without a full mesh; 20 communities on one node; old unpopular and new scarce files under storage pressure; many nodes letting copies go at once; one file under several communities and other holds; unsubscribing under normal and urgent pressure; an author's delete; false hosts and stale claims; busy peers, concentrated partners and a small community; restarts and records out of order; and ordinary OSP unchanged. With the maintainer's rows: a private viewer becomes no peer; a newly referred peer gets its chance; hosts sharing one copy are measured, with no independence claimed; too few fresh confirmations cancel a release; a lowered budget is respected; records filling the room are bounded and reported; repeated subscribing leaves nothing that builds up; pausing stops only the community's transfers; twenty communities catching up leave small ones and ordinary OSP responsive. Returning with unexpired evidence, a founder's departure and restricted scopes wait for stages 5, 9 and 10.

## Choices for the maintainer

All five taken as leaned, 2026-12-02.

1. **The default community budget.** Doc 42's leaning, the node profile's storage limit, has nothing to take: node profiles (Doc 18) aren't built. Leaning: **10 GiB**, the same as the replica quota, a size an SBC node with a 128 GB disk can give, shown on the subscribe sheet with a link to change it, and never past the 2 GiB disk floor. The other choices: 0 until the owner picks one at the first subscription, as ADR 0026 does for Help Distribute (an extra step before the first subscription does anything useful), or a share of the free disk (changes as the disk fills, so the share of each community moves on its own).
2. **The copies to aim for, and the delay before letting one go.** Both explored first (4.6), as Doc 42 asks. Leaning: **start the exploration at 5 copies and a delay of up to 24 hours**, and fix both from it before the marks are written. Five is enough that a node letting one go still leaves four, and few enough that a 20-subscriber community can reach it. A day covers the nodes that let go when they all hit their budget the same evening.

   **Chosen 2026-12-03, from the exploratory run ([results](../testing/p12-hosting.md#results-of-the-exploratory-run-2026-12-03)): 3 confirmed copies elsewhere, and a random delay of up to 72 hours,** for the formal acceptance runs (`TARGET_COPIES`, `RELEASE_DELAY`). Neither finalist qualified on all three seeds, so the maintainer chose from the tables. Five copies over 16 budgets left about half of new files scarce a day after posting, and lost files after retirements on every seed. Three copies with up to 72 hours lost none on two seeds, and on the third lost 2, both retired on checks that counted one operator's endpoints as separate copies. Those losses stay in the results as a **known architectural limitation**, not as successes: a piece check can't tell one machine's endpoints from independent copies (4.4). The replica-independence problem goes to the P15 review before the public release ([roadmap](../06-roadmap.md)); stage 4 adds no identity or machine-verification mechanism for it. The cost of 3 copies, also kept in the results: more hours with no reachable copy when all of a file's holders are away at once.
3. **Partner places.** Leaning: **1 in 3**, ADR 0023's tested value, as `PARTNER_PLACES` is now, for both pulling records and fetching media.
4. **Pausing stops serving too.** Leaning: **yes**, as in 4.1: an owner pauses to get back her bandwidth. The other choice is pausing only fetching and pulling and going on serving what's held, which helps the community more but uses her upload while she has said pause.
5. **Records count against the budget.** Leaning: **yes**. Until stage 12 they aren't trimmed by age; instead intake is bounded (4.5). The other choice was leaving records out of the budget until stage 12, which would let a busy community's records grow past what the owner set.

### The maintainer's review of 4.5 (2026-12-03)

Accepted the seven decisions with corrections, all made in [4.5 as built](#as-built-accepted-2026-12-03-with-the-maintainers-corrections), items 5 and 8–12: room taken from records only once the record that needs it has passed its checks, in one transaction; no catch-up without a peer, and a sufficient catch-up defined, with tombstones for removed deletes; no exceptions to the hard limit, records waiting counted; a community with an essential record refused for room marked out of date and showing nothing; and the community-download penalty fixed before the measured run.

### The maintainer's review (2026-12-02)

Changes asked for with the leanings, all made above:

- **Peers in three kinds** (4.2): potential from a contact or referral, reachable once reached and verified, partners by checked work. A node that only asks for records is none of them, so a private viewer never becomes a referable peer. One newcomer place in three goes to potential peers due a try, so a newly referred node gets its chance. Referrals name only reachable peers, to reachable peers. What referrals don't stop is said plainly, and no reputation system is added.
- **A piece check is an availability estimate, not a replica** (4.4): it doesn't show a whole copy or independence. Releasing has its own check budget, up to the target plus 2, so a target of 5 can be checked. Too few fresh confirmations cancel a discretionary release; earlier ones never stand in.
- **The exploration includes** partial-file hosts, stale confirmations and one operator behind several endpoints (4.6).
- **Records bounded before stage 12** (4.5): ordinary intake stops when a share fills, a fifth stays for essential records, and nothing goes over. Records left after unsubscribing are bounded, so repeated subscribing can't pile them up outside the budget. The budget is a limit, not a target.

Second round, the same day, all made above:

- **The essential reserve is inside the share** (4.5): a fifth of it, 0 for a share of 0, used by ordinary records while free and reclaimed when needed.
- **Potential peers:** 3 tries a day apart and the 30-day exclusion kept, with a node-wide limit of 1,024 and 256 tries a day (4.2). The owner can always add a contact, whatever a failed referral says.
- **Removing records depends on what depends on them** (4.5): nothing a kept record needs, deletes kept while records remain, deleted targets first, then oldest. Each removal resets the node's own cursors, so a raised budget fetches back what went (and picked a new epoch, until ADR 0049's change 3 of 2026-12-25). If even the founding record doesn't fit, the owner's limit wins, and a paused community holds nothing over it. A community shows nothing after removal until it has caught up, so a removed delete can't let old content back in.
- **Former subscriptions' remains** are kept within both 100 communities and the budget, oldest first, and removing them can't undo a withdrawal, restore authority or subscribe the owner again.

Accepted with two details for building, the same day, both made above (4.5):

- **Catch-up waits only for the scopes Kim may read,** from one reachable peer each. An inaccessible scope or an unavailable peer never stops recovery; until enough checked records arrive, the community shows as synchronizing or unavailable.
- **One new epoch per batch:** records removed together in one transaction advance the epoch once. (No removal picks one since ADR 0049's change 3, 2026-12-25.)
- **The owner's lower budget is respected** (4.4, 4.5): released at once, scarcity choosing the order and never whether the limit holds. Optimizing, the owner's reduction, and urgent pressure, deletes and unsubscribing are three different cases.
- **4.2 as built** (the same day): referrals from the media endpoint with pulls kept on throwaway endpoints; introductions, so new subscribers don't deadlock waiting to be named; the founding-record check keeps a quiet peer reachable and never earns standing; 3 candidates a place, failed attempts within the tries, the hour's wait and the node-wide limits. See [As built](#as-built-accepted-2026-12-02).
- **The tests and exit gain the maintainer's rows**, and the run is judged against the five aims of [What stage 4 must establish](#what-stage-4-must-establish), so a rule that works as written but defeats its purpose is caught, as stage 3's first drop order was.

## Consequences

- An owner has one decision to make, subscribing, and one setting, the budget. Everything else is automatic and shown, and the budget holds.
- A community needs no server and no founder online: any subscriber's node serves what it holds, and the scarce files are the ones nodes keep.
- Other subscribers can tell that Kim's node carries a community and which of its files it holds. That's what serving them means, and the subscribe sheet says so. Nobody learns what she reads, and partners and work stay on her node.
- Until stage 12, a busy community can fall behind on a node with a small share: its newest ordinary records stop arriving there, and the owner is told. That's the owner's limit working, not a fault.
- `community_carried` and `osp community carry` go; tests move to the subscription.
- New things an attacker could try: filling Kim's potential peers (bounded, new referrals dropped, 8 a referrer a day); lying about copies to make others let theirs go (a claim isn't a copy until a piece check passes, and a release checks again, fresh); one operator posing as several copies (not prevented, measured, and nothing claims independence); collecting referrals with many identities (bounded and costly, not prevented). Sybil resistance in community discovery is reviewed before the public release, in P15 ([roadmap](../06-roadmap.md)).
