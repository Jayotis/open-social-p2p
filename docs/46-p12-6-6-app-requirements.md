# P12 stage 6.6: app requirements

**Status:** Accepted by the maintainer on 2027-01-01, after an external review, with two corrections that are in it: [someone's profile is passed on for a reply or a reaction only if they said yes](#whether-her-profile-goes-with-it), and [a request for a sponsor](#r5-asking-for-a-sponsor) says what's public and what's private, and posts nothing once it's over. [The answers](#the-maintainers-answers-2027-01-01) to the draft's seven questions are below. Building is authorized since that day, beside stage 6.5's formal round, [steps 1 to 3 first](#order-of-work). **[All five steps are built](#as-built)** and merged the same day, and [checked on two phones](testing/p12-6-6-device-checklist.md). [What builds on stage 5.7](#what-came-with-stage-57-2027-01-01) came after them, once that was finished: replies and sponsors in Activity, *Follow*, and *Suggest as a Writer* ([#675](https://github.com/Jayotis/open-social-p2p/pull/675)). **6.6 is finished,** and below is [how stage 6's exit stands](#stage-6s-exit).

This document sets stage 6.6 of the [build plan](42-p12-build-plan.md#stage-6--threads-and-nested-replies-docs-25-36-adr-0049) against stage 6 [as built](decisions/0049-community-threads-and-replies.md#as-built), as [Doc 44](44-p12-4-7-app-requirements.md) did for 4.7. Product scope: [Doc 25](25-p12-5-thread-admission-and-nested-replies.md), parts C to F, and [Doc 28](28-p12-8-front-page-interface.md), parts A, C, D, E, H and I. [Doc 45](45-p12-5-7-membership-interface.md) is stage 5.7's.

## What 6.6 is

Six things in the app, behind the Front Page switch in Advanced:

1. **Joined:** the posts of the communities Kim subscribes to, in one list.
2. **A community's page:** Discussions, About and Rules.
3. **A thread:** the post, its nested replies and reactions, and writing them.
4. **Posting to communities** from the composer, with an outcome for each, and asking someone to sponsor a post.
5. **Links** that open a community, a thread or one reply.
6. **Reading without subscribing.**

As before, the node does the work. The phone shows what it answers and carries her decisions, and it never talks to a community's other nodes.

**Kept simple.** No screen ranks posts or people, scores anybody, or counts nodes or copies. Reactions order nothing.

**It isn't** finding or founding communities (stage 9), hiding, removing or reporting to moderators (stage 10), or changing rules, leadership and elections (stages 7 and 8).

## What exists to build on

| What | Where | State |
| --- | --- | --- |
| Placing a post, taking it out, where it stands; replying and taking a reply back; closing and reopening a thread; sponsoring | The node's requests, used by `osp community` in test builds | Built and tested (5.5, 6.1–6.3) |
| One thread's replies, what the node keeps of it, looking for more | The same | Built (6.4, and the amendment of 2026-12-29) |
| Reading without subscribing, a page at a time | The same | Built (6.4) |
| Subscriptions, storage and contacts | 4.7's screens | Built |
| What she is in each community, and offers to be a Writer | 5.7 ([Doc 45](45-p12-5-7-membership-interface.md)) | Built, and not merged when this was written |
| The composer, posts waiting to be sent, links to posts, Activity, Block, Report | The app | Built, for ordinary posts |
| The phone's bridge to the node | `app/rust/src/api/osp.rs` | Nothing for posts or replies in communities |

## What checking the code showed

Read from main at ed0217c. Nothing was run for this document.

1. **Nothing lists a community's posts.** The node answers about a post whose ID it's given. So nothing can fill Joined or a community's page yet.
2. **A thread comes whole.** All its held replies are in one answer, and an answer can be 16 MiB at most. About 4,000 replies of the longest kind fill it, and past that the thread can't be read at all.
3. **Someone else's placed post can't be shown.** The request that shows a post finds ordinary posts. One held for a community is kept apart from those.
4. **Its photos and videos can't be opened in a release.** The way to do it exists, for tests and the simulator only. The ordinary way mustn't stand in for it. It asks the nodes of people she follows, from her own node's address, and would tell them what she opens.
5. **People who only reply have no name.** Nodes pass someone's profile on only while that person has a post in the community. In a thread, most people would be "No name (8a88e3dd74)".
6. **Blocks and the project's hide list hardly reach communities.** They stop files, and a block also stops the person's profile from being fetched. A blocked person's replies and a listed post's text are in what the node answers.
7. **Reasons are English sentences made on the node,** as 4.7 found for subscriptions.
8. **Placing is a second request, after posting.** A post with a video is prepared for minutes before it has an ID. If the phone goes away in between, nothing places it.
9. **Nobody can be asked to sponsor.** A Writer can sponsor a post, and nothing tells them that someone would like it.

## Requirements

### R1. Joined

The Front Page tab gets two views, **Joined** and **Discover**, which is the list of emerging groups it has now. The row that opens her subscriptions moves to the top of Joined.

- **Each card** shows the community, the author's name and picture, when the post was placed there, its first lines, and its replies: "24 replies", with "3 new" since she last looked. It shows the first photo, or a still of the video, if her node has it already.
- **The number is what her node holds,** reactions left out. Where the node knows of missing replies, or can't rule them out, it's "24+ replies".
- **Order:** the post with the newest reply first, or the newest post first. She chooses, and the phone remembers. Equal dates go by ID. Reactions move nothing.
- **A page at a time,** 30 posts. What arrives while she reads doesn't move the list: a button says that there's something new.
- **The list fetches no file.** A photo her node lacks is an empty frame, and comes when she opens the post.
- **Left out:** posts by someone she blocked, and posts on the project's hide list. A post that its author deleted or took out stays only while it has replies.
- **A paused community's posts stay,** marked "Paused".
- **Empty** says why. With no subscription, it says what a community is and how to subscribe. While her node is still reading, it gives 4.7's states ("Catching up" and the others), and never "No posts".

**No New view yet** ([decided](#the-maintainers-answers-2027-01-01)). Doc 28's New is for discussions in communities she hasn't joined. Until stage 9 a node holds only the ones its owner subscribes to, so New would repeat Joined.

### R2. A community's page

It opens from a card, from her subscriptions and from a link. At the top are the community's name, her line of membership (5.7), *New post* and *Share*.

| Part | What it shows |
| --- | --- |
| Discussions | R1's list, for this community |
| About | When it was founded, and the founding members, by name where her node has it. "Your node keeps replies since 16 November." On a founder's node that's out of room: "Your node keeps this community's discussion for others, and it no longer fits. You can give it more room." The way to her subscription (4.7) |
| Rules | The rules in the founding record. Earlier versions come with stage 7 |

- **A purpose, a tag and a picture** come with real founding records, in stage 9.
- **No number of members or subscribers.** No node knows it.

### R3. A thread

**The post at the top** looks as posts do in Home, with its photos and videos. It has *Reply* and *React*, and no Like or Reshare. Those belong to the ordinary post: a like goes to its author, and is no part of the community's talk.

**Replies** stand under what they answer.

- **Order:** oldest first, by signed date and then ID. She can turn it to newest first.
- **Four levels are indented.** Past that, *Continue this thread* opens the rest as a page of its own, with what it answers at the top.
- **Branches fold and unfold,** and stay as she left them while the thread is open.
- **A page at a time:** 20 answers to the post with the first 3 under each, and "12 more replies" for the rest. No answer from the node holds more than 100.
- **New since she last looked** is marked, with a button that goes to the next one. That takes the place of Doc 28's third order, Unread.
- **No role or standing beside a name.** What someone is decides what a node keeps when room is short, and says nothing of what their reply is worth.

**What stands in for something that isn't shown.** What others answered stays under it, and the thread goes on.

| What | She reads |
| --- | --- |
| The post, deleted by its author | "Original post deleted by its author" |
| The post, taken out of this community | "Original post taken out of Gardeners by its author" |
| A reply its author deleted | "Deleted by its author" |
| A reply or post by someone she blocked | "Someone you blocked" |
| On the project's hide list | "Hidden by the project's list" |

Her block is hers alone: her node still carries those replies for the community's other nodes, as Doc 25 has it.

**Reactions.** A reply that is a single emoji, and that nothing answers, is drawn as a reaction on what it answers: the emoji, how many, and hers marked. Several emoji, or one that somebody answered, are shown as a reply.

- Tapping one adds hers, and tapping hers takes it back. "+" opens the phone's emoji keyboard.
- Each is one of her day's replies.

**Writing a reply**

- **She knows before she types what she may write.** Until text is open to her: "You can reply with emoji here. Text opens by itself once a member's node has vouched for yours, and that comes from your node helping others." The field then takes emoji only, checked on the phone by the table that nodes use.
- **Whether her profile goes with it** is asked once in each community, before the first written reply ([below](#whether-her-profile-goes-with-it)).
- **It's in its place once her node has signed it.** Until some other node has read her node's replies since, she alone reads under it: "Waiting for another node to pick it up." In stage 6.5's worlds, members' replies that came late were nearly all written on a first day, on nodes that [no other had on its list yet](testing/p12-threads.md#replies-from-nodes-that-few-others-list).
- **After any refusal her text stays in the field.**

| Her node refuses because | She reads |
| --- | --- |
| The thread is closed | "This thread is closed." |
| The day's replies are used up | "That's your 10 replies here for today. You can write again at 01:00." A member has 100 |
| Text isn't open to her any more | The line above about emoji |
| Her node has no room for it | "Your node has no room for your own reply here. You can give this community more." |
| What she answers has gone from her node | "The reply you're answering isn't on your node any more." |

**Deleting a reply** asks first: "Delete your reply? Its text goes from every node that hears of it. What people answered stays."

#### Whether her profile goes with it

What she writes is public and signed with her ID either way. Her profile is passed on for it only if she says yes. It's asked once in each community, before her first written reply goes:

> **Show who you are in Gardeners?**
>
> What you write here is public, and signed with your ID, 8a88e3dd74. If you delete it, its text goes from every node that hears of it. Copies people made stay.
>
> If you show who you are, this community's nodes also get your profile, and pass it on among themselves. It holds your name and picture, the text and links you put on it, and which home node is yours and how to reach it.
>
> *Show my profile* · *Stay as 8a88e3dd74*

- **Neither is chosen for her,** and the reply goes with either.
- **A reaction asks nothing, and gives nothing away.** It goes without her profile. Under it she reads once: "Others see 8a88e3dd74. *Show who you are here*", which opens the same question.
- **Her answer is for that community only.** *Your profile here*, on its page, shows and changes it. Turning it off says: "Your node stops giving your profile out here. Other nodes drop it once they get something you write after this."
- **With a post there, it isn't asked.** A post takes her profile along, as the composer told her (R4).
- **Someone who hasn't said yes** is shown by the start of their ID, like anyone whose name hasn't arrived.

**Closing and reopening** ([decided](#the-maintainers-answers-2027-01-01)). A closed thread says "Closed on 3 March. New replies aren't taken", in place of the field. A founder has *Close* and *Reopen* in the thread's menu. Each asks first.

**What her node has of the thread.** These are the final words for [ADR 0049's table](decisions/0049-community-threads-and-replies.md#what-a-node-does), each with *Look for more*:

| What her node knows | She reads |
| --- | --- |
| Replies it let go, and doesn't hold again | "12 replies went from your node to make room." |
| The thread began before the date it keeps replies since | "This thread began before 16 November. Earlier replies may not be on your node." After a look: "120 earlier replies found so far. There may be more." |
| Members' replies went, and it no longer knows which | "Some replies went from your node to make room, and may be missing." |
| The same of newcomers' | "Some replies and reactions from people new here went from your node to make room, and may be missing." |

After a look she reads one of these: "Found 9 of the 12. 3 still aren't here." "All 12 are back." "Found 14 earlier replies." "Nothing more was found this time." "5 were found and not kept: there's no room, or they didn't pass your node's checks." "Couldn't look just now." Nothing ever says that a thread is complete, or that it's behind.

**On a person's name:** *Block*, *Report* as today, *Follow* where her node can, and for members *Suggest as a Writer*, which 5.7 left for this stage. It says that the suggestion is signed, and that others there can see it.

### R4. Posting to communities

The composer gets a row, **Where:** "Your profile", and the communities she adds. Under it: "A post in a community is also on your profile." Tags never choose a community for her.

**The first time she adds each community** she reads what goes along, and adds it or doesn't: "Your profile goes with your post to this community's nodes. It holds your name and picture, the text and links you put on it, and which home node is yours and how to reach it."

| In that community she's | The list says |
| --- | --- |
| A Writer, Moderator or Founder | "You can post here" |
| Anyone else who's subscribed, a lapsed Writer too | "Needs a sponsor" ([R5](#r5-asking-for-a-sponsor)) |
| Not known yet | "Checking what you can do here" |
| Paused there | "Paused. Resume it to post" |

**The communities go to the node with the post.** Her node publishes it, then places it in each. It keeps what's left to do across a restart, and one that fails leaves the others as they are.

**Under her post, a line for each community:**

| State | She reads | She can |
| --- | --- | --- |
| Not signed yet: no node has read hers in the last day | "Waiting for another node of Gardeners. Your node posts it there then." | *Don't post it there* |
| Shown, and not confirmed | "In Gardeners, not confirmed yet" | *Take it out* |
| Confirmed | "In Gardeners" | *Take it out* |
| A day passed without two members' nodes | "Not confirmed: too few members' nodes saw it in its first day. It's shown until 6 March." | *Post it there again* |
| Taken out | "Taken out of Gardeners" | *Put it back* |
| Refused | The reason | What the reason allows |

- **A post she already has** opens the same list, from *Post in a community* in its menu.
- **Taking it out** asks first: "Take your post out of Gardeners? It stays on your profile. What people said stays in Gardeners."
- **Too late to stop:** if her node has signed it when she taps *Don't post it there*, she's told so, and that she can take it out.
- **Deleting a post** that's in communities says that it goes from each, and that the discussions stay.

### R5. Asking for a sponsor

**Kim asks one person.** She's shown founders, moderators and Writers, the ones she follows first. Her node has to know where theirs is, so only people whose profile it has can be asked. She can add a note of 200 characters. Before it goes she reads: "Your post is public already: it's on your profile. That you're asking Bob, and your note, go to Bob's node and to nobody else. It gets your profile too, so that Bob sees who asks."

**Bob decides.** Activity tells him, and opens the post as it is, with her name, the community and the note. *Sponsor it* says: "It appears in Gardeners as Kim's post. That you sponsored it is public." *Not this one* sends a plain no, without a reason.

**Kim reads how it goes:** "Asked Bob on 3 March." "Bob sponsored it", and her node places it at once. "Bob didn't take it on." "No answer in 14 days." She can take the request back or ask someone else, one person at a time for each post and community.

**Only an open request posts by itself.** It's over when she takes it back, when its 14 days have passed, and when Bob says no. A sponsorship that comes after that posts nothing, whatever its date. She's told, and asked: "Bob sponsored your post. Post it in Gardeners?" Taking the request back also stops a placement that her node hasn't signed yet.

- **His sponsorships** are listed from the community's page, each with *Withdraw*, which stops a placement still to come and nothing else. At his limit, 10 open or 10 in 14 days, he's told when he can sponsor again.
- **What bounds the requests** follows [requests to be trusted](decisions/0013-trusted-followers.md): 10 new ones an hour, 50 kept, and 14 days each. His node takes one open request from one person in one community, and only where he can sponsor. Someone he blocked is answered like anyone else, and he isn't shown it.

**Until this is built, a link does it.** Kim sends Bob her post's link by any messenger. *Sponsor in a community*, in that post's menu, uses what his node has today.

### R6. Links

*Share* on a community, a thread and a reply makes a link as posts have: `https://osp2p.com/o#` and a code. The code names the community, the post and the reply if it's about one, and her node as the one to reach it through. Before the first one she reads: "The link shows that your node carries Gardeners."

| When someone opens it | They get |
| --- | --- |
| They subscribe to that community | The thread, unfolded at that reply |
| They don't | [R7](#r7-reading-without-subscribing), at that reply. Nothing subscribes them |
| The reply isn't on their node | Their node asks for it, with what it answers. If nobody has it, the thread opens and says "That reply isn't here", with *Look for more* |
| Its author deleted it | Its place in the thread |

Entries in Activity open the same way. The subscribe sheet takes these links as well as 4.7's codes.

### R7. Reading without subscribing

Lee gets here from a link, or with *Look first* on the subscribe sheet. At the top of the community and of each thread:

> You're looking at Gardeners without subscribing, as one node shows it. That node isn't told who you are.

*What's checked* unfolds under it:

> **Your node checked** who signed each post and reply, that the words are theirs, and who the founding members are.
>
> **It didn't check** whether someone is a member, whether a post was confirmed, or whether a thread is closed. Subscribe, and your node checks all of it.

- **On a reply:** "Founding member" where that's checked, and "Not checked" on a reply that names vouchers. Tapping it: "This person's reply says that a member's node vouched for them. Your node didn't check it."
- **No names, and no photos or videos.** People are shown by the start of their ID, and a post says "3 photos or videos". Nodes give profiles to a community's nodes only (the maintainer, 2026-12-10), and a visit fetches no file. Both open when he subscribes.
- **No reply field.** "Subscribe to reply."
- **More** brings the next page, from the same node. Reading from another node starts again.
- **Out of room:** "Your node has no more room for looking around, and read no further. Forget one of these to make some", with the communities he looked at.
- **After a day it's gone,** and he can look again.

### R8. Activity

Each of these shows in Activity and as the phone's notification, in the same words.

| Entry | Who is told |
| --- | --- |
| "Bob and 3 others replied to your post in Gardeners" | Whoever wrote the post or reply that was answered |
| "Jo and 11 others reacted to your reply in Gardeners" | The same |
| "Kim asks you to sponsor a post in Gardeners" | The person asked |
| "Bob sponsored your post" and "Bob didn't take it on" | Whoever asked |
| "Your post in Gardeners wasn't confirmed" | Its author, when the day is over |

- **One entry for each thing answered,** with a count, so a thousand new identities make one line.
- **Nobody she blocked** is in any of them.
- **A switch on each community's page,** "Tell me about replies to me here", is on at first.
- **New posts and other people's talk** are never announced.
- **Older apps:** only an app that asks for these entries gets them, as 5.7 does it.

### R9. Honest state, and the phone away from its node

- **Every action shows its real outcome,** [as in 4.7](44-p12-4-7-app-requirements.md#r5-honest-state). Nothing is shown as done before the node answers.
- **When the node can't be reached,** the last page of Joined and the threads she opened most lately are shown from the phone, marked with their time. They take 20 MB at most (provisional).
- **Replying, reacting and sponsoring wait for her,** and aren't queued ([decided](#the-maintainers-answers-2027-01-01)). The buttons say why they're off. What she was writing stays on the phone as a draft.
- **A post is different, as today.** One waiting in the composer's queue goes when the node is back, and takes its communities along.
- **What she reads is her own business.** When she last looked stays on her node. Older replies and files she opens are asked for the way 4.7's sheet says, apart from the automatic work.

### R10. What the phone needs from the node

| Need | Today | Required |
| --- | --- | --- |
| Posts of one community, or of all | Nothing | A page of them: the post, its author, its state, its dates, replies held, and how many are new. Read by index, so that an old community costs no more than a new one ([ADR 0052](decisions/0052-rounds-dont-read-history.md)) |
| A thread | Every reply at once | A page under the post or under a reply, in either order, or around one reply with what's above it. With each reply: its author's name and picture, its reactions by emoji, how many replies are under it, and if it isn't shown, why |
| A post's photos and videos | Tests only | Opening one. If her node lacks it, it's fetched then, by the community's own way and never the ordinary one |
| When she last looked | Nothing | One date for each thread, on the node only |
| Blocks and the hide list | Files | Applied to these answers |
| What she may do | 5.7's membership, once merged | With each subscription: post, or needs a sponsor; text, or emoji; replies left today, and when the day ends |
| Reasons | Sentences | Named values, and the app writes the words. The command line keeps its sentences |
| Communities with a post | Two requests | In the request to post. The node keeps what's left to do |
| Where her posts stand | One post at a time | With each of her posts, by name |
| Names of people who reply | Only of people with a post there | Of those who said yes too. Her own answer for each community, and a way to change it |
| Whether a node read her replies | Nothing | One time for each community, as there is for posts |
| Sponsors | Sponsoring and withdrawing, by ID | People to ask, the request between nodes, whether it's still open, and the sponsorships she gave |
| The reply a link names | Nothing | Fetching it with what's above it, by the questions nodes answer today |
| What was looked at | One community at a time | The list, with each one's size and end |
| Activity | Nothing about threads | R8's entries |
| About and Rules | The name | Founding members, date and rules |

**Two of these change what nodes send each other:** the yes in a reply ([ADR 0049, 6.2](decisions/0049-community-threads-and-replies.md#62-replies)) and the request for a sponsor ([ADR 0048, 5.5](decisions/0048-community-standing-and-sponsorship.md#55-sponsorship)). The rest is between the app and its own node.

### R11. Long threads, and every reader

- **A thread comes a page at a time,** and the phone draws only what's on the screen.
- **Large text, a screen reader, light and dark.** A reply is read out with whom it answers and how deep it is. No state is told by colour alone.
- **Plain words:** the app's test that keeps network terms off ordinary screens covers these.
- **Speed is measured on the older phone and written down, not judged.** Performance is for later (the maintainer, 2027-01-01).

### R12. Testing

- **Widget tests** for each state, placeholder and message above, from fixed answers.
- **Node tests** for each new request. With real nodes on the simulated network: a replier's name, a request for a sponsor, and a link to a reply her node lacks.
- **On two phones,** with test communities on temporary nodes, since a release has none before stage 9.

## Order of work

**First, 5.7's two drafts** ([#618](https://github.com/Jayotis/open-social-p2p/pull/618), [#619](https://github.com/Jayotis/open-social-p2p/pull/619)). The composer and the reply field need what she may do in each community, and that comes with them.

| Step | On the node | In the app | Needs |
| --- | --- | --- | --- |
| 1. Reading | Lists, pages, files, blocks and the hide list, when she last looked | Joined, a community's page, the thread | – |
| 2. Writing | Named reasons, the yes to showing a profile, names of those who gave it, reactions by emoji, replies in Activity | The reply field and its question, reactions, deleting, closing | 5.7 |
| 3. Posting | Communities with a post, and where each stands | The composer's *Where*, and each community's line | 5.7 |
| 4. Links, and looking first | The reply a link names, and the list of what was looked at | *Share*, opening a link, a visitor's pages | – |
| 5. Sponsors | The request between nodes | Asking, deciding, his sponsorships | Step 3 |

Each step is one or two pull requests. **The first three come first** (the maintainer, 2027-01-01): with them, members can read, reply and post on their phones. Steps 4 and 5 follow.

**As it came out,** the steps were built without waiting for 5.7, and what needs it [came last](#what-came-with-stage-57-2027-01-01).

## As built

[The check on two phones](testing/p12-6-6-device-checklist.md) goes through [how 6.6 is judged done](#how-66-is-judged-done), one condition after the other.

### Step 1: reading (2027-01-01)

Joined, a community's page and a thread, with their photos and videos. On the node: `crates/osp-node/src/community_lists.rs` for the answers and `db/community_lists.rs` for what's read. In the app: `community_post_list.dart`, `community_screen.dart`, `community_thread_screen.dart`, and every sentence in `community_words.dart`.

**Read where the requirements left room:**

- **When a post was placed** is the date of its first placement there. Posting it again there, after taking it out, doesn't bring it up as new.
- **"New" goes by when a reply came to her node,** not by its date. A reply written on Monday that arrives on Wednesday is new on Wednesday.
- **A reply that isn't shown and has nothing under it is left out.** A line that stands in for it is there for what people answered.
- **A blocked or listed person's reactions aren't counted.**
- **Counting stops at 1,000:** "1000+ replies". It also stops after 2,000 lines of a thread, reactions among them, and then says "+" too.
- **A thread is listed once,** by the placement whose post is here. Anyone can sign a placement of somebody else's post, and a node keeps it without showing anything for it.
- **An empty list fills by itself.** The button for what's new is there so that nothing moves under her finger, and there nothing can.
- **On a page about one reply** the post is a line that opens the whole thread, and only the reply it goes on from stands at the top. The ones above it show when she asks.
- **Opening a photo or video in a community asks the nodes that carry it, and nobody else,** also when she follows its author and has the post in Home. The app says in which community a file is opened, and the ordinary way isn't taken from there. A test on real nodes has a followed person's node stand by, which would notice.
- **It comes beside the rounds.** Neither waits for the other, and nothing on its way is fetched twice.
- **Going on with one branch on its own page** doesn't count as having looked at the thread: what's new elsewhere in it stays new.

**Seen on two phones,** one on Android 16 and one on Android 12, with four temporary nodes on one computer: a photo and a video placed in a community came to the others in the next round and opened there; 24 replies, read a page at a time; a branch six deep, followed to its end on a page of its own; someone new could react, and was refused text.

**Costs more than it will have to,** and is on the list for later with its figures: the list of posts reads one line for every placed post of the communities it shows, and a page of a thread reads past every reaction among its answers.

**Corrected with it:** a member's profile could be passed on though they had never posted ([ADR 0047's amendment of 2027-01-01](decisions/0047-community-subscriptions-and-hosting.md#amendment-2027-01-01-a-profile-goes-with-a-reply-only-if-its-author-said-so)).

**What she read last while her node can't be reached** ([R9](#r9-honest-state-and-the-phone-away-from-its-node)) came [after step 3](#what-she-read-last-while-her-node-is-away-2027-01-01).

### Step 2: writing (2027-01-01)

The reply field and its question, reactions, deleting, closing and reopening. On the node: `community_replies.rs` and `db/community_writing.rs` for what she may write, why not, and whether her profile goes along, and `community_authors.rs` for the names of those who said yes. In the app: `thread_rows.dart`, `community_notes.dart`, and under `widgets/` `reply_bar.dart`, `emoji_sheet.dart` and `show_profile.dart`.

**Words added to the question about her profile,** because without them it promised too much: "People who know you already, as those who follow you, see your name either way." They have her profile from her own node. For the same reason the line under her first reaction says "People who don't know you see 8a88e3dd74", and not "Others".

**Read where the requirements left room:**

- **"+" opens six reactions and a field,** with the phone's keyboard under it. An app can't open that keyboard at its emoji.
- **A name comes with the next round.** Her node asks for a replier's profile from the node that handed it the reply ([ADR 0047](decisions/0047-community-subscriptions-and-hosting.md#as-built-2027-01-01)).
- **A profile's picture shows where her node has it already.** It isn't fetched through a community.
- **What she was writing is kept on the phone,** one draft for each page she wrote on, the 50 she left last. Her node isn't told.
- **A reply whose answer got lost on the way isn't signed twice.** The phone picks its salt, and sends the same one until her node has answered, also after the app was stopped. A reaction she has somewhere already isn't signed a second time either.
- **Her words stay in the field while they can't be sent:** when the thread closes, the day is used up or the community is paused as she writes. The reason stands above them.
- **She can always take a reaction back,** in a closed thread too, as she can a reply.
- **The founder's *Close* and *Reopen*** are offered to founders alone.

**Not in it:** replies in Activity, and *Follow* and *Suggest as a Writer* on a person's name. They build on 5.7, and [came with it](#what-came-with-stage-57-2027-01-01).

### Step 3: posting (2027-01-01)

The composer's *Where*, the lines under her own posts, *Post in a community* in a post's menu, and *New post* on a community's page. On the node: `community_posting.rs` and `db/community_posting.rs`. In the app, under `widgets/`: `where_to_post.dart` and `post_places.dart`. The command line has it as `osp post --in`.

**The communities are part of the post's request to the node.** The post, its place in what followers get, the communities it waits for and what became of its upload are kept in one step, or none of them is. So a node that stops can't publish it twice, lose a community, or hold a post that nobody gets. A video that's still being prepared takes its communities along, also without the phone. Each community then goes its own way: one that waits or refuses holds up no other.

**A community she has left isn't posted in later.** If she unsubscribes while a post is on its way, it's left out there, she's told, and nothing of it waits for her to come back.

**Read where the requirements left room:**

- **A post goes to at most 20 communities at once** (provisional).
- **The list has every community she subscribes to.** One she can't post in is switched off and says why.
- **She's told once what goes along:** where her profile goes already, because she posted there or said yes for her replies, nothing is asked.
- **Four more things a post can wait for have words:** the next round ("On its way to Gardeners"), a pause ("Gardeners is paused. Your node posts it there once you resume it."), a node that's still checking what she may do there, and one that has no room for her own post.
- **Deleting says what happens in each community:** it goes from the ones it's in, from a paused one once she resumes it, and isn't posted where it was still waiting.
- **After a refusal she can change the post,** its communities as well, and post it again. One that lost contact stays as it was, since her node may have it.
- **"Post discarded" is said when her node has answered.** If it didn't, she reads that it may have the post already. Her node takes nothing more of a post she discarded, whatever still arrives of it.
- **"Your node is preparing your post" is said once her node has all of it,** and not when the phone has handed it to its own network.
- **The line of a post on its way follows by itself.** One that's there and not confirmed yet changes when the list is read again.
- **Right after posting she reads where it waits,** if it does.
- **What the node refuses afterwards** is said in the node's own words.

**Corrected with it, a fault in every post without files,** since phones first posted: if the phone lost contact as she tapped *Post*, the app went on with it as with an upload, and the node answered "an upload needs at least one file". *Try again* did the same each time, so that the post could never go, and nobody could tell whether it was out already. Now the node records such a post as it does one with files, and publishes it once, however often it's asked. What a finished upload said isn't kept beside the post any more, so that deleting the post leaves no copy of its words there.

**Seen on the two phones:** a post from Home and one from a community's page; each way a community can stand in the list; the wait in a new community and its end, without a tap; confirmed, taken out and put back; the post on the other phone within a minute, with its author's name; and one written while the node was off, which was out and in its community seven seconds after the node was back.

**Not in it yet:** asking for a sponsor (step 5).

### What she read last, while her node is away (2027-01-01)

[R9's](#r9-honest-state-and-the-phone-away-from-its-node) last part: `osp-client/src/read_lately.rs`, and the two screens.

- **Kept on the phone:** the first page of Joined, and the first page of each thread she opened, as the node gave them. 20 MB at most, and the thread read longest ago goes first. Nothing of it goes anywhere.
- **Shown at once when the phone knows that her node is away,** under "Your node can't be reached now. This is what was here at 10:50." Nothing that needs the node can be tapped. When the node is back, what it says now takes its place by itself. A page that was on the screen already as the node went away says the same.
- **Where nothing was kept, that's said at once too,** and not after the 20 seconds a question takes to fail.
- **A node that answers isn't away.** What was kept never stands in for a refusal.
- **What she deletes goes from it at once,** and so does a post she took out and everything of a community she left. A block empties it. What others delete goes when the page is read again.
- **Not kept:** a community's own page, a page about one reply, and photos and videos.

### Step 4: links, and looking first (2027-01-01)

*Share* on a community's page, on a thread and in each reply's menu; opening such a link; and the pages for looking without subscribing. The code is `OspCode::Community` in `osp-proto/src/code.rs`. On the node: `Core::open_linked` in `community_reading.rs`, and the list of what was looked at in `db/visits.rs`. In the app: `osp_codes.dart`, `looked_thread.dart` and `screens/community_look_screen.dart`. The command line has `osp community open --reply` and `osp community visits`.

**The code** is `osp:community/<community>/<post>/<reply>?from=<node>`, as short as what it's about. What goes with it in the message is the community's name and the first lines, and nobody's name: a visitor doesn't get names either.

**Read where the requirements left room:**

- **A post that her node lacks** gets a line of its own: "Your node doesn't have that post in Gardeners. If it was posted just now, try again in a few minutes."
- **Why a reply doesn't show is told apart:** nobody has it; nobody could be asked just now; her node has it and is still checking it; or it was found and not kept, for want of room. The line goes once the reply is there, and a button leads to it.
- **Her node asks its own peers first, and then the node the link names.** That one surely has the reply, which may be new. It comes last because asking it tells its owner that somebody opened the link.
- **An old reply from a link counts as one from a thread she opened.** So it takes the place of nothing newer.
- **Names of people whose words are on her node only because she opened an older thread** aren't asked for. They show by the start of their ID, unless she knows them otherwise. The question for a profile names her node, and would tell its peers what she opened. ([ADR 0047](decisions/0047-community-subscriptions-and-hosting.md#amendment-2027-01-01-a-profile-goes-with-a-reply-only-if-its-author-said-so))
- **Which node shows it to a visitor:** the one it was read from before, if the link names it, as another would begin it again. Then the others, in the link's order. While that's going on, the page says which node is asked.
- **A post or reply further down** is read for by itself, ten times at most. After that it says that it isn't there, and she can read on.
- **A linked reply is at the top for a visitor too,** with the post in one line and what it answers folded above it. *See the whole thread* shows the rest.
- **A visit that has run out begins again by itself** when she reads on, from the same node.
- **While a new subscription is still being checked** she can look at the community as before. There's nothing of it on her node yet.
- **A paused community can't be shared.** Her node gives nothing of it then, and the link would lead nowhere.
- **Reactions** are counted under what they're on, as for a subscriber, and can't be tapped.
- ***Look first* is at the top of the sheet,** before everything that subscribing means. It takes the sheet's place, and *Subscribe* on the visitor's pages opens it again.
- **Out of room:** the node has let go of the other communities by then, so the list mostly holds the one she's reading. Forgetting that one closes its pages, and only those.
- **With the Front Page off** a link says where to turn it on, and shows nothing else.

### Step 5: sponsors (2027-01-01)

Asking from a post's menu, the line under the post, *Posts to sponsor* for the one who's asked, and what somebody sponsored on the community's page. In the app: `screens/ask_sponsor_screen.dart` and `screens/sponsoring_screen.dart`. On the node: `community_asking.rs`; [ADR 0048](decisions/0048-community-standing-and-sponsorship.md#asking-for-a-sponsor-2027-01-01) has its rules. The command line has `osp community ask-sponsor`, `ask-sponsor-back`, `sponsors`, `sponsor-requests`, `sponsor-answer` and `sponsorships`.

**Read where the requirements left room:**

- **She asks for a post that's out.** In the composer a community that needs a sponsor is still switched off, and says that she can ask once the post is out. From the post's menu it can be picked, and leads to the people.
- **One more sentence before it goes:** "Once the post is sponsored, your node posts it there. You can take the request back until then." And before her first post in a community she reads there, as for any post, what of her profile goes along.
- **Nobody to ask** has words: her node gets to know people by what they post.
- **Three more things her line can say:** their node hasn't answered yet; they can't sponsor there; they had another request of hers there.
- **From the line itself she can ask as well,** where it says that the post needs a sponsor: when she picked the community before her node knew what she can do there, and when one she took out takes a sponsor by now.
- **Somebody else can sponsor it meanwhile,** and then it's posted as well. Whoever was asked is told that it's over.
- **After a no, that person's node says no again by itself** for the rest of the 14 days, if she asks about the same post.
- **The limits are for people he knows and for others apart,** 10 new ones an hour each, and 3 from one person, so that a crowd of made-up people keeps out no member.
- **Who asks** is shown with the start of their ID, and with whether he follows them and whether they're a member there. If he doesn't follow them: "only they say who they are".
- **A community he paused** hides its requests until he resumes it. An empty list says so.
- **Where the one who's asked reads it:** in a row at the top of *Joined*, "1 post to sponsor", which is there only while somebody asks. Activity has it too, [since stage 5.7's entries are there](#what-came-with-stage-57-2027-01-01), and with it "Bob sponsored your post" and "Bob didn't take it on". The line under her post says both as well.
- **The post opens from its author's node,** with its photos. Its words are there at once: they came with the request.

### Corrected after the check on two phones (2027-01-01)

- **No answer about a thread holds more than 100 replies.** A page about one reply also has those it stands under, and they came on top: 104 rows were seen, and 200 were possible. They're counted in now, and take half at most.
- **What's further up than that has a button,** *Show the replies above*, to a page about the first of those shown. Until now there was only "…".
- **Four smaller ones:** a blocked person's name under You → Blocked; which community a refused post was for; the reason of any refused post, which the keyboard hid; and the first replies to a thread, which come by themselves ([the check](testing/p12-6-6-device-checklist.md#corrected-on-the-way)).

### What came with stage 5.7 (2027-01-01)

Who answers her, sponsors, and posts that weren't confirmed in Activity ([R8](#r8-activity)). Her line of membership on a community's page ([R2](#r2-a-communitys-page)). *Profile*, *Follow* and *Suggest as a Writer* on a person's name ([R3](#r3-a-thread)). On the node: `db/community_told.rs` for what gets an entry, and `community_told.rs` for what it says. In the app: `activity_words.dart`, `screens/activity_screen.dart`, and the menu in `screens/community_thread_screen.dart`. The command line has `osp community tell-replies`.

**Read where the requirements left room:**

- **An entry counts people, not replies,** and names the two whose answers came last. Under it stands what was said last. Reactions have an entry of their own, with what they're to.
- **It opens at what was answered:** the thread for her post, and the page about her reply.
- **What was here before isn't told again.** That's a reply her node let go for room and got back, what it reads once more after it paused the community for room, anything dated before she subscribed, and the old replies she looked for. An entry whose answers went for room says nothing meanwhile, and is there again with them.
- **A crowd makes one line, and pushes out nothing else.** Entries of who answered her have 500 places of their own, beside the 1,000 of all the others. However many reactions come, an answer in words stays told.
- **The switch covers reactions too.** What came while it was off isn't told later. In the thread it's marked as new.
- **Every end of a request for a sponsor is told,** also that they can't sponsor there, or didn't answer in 14 days. What she read as she asked isn't told again, nor what she took back. If somebody else sponsors the post while her request is open, it goes there by that, and she's told who did.
- **A sponsorship that waits for her word** is told in the words of the line under her post: "Bob sponsored your post. Post it in Gardeners?" Once she has posted it, both say that he sponsored it, whatever he had answered before.
- **A post that wasn't confirmed** is told an hour after its first day at the earliest, and not before her node has read another's list of posts since. What members' nodes signed in time may still be on its way, or she had no connection.
- ***Profile* is one more item in the menu.** What people show with their yes could be read nowhere. It's offered for those who show who they are in that community and for those she follows or found, as *Follow* is for the first, and for nobody else.
- **Somebody her node knows only from a community** has no *Share* and no *How are we connected?* on their page, no lists of posts, and a picture only where her node has it already. Another community's page of theirs doesn't open from there: who they show themselves to is each community's matter ([ADR 0047](decisions/0047-community-subscriptions-and-hosting.md#amendment-2027-01-01-a-profile-goes-with-a-reply-only-if-its-author-said-so)). Following them asks their own node first, as it always does.
- ***Suggest as a Writer*** is there for a Reader she hasn't suggested in the last 30 days. It says that it's signed, that others there can see it, and that a moderator decides.

**Corrected with it:** the name over a post in a community led to "Couldn't open this profile", unless she followed its author or had found them by a search.

## Not in 6.6

| What | Where it goes |
| --- | --- |
| The New view; finding a community; its purpose, tag and picture | Stage 9 |
| Hiding, removing, and reports to moderators | Stage 10. *Report* goes to the project, as today |
| Moderators who aren't founders; earlier rules; leadership | Stage 7 |
| Photos or videos in replies | Not now: replies are text to start with (Doc 42) |
| Likes and reshares inside a community; searching one | Not planned |
| Saving a file from a community on purpose | [Stage 9b](42-p12-build-plan.md#stage-9b--community-preservation-added-2026-12-10-a-new-adr), by the maintainer's decision of 2027-01-02. [ADR 0047](decisions/0047-community-subscriptions-and-hosting.md) had left it to this stage, and these requirements didn't take it up (found at [the stage's closing review](#stage-6s-closing-review)). Until then a file she opened keeps its place while it's among the last opened |
| A post that's in a community and not on its author's profile | Not planned |
| How fast long threads open | The backlog |

## The maintainer's answers (2027-01-01)

| # | Question | Answer |
| --- | --- | --- |
| 1 | The New view in Doc 42's list | It waits for stage 9 (R1) |
| 2 | Passing on the profile of someone who only replies or reacts | Only with explicit consent, and only after they're told what a profile holds. Reacting never gives it by itself (R3; [ADR 0047's amendment](decisions/0047-community-subscriptions-and-hosting.md#amendment-2027-01-01-a-profile-goes-with-a-reply-only-if-its-author-said-so)) |
| 3 | A post in a community is also on its author's profile | Yes, and the composer says so (R4). It amends Doc 39's decision 65 |
| 4 | Asking for a sponsor | Privately, one person at a time. The words tell the public post from the private request and note. Once it's cancelled or has run out, nothing is posted by itself any more (R5; [ADR 0048, 5.5](decisions/0048-community-standing-and-sponsorship.md#55-sponsorship)) |
| 5 | Queueing replies while the node can't be reached | No: a draft is kept (R9). It amends Doc 39's decision 64 |
| 6 | *Close* and *Reopen* for founders now | Yes (R3) |
| 7 | The project's hide list in communities | Yes. 6.6 doesn't show what's listed. Not passing it on is a change of its own, before stage 9's first real community ([ADR 0042, 6](decisions/0042-content-rules-reports-and-the-project-hide-list.md#6-the-projects-hide-list)) |

## How 6.6 is judged done

Seen on two phones, with the nodes' own tables read back where a screen makes a claim:

- A post with a photo goes to two communities at once. In one it's confirmed, and in the other refused, each with its own line. It's also on the author's profile.
- Someone who reacts, and never said yes, is shown by their ID on another node, which was never given their profile. After *Show my profile* and one more reply, their name is there. After turning it off and one more, it's gone.
- A newcomer reacts at once, and can't type text. Once a member's node has vouched for theirs, they can, without doing anything.
- A thread of 1,000 replies and a chain of 300 open, fold and read on to the end. No answer held more than 100 replies.
- A deleted post, one taken out, a deleted reply and a blocked person's reply each show their words, with the answers under them.
- A closed thread takes no reply, and says so. Reopened, it does.
- On a node with little room a thread says what went, and *Look for more* says what came back.
- A link to a reply opens at it for a subscriber, and for someone who isn't one. Opening it subscribed nobody.
- A visitor reads every line of R7, and each is true of the node as built.
- A request for a sponsor reaches one person. Accepted, the post is placed without another tap. Refused, its author reads that. Taken back or run out, a sponsorship that still comes places nothing.
- With the node out of reach, what was read last is there with its time, nothing can be sent, and a draft survives closing the app.
- No screen ranks, scores, or counts nodes or copies. With the Front Page switch off, none of this shows.

Each was seen on 2027-01-01, in [the 37 steps of the checklist](testing/p12-6-6-device-checklist.md).

## Stage 6's exit

[Doc 42](42-p12-build-plan.md#stage-6--threads-and-nested-replies-docs-25-36-adr-0049) asks for [Doc 25's table](25-p12-5-thread-admission-and-nested-replies.md#p125g--simulation-and-validation). Each row, with what shows it. Steps are those of [the check on two phones](testing/p12-6-6-device-checklist.md). Worlds are those of [the formal round](testing/p12-threads.md#the-round-on-build-ed0217c-all-eleven-worlds-2027-01-01-and-02), whose missed marks stay missed. **The maintainer accepted it and closed stage 6 on 2027-01-02.**

| Doc 25 | What shows it |
| --- | --- |
| A Writer or a sponsored subscriber publishes, and it spreads with nobody's approval | `community_placements.rs`, `community_asking.rs`. World A: every post is one. Steps 1 to 6 |
| A sponsorship used again or backdated; a placement without authority | The store's tests (`db/community_sponsorship.rs`, `db/community_placements.rs`) |
| The author or sponsor later loses standing | The store's tests of placements: the thread stays. World A: a Writer resigns on day 25 |
| A subscriber replies | No sponsor asked for: `community_replies.rs`, `community_reply_day.rs`. Worlds A and C. Steps 11 and 12 |
| The author and all moderators offline | `community_newcomer_to_words.rs`. World A's copy with both off |
| One post in two communities | `community_post_two_communities.rs`: two threads, each with its own replies and receipts. Step 1 |
| Replies out of order, twice, and across a restart | `db/community_threads.rs`, on generated histories. World A restarts two nodes a day |
| A parent reply deleted | `community_reply_tombstones.rs`, `community_reply_tombstone_under.rs`. World A. Step 16 |
| The post deleted | `community_post_deleted.rs`, `community_post_withdrawn.rs`. Step 16 |
| A thread closed, or removed | `db/community_threads.rs`. World A. Step 17. **Open:** a moderator's removal is stage 10's |
| Joining an established community | `community_discussion_sync.rs`: recent talk first. World A: Ken joins on day 35 |
| Older talk asked for | `community_thread_opened.rs`, `community_thread_missing.rs`, `community_thread_reopened.rs`. Step 18 |
| Thousands of replies at once, deep and wide trees, missing parents | `community_flood.rs`. World C. Steps 13 to 15 |
| Forged records, late deletes, actions that conflict | The store's and the nodes' tests. **Open:** two closures made against each other |
| A visitor reads; ordinary posts and replies as before | `community_visitor.rs`, `community_visitor_room.rs`, `community_visitor_source.rs`. Worlds A and D. Steps 19 to 23 |

## Stage 6's closing review

Every stage ends with a short look for duplicated mechanisms, finished experiments, unneeded settings, dependencies between domains, and production code that only tests use. What's kept here is for the [consolidation round](42-p12-build-plan.md#consolidation-after-stage-6-decided-2026-12-27) that comes next.

**Fixed with this stage:**

- **Two ways to say what a person is called in a community,** stage 5.7's and 6.6's. One is left, by [ADR 0047's amendment](decisions/0047-community-subscriptions-and-hosting.md#amendment-2027-01-01-a-profile-goes-with-a-reply-only-if-its-author-said-so).
- **A check of a sponsorship that only tests used** was in every build. It's theirs alone now.

**Kept, and why:**

- **Two ways to read a thread.** `CommunityThread` gives all its replies in one answer, which a thread of thousands outgrows. The app reads pages. The command line, the simulator and the tests' shared helper still use the first. It's the same with where a post stands: `CommunityPlacements`, and the line that comes with each post. One change for both.
- **Two test-only modules of 2,100 lines,** `community_level_before.rs` and `community_level_cost.rs`. They compare how newcomers share their room with the rule before it, and measure what that costs. They proved the change of 2026-12-30. Whether they're still worth their time in CI is for the round.
- **Six of the 50 requests about communities** that the app never makes: three that make test communities, `CommunitySponsor` by a post's ID, and the two above.
- **One more setting for the simulator,** `stored_records`, from which the judge has its register. A release has none of it.

**Left out without anyone deciding it:** saving a file on purpose. ADR 0047 had it wait for the app's stage 6, and Doc 46 never took it up. The maintainer [gave it to stage 9b](#not-in-66) on 2027-01-02.

**Dependencies.** Activity's entries are written by its own module. `db/community_told.rs` looks one up and lets go of two kinds by their keys. Replies are stored by `db/community_replies.rs` alone, and `db/community_discussion.rs`, which shares out the room, marks which of them count as whose.

**Tests.** `osp-node` has 151 test programs, and 116 are the communities'. When stage 6's foundations began, on 2026-12-18, it was 80 and 45.
