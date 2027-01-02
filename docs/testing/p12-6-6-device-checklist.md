# Device checklist: reading, writing and posting in communities (stage 6.6)

**Status:** done on two phones, 2027-01-01. Each of the twelve conditions in [how 6.6 is judged done](../46-p12-6-6-app-requirements.md#how-66-is-judged-done) was seen, and read back from the nodes' own tables where a screen makes a claim. [The results](#results) are at the end, with what was [corrected on the way](#corrected-on-the-way), [what takes more taps than it should](#what-takes-more-taps-than-it-should), and [what only tests cover](#what-only-tests-cover).

What builds on stage 5.7 was checked the same evening, in [steps 27 to 37](#with-stage-57): replies and sponsors in Activity, *Follow*, and *Suggest as a Writer*.

## What it needs

- **A test build** of `osp` with `--features osp-cli/community-fixtures`, and of the app from the same commit. On the phones, a copy beside the everyday app.
- **Four temporary nodes:** Alice's, Kim's, Bob's and Jimmy's. Never an everyday node: a release can't read a test community's records. With Tor off, they carry communities only with `enabled = true` under `[endpoints]` in `config.toml`.
- **One relay they all share,** `iroh-relay --dev`, with `adb reverse` taking it to the phones.
- **Two phones,** one paired with Kim's node and one with Bob's, with the Front Page switched on under You → Advanced details.
- **Test communities,** each with `osp community fixture`. Kim is a Reader in most of them, as a founding member who is neither founder nor Writer. In Tool Shed and Potting Bench she's new. A post goes in with `osp post --in COMMUNITY "…"`.

Three things can't wait for real time, and were signed with the keys of 20 made-up founding members: a thread of 1,000 replies, 300 of them each under the one before, and the voucher that opens text to a newcomer. They were given to Alice's node by the library's own way in, and reached the others in ordinary rounds. How a voucher is earned is [stage 5's check](p12-standing.md).

A round comes every 3 minutes, so "within a round" means that.

## Steps

### Posting, and a sponsor

| # | Do | See |
| --- | --- | --- |
| 1 | Kim's phone: a post with a photo, for Window Boxes, where she may post, and Herb Bed, which her node has just joined | In the list Herb Bed says "Checking what you can do here. Your post waits until that's known". Under the post a line for each: "In Window Boxes, not confirmed yet", and "In Window Boxes" two rounds later; "It needs a sponsor in Herb Bed." It's in Home too |
| 2 | In the line's menu: *Ask for a sponsor*. Choose Bob, with a note | Before it goes she reads what's public and what goes to Bob's node alone. Then "Asked Bob on … to sponsor it in Seed Library." In the tables: the request on Kim's node and Bob's, nothing on the others', and the note in no signed record anywhere |
| 3 | Bob's phone: Front Page, "1 post to sponsor". *See the post*, then *Sponsor it* | Who asks, with the start of their ID, and that they're a member he doesn't follow. He reads that it's public. Within a round, and without a tap: "In Seed Library, not confirmed yet. Bob sponsored it" |
| 4 | Another post, and *Not this one* | "Bob didn't take it on in Seed Library." Asked again about the same post, his node says it again, and he sees nothing of it |
| 5 | A third, and *Take the request back*. Then on Bob's node: `osp community sponsor` for it all the same | It's gone from his list. Two rounds later nothing is posted: "Bob sponsored your post. Post it in Seed Library?" *Post it there* does |
| 6 | Bob's phone: Seed Library, About, *What you sponsored* | Each of Kim's posts, "Posted" or "Not posted yet. It can be until …", and *Withdraw* |

### Writing, and who sees whom

| # | Do | See |
| --- | --- | --- |
| 7 | Bob's phone: react in Herb Bed, where he has never written | It asks nothing. "People who don't know you see 23bcb321d6." |
| 8 | A first reply, and *Stay as 23bcb321d6* | On Kim's phone: "No name (23bcb321d6)" |
| 9 | *Show who you are here*, and one more reply | On Kim's phone: "Bob", on both |
| 10 | About, *Your profile here*, *Stop showing it*, and one more | "No name (23bcb321d6)" again, on all three. Jimmy has reacted elsewhere and never said yes: none of the other nodes has that profile |
| 11 | Kim's phone, in Tool Shed, where she's new: react, and try to write | The reaction is there at once. The field takes emoji only, and says what opens text |
| 12 | A member vouches for her. Touch nothing | Within a few rounds the line about emoji goes by itself, and she can write |

### Threads

| # | Do | See |
| --- | --- | --- |
| 13 | Bob's phone, the older one: open the thread of 1,000 | "1000+ replies" in the list. It opens in about half a second |
| 14 | Follow the chain of 300 with *Continue this thread*. Then go back | Its last reply, after 73 pages. All of them go back |
| 15 | Read the whole thread from the node, page by page | All 1,001 replies, in 167 answers, each within 7 ms on the computer the nodes run on. **The most in one was 104.** With [the correction](#corrected-on-the-way), read again: 100 |
| 16 | Kim answers Bob's reply, and Bob deletes it. Alice takes out one post and deletes another. Kim blocks somebody in the long thread | "Deleted by its author", "Original post taken out of Tool Shed by its author", "Original post deleted by its author" and "Someone you blocked". What people answered stays under each, and folds |
| 17 | Bob's phone: *Close this thread*, then *Reopen* | On both phones: "Closed on 2027-01-01. New replies aren't taken." in place of the field, and then the field again |
| 18 | On Kim's node: `osp community limit` of 1 MB for the long thread's community. *Look for more*. Then no limit, and *Look for more* again | "30 replies went from your node to make room." With little room 1 came back and 30 didn't. Then "Found 29 of the 30. 1 still isn't here.", and then "The missing one is back." Alice's node and Kim's hold the same 1,001 |

### Links, and looking without subscribing

| # | Do | See |
| --- | --- | --- |
| 19 | Kim's phone: open a link to a reply written a second before | The thread, at that reply |
| 20 | Bob's phone: the same link, to a community he doesn't subscribe to | The reply, by the start of its author's ID, "Founding member", "Subscribe to reply." A photo isn't shown. `osp community list`: not subscribed |
| 21 | A link to a reply that nobody has, and one whose node is off | "That reply isn't here.", and "That reply isn't here, and your node couldn't ask another for it just now." |
| 22 | Unfold *What's checked*. Tap "Not checked" on the reply of somebody who was vouched for | Both sentences of [R7](../46-p12-6-6-app-requirements.md#r7-reading-without-subscribing), and "This person's reply says that a member's node vouched for them. Your node didn't check it." |
| 23 | Leave the long thread's community, look at it, and *More replies* | A hundred at a time, from the same node |

### Away from the node, and the switch

| # | Do | See |
| --- | --- | --- |
| 24 | Kim's phone: begin a reply, and stop her node | "Your node can't be reached now. This is what was here at 16:47." All that needs the node is switched off, and the field says that what she writes stays |
| 25 | Close the app and open it again. Then start the node | Joined and the thread, with their time, and the draft in the field. With the node back it's sent |
| 26 | Bob's phone: turn the Front Page off | No tab, no line under his posts, nothing of communities in a post's menu or the composer. A link says where to turn it on |

### With stage 5.7

On a build of both stages and of what builds on them, with the same nodes and phones. They were updated as they were, so the communities, posts and replies of the steps before are in it.

| # | Do | See |
| --- | --- | --- |
| 27 | Bob answers Kim's post in Window Boxes and reacts to it, Jimmy reacts. Neither has said there who he is | Within a round the bell on Kim's phone counts them. In Activity: "23bcb321d6 replied to your post in Window Boxes", with his words, and "23bcb321d6 and e184508903 reacted to your post in Window Boxes", with hers |
| 28 | Tap the first, and answer Bob | The thread. Her reply is in its place |
| 29 | Leave Bob's phone alone, with the app in the background. Meanwhile Kim asks him to sponsor a post, and suggests Jimmy as a Writer in Seed Library (step 32) | The notification comes by itself: "3 new in Activity", and a line for each in Activity's words: "Someone was suggested as a Writer in Seed Library", "Kim replied to your reply in Window Boxes", "Kim asks you to sponsor a post in Seed Library" |
| 30 | Bob's phone: "…" on Kim's post in Window Boxes, *Profile*, *Follow* | Her page, which said "Couldn't open this profile" before. Then "Following", and his node follows her. On Kim's phone: "Someone new follows you" |
| 31 | Kim's phone: Seed Library's page, *About*, *Tell me about replies to me here* off and on | "You're a Reader" under its name. Her node says each time what she chose |
| 32 | Kim's phone: "…" on Jimmy's reply in Seed Library, *Suggest as a Writer*. Bob's phone: open it from Activity, *Recognize* | She reads that it's signed, that others there can see it, and that a moderator decides. After it the menu doesn't offer it again. Bob sees "A member suggested them", and then until when Jimmy can accept. On Alice's name, a founder's, it isn't offered |
| 33 | Bob's phone: open Kim's request from Activity, *Not this one*. Kim's phone: open what she's told of it | "Bob didn't take on your post in Seed Library. You can ask somebody else." It leads to her post's page, which has the line and *Ask somebody else* |
| 34 | `osp community sponsor` on Bob's node for it all the same. Kim's phone: open what she's told, *Post it there* | "Bob sponsored your post. Post it in Seed Library?", new again. Then "In Seed Library, not confirmed yet. Bob sponsored it", and in Activity "Bob sponsored your post in Seed Library. Your node posted it there." That he had said no first is told nowhere any more |
| 35 | `osp community limit --mb 0` for Window Boxes on Kim's node, and then without a limit | It's paused for room, and its entries aren't in Activity meanwhile. Five minutes after it has room it's back with all its posts and replies, and so are its entries: read, as they were, and nothing is told again |
| 36 | Bob's phone: in the thread, *Profile* on Kim's name, *Block*. Then You → Blocked, *Unblock* | Back in the thread her post says "Someone you blocked", and nothing she wrote is on the screen. What others said stays |
| 37 | Bob's phone: turn the Front Page off, and open Activity | Nothing of communities is in it, or counted by the bell |

## Results

All 37 steps showed what they say. No screen ranks or scores anything, or counts nodes or copies. Twelve conditions were to be seen, by the steps in the table. Steps 27 to 37 are beside them: what came with stage 5.7.

| Condition | Steps |
| --- | --- |
| A post with a photo in two communities, confirmed and refused | 1 |
| Shown by ID, by name, and by ID again | 7–10 |
| A newcomer reacts, and writes once vouched for | 11, 12 |
| 1,000 replies, and a chain of 300 | 13–15 |
| What stands in for what's gone | 16 |
| Closed and reopened | 17 |
| Little room, and *Look for more* | 18 |
| A link to a reply | 19–21 |
| Each line a visitor reads | 20, 22, 23 |
| A request for a sponsor | 2–6 |
| The node out of reach | 24, 25 |
| No scores, and the switch | 26 |

### Corrected on the way

- **A post that waits for a sponsor offered no way to ask for one.** That happens when she picks a community before her node knows what she can do there. Found with step 1 here, and corrected before [the stage's last step](https://github.com/Jayotis/open-social-p2p/pull/672) was merged.
- **An answer about a thread could hold up to 200 replies, and not 100:** those above the reply a page is about weren't counted in. Now they are, and take half of it at most. What's further up has a page of its own, with a button to it. Seen on a phone from the 250th reply of the chain: *Show the replies above* shows the nearest 49, and then leads to a page about the first of those, which has it again.
- **Somebody blocked in a community was listed as "(no name)"** under You → Blocked, also if their name had been shown there. The name is kept now, or the start of their ID is shown.
- **A post for two communities, one of which she had just left, was refused without saying which.** Now it says so: "you don't subscribe to Night Sky any more. Take it off, and post again."
- **Why a post was refused stood behind the keyboard,** for everyday posts too. It looked as if *Post* did nothing. The keyboard goes now, and the reason is brought into view.
- **The first reply under a post waited behind a button,** *Show new replies*. It comes by itself now, as nothing is there yet that it could move.
- **"You can ask somebody else" led to a page with nothing to tap.** Activity opens her post's own page, and only Home had the line that says where a post stands in communities. Found with step 33, and seen corrected with it. The page has the line now.

### What takes more taps than it should

**A long back-and-forth between two people.** Four levels are indented, and then the thread goes on in a page of its own, as the requirements have it. So a chain of 300 replies, each under the one before, takes 73 taps to read. A visitor's pages show the same chain with no tap but *More replies*, every hundred. It could be the same for a subscriber while each reply has one answer. That's a change to what was accepted, and isn't made here.

### What only tests cover

- **A post that wasn't confirmed, in Activity.** It takes a day and an hour ([`community_told.rs`](../../crates/osp-node/src/db/community_told.rs)).
- **The 14 days of a request running out,** on both nodes ([`community_asking`](../../crates/osp-node/tests/community_asking.rs)).
- **No more room for looking around,** and a visit that's gone after its day.
- **What a node was asked from:** that a visitor's node isn't told who they are, and that a reply from a link doesn't tell its author's name to anybody. The phones can't show that.
