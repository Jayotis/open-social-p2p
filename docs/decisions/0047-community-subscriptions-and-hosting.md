# ADR 0047: Community subscriptions and hosting

**Status:** Accepted (2026-12-02). The maintainer took the five leanings in [Choices](#choices-for-the-maintainer) and asked for the changes listed [there](#the-maintainers-review-2026-12-02), made in this version, then accepted it with two details for building. Amended 2026-12-04: leaving recognized membership is public ([4.1](#41-subscriptions)). Amended 2026-12-07: an unsuccessful ask for referrals is retried ([4.2](#42-community-peers-and-partners)), and a file's sources are picked by what the node knows of each copy ([4.4](#44-scarcity-first)). The spec for stage 4 of the [P12 build plan](../42-p12-build-plan.md#stage-4--subscriptions-and-community-hosting-docs-23-34-adr-0047). It carries out [Doc 23](../23-p12-3-subscriptions-synchronization-and-hosting.md)'s parts A, B, D, E and F and decisions 11–18 of [Doc 34](../34-p12-technical-subscriptions-sync-and-hosting.md), on [ADR 0045](0045-community-records-and-sync.md)'s records and sync, [ADR 0023](0023-followers-keep-working-together.md)'s partners and [ADR 0026](0026-help-distribute.md)'s holds. Code follows in parts 4.1–4.7, one PR each. **Amended 2026-12-10, and accepted the same day:** [ordinary distribution in stage 4, preservation later](#amendment-2026-12-10-ordinary-distribution-now-preservation-later). It changes stage 4's aims and scope. The maintainer answered its three choices, an outside review added who can be named as a holder, how Kim reaches the author, the first fill's bounds and the measured run's new marks, and the maintainer accepted it with [these clarifications](#the-maintainers-acceptance-2026-12-10).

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
4. **Finding a source.** Kim knows a file exists from its post's record, which reaches every subscriber while the file itself doesn't. Her node asks first the peers that sent it a checked copy lately, then those that said lately that they hold the file, then a few peers at random, as amended 2026-12-07. Asking a peer for the file is the question: a peer that holds it starts sending, and one that doesn't says so at once, as briefly as it would answer "do you hold it?". So no question goes before a download, and nobody asks about the whole catalogue on a timer (choice B below). When none of them has it, she asks Alice's node.
5. **Reaching the author.** The post's signature names Alice. Her signed profile names her node and its media endpoint, with a binding the endpoint signed (ADR 0024): it's how her followers reach her, so no new address is published. Kim's node gets the profile from its peers, with no directory: a peer that serves a community's records also answers, for an author of posts it holds, with the newest signed profile of hers it holds, and Alice's node answers with her own. A node that takes a post whose author's profile it lacks asks the sender for it, so the profile spreads with the posts. Kim checks it as a follower checks an author who moved (ADRs 0009, 0010): signed by Alice, newer than any she holds and not dated ahead of her clock, by a key Alice hasn't revoked, with the endpoint's binding. When Alice changes her node or endpoint, her newer profile replaces the old one as it spreads. If her node doesn't answer where Kim's copy says, Kim asks her peers for a newer profile before giving up on it. Built in part D (2026-12-10). Posting in a community is consent to have the author's profile passed on to that community's participating nodes, and to nobody else (the maintainer, 2026-12-10); `discoverable` still governs only directories and listings. So a node answers `profiles` only for a question from a community media endpoint that carries that endpoint's binding (ADR 0024), the check part E's holder naming uses too, and only for someone with a live post in the community there. After each round's pulls of a community, a node asks one of its reachable peers at random, from its media endpoint, about up to 16 authors of posts it holds whose profile it lacks or whose node didn't answer. An author is asked about again an hour after the first ask, then twice as long each time, up to a day, until a newer profile comes, so an author with no profile anywhere costs little. Profiles passed on are kept apart from followed people's (`community_authors`), out of every list and search, and go when the author's last post there goes. A fetch offers the authors' media endpoints after every peer (`SourceTier::Author`), under the same evidence against a source as a peer, and a file no peer may send but an author's node may is still picked. An author's node that couldn't be reached, or whose attempt failed (a kept connection gone quiet, say), makes the profile stale, and the peers are asked about her once due. With counting on, none of this runs, so the earlier runs repeat as they were. Counted in `CommunityDiag::profiles`, `conns.profile` and the selection's author tier. Alice's node serves the file, or when it's busy names holders as [below](#who-can-be-named-as-a-holder).
6. **A newcomer's first fill.** When Kim's node first subscribes to a community, or comes back after unsubscribing with its room empty again, it surveys the community's files once and fills its room with the files fewest of its peers hold. The survey goes in steps within the allowance the timed survey had: 3 questions a round, each peer asked at most hourly, 256 files to a question. It asks about each file a set number of peers, not all of them, and stops when the room is full or every file has been asked about once. A file counts as scarce only once that many peers have been asked about it and few said they hold it. A file not yet asked about is unknown, not scarce, and isn't fetched as scarce. With 100,000 files and 8 peers a file, covering everything once would take about 3,100 questions over two days, and a newcomer's room usually fills long before. The timed survey asked about 1,100 questions a node a day, with no end. A newcomer with a small circle asks every peer it has, each at most hourly, so its survey goes slower: with 3 peers, 3 questions an hour. A file asked of fewer peers than the set number stays unknown until new peers join the circle, and they're asked in turn. The survey's progress is kept across restarts. It's one bounded operation: it ends when the room is full, when every file has been asked about the set number of times, or at a deadline after subscribing, whichever comes first, and it never starts again for that subscription. 4.6's spec sets the number of peers a file, the order and the deadline. The copies make the newcomer useful early: a member who wants one of those files may get it from her node, and serving it, requested, needed and checked, is the work that earns standing (ADR 0048). Asking and holding earn nothing. The answers are hints, not counts: a peer that later says it no longer holds a file isn't doubted for it, as it lets copies go freely. A peer that lies can only change which files a newcomer fetches first (choice C below). As built in part C (2026-12-10), with provisional numbers 4.6's spec may change: a file counts once 3 peers were asked about it (`SimSettings::community_fill_peers`), and the deadline is 48 hours of the node's online time (`community_fill_for`), so a node switched off doesn't lose its fill. Files are asked about a few at a time: those already asked of the most peers first, so some become known early. The fill begins as a subscription becomes active with its declaration made. It asks about the community's files that the node doesn't hold, never had and that aren't a new post's, which the first spread fetches anyway. It fetches after new posts and opened files, the files fewest peers hold first, in the room left; the files it found count in what the community wants, so its share grows within the fair split, and the owner isn't told the community wants more room. The first file that doesn't fit ends it, and turnover never makes room for it. It ends as covered only after a peer's whole list of posts has been read once, as a large community's records come over several rounds. The answers also serve as the claims sources are picked by (§4.4, amended 2026-12-07), and with counting off nobody is doubted for them. Unsubscribing forgets the fill, so subscribing again later begins a new one.
7. **Turnover.** When Kim's room is needed for a new post or a file she opened, her node lets go first of the copies used least lately, the oldest first. A copy from her first fill counts as used when another node downloads it from her, so scarce files still wanted stay and those nobody asks for go first. Turnover happens at once, with no wait and no check, as nobody is counting anyone's copies. The owner's limits, the disk floor, an author's delete and unsubscribing let copies go as they do now. As built in part B: a copy used since the wanted file was posted or opened isn't let go for it, so turnover never trades a file in use for an older one; a wanted file no copy can go for is passed over, and the owner sees that the community wants more room than its share.
8. **The author temporarily offline.** While Alice's node is away, her files stay reachable from the subscribers that hold them. Stage 4 shows this for content in circulation. It doesn't promise it for every old file: once all the subscribers' room has turned over, an old file may be on its author's node only, until the preservation stage.

**The measured run (4.6), amended.** Beside new posts spreading, turnover and the author and founders temporarily offline, it measures:

- A newcomer's first fill: the questions it sends, how many files it found scarce and how many it left unknown, and how soon its room fills.
- With Alice offline, a file Kim wants that only subscribers outside her peers hold: whether and how soon she gets it.
- How well the bounded introductions connect the community: of the subscribers holding a file, how many a newcomer can reach after 1, 7 and 30 days.
- Transfers by cause: the automatic ones (the first spread and the first fill) kept apart from viewing demand (Kim opening a file), so prefetching is never counted as demand. Built in parts B and C: each node counts files picked and fetched, and their bytes, by cause, and the copies turnover let go (`CommunityDiag::distribution`); each fetch and each copy let go is a recorded decision (`Fetch` with its cause, `TurnedOver`); part 1's report shows them by day. Each first fill counts its questions and answers and how it ended with what it knew (`CommunityDiag::fills`, decision `FillEnded`), and the online time it took.

Introductions stay as bounded as they are: nobody needs to reach every subscriber. The structured diagnostic events that explain each mark are built with each part's code, not after the runs.

**The aims, amended.** Aim 1 becomes: *content doesn't depend on its author or the founders being online.* Content in circulation stays reachable from subscribers while they're away, and nothing goes through them once a subscriber has other peers. Surviving an author's departure moves to the preservation stage. Aim 2 becomes: *content spreads by real demand.* New posts reach subscribers quickly without overloading their poster, a newcomer's first fill goes to the files with the fewest holders, and turnover lets go of what's least wanted first. Keeping scarce files for good moves to the preservation stage. Aims 3 to 5 stay as they are.

### Who can be named as a holder

Subscribing is taking part in the community's distribution, within the limits Kim sets, with no separate consent for each file (the maintainer, 2026-12-10). It makes her node discoverable as a holder inside the community, not outside it. Doc 20 keeps community replication apart from private viewing: the line falls at subscribing, not at each file.

| Who | Named as a holder |
| --- | --- |
| A private visitor, reading without subscribing | Never. It downloads privately, through throwaway endpoints, and holds nothing for others. |
| A subscriber | To the community's participating nodes only, within the limits referrals have. |
| A resharer that hosts | Outside the community too, under Doc 13's rules. |
| A preservation volunteer | In the published list of keepers, for the files it agreed to keep (stage 9b). |

When Alice's node is busy, it names a small random sample of subscribers that took a whole copy from it lately, by their relay-only community media endpoints and nothing else. It names them to any node that asks as a participant, by the participation 4.2 already establishes: from its own community media endpoint, as a node sending `introduce` does. That includes a newcomer that isn't yet Alice's peer: restricting names to existing peers would hold newcomers back, and recognized membership isn't needed (the maintainer, 2026-12-10). The sample is small, rate-limited across all files together rather than per file, and stays the same to that asker for a bounded period, as a day's referrals do, so asking again, or about other files, doesn't keep exposing new holders. A private visitor is pointed only at hosts public by choice, as Doc 13's interim rules point strangers. A name is a lead, not proof: Kim moves on when that node no longer has the file.

**Accepted:** a participating node can, over time, learn of a good part of a community's other participants this way, as with referrals ([4.2](#42-community-peers-and-partners), "What referrals don't stop"). The bounds slow it and make it cost participation; they don't prevent it.

A file Kim opens as a subscriber is held and served like any other community file, and named only inside the community. Holding a file isn't proof that she watched it: her node also fetches new posts and its first fill on its own.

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
- **The keepers list.** A keeper agreeing to have its endpoint published, withdrawing, or changing endpoints; administrators replacing stale commitments; an author's signed delete overriding preservation; conflicting or outdated entries. The list is a lead for finding a source, not proof that a keeper is online or still holds the file: Kim moves to the next keeper.

### What becomes of the code and tests

**Stays for stage 4,** as built, with its tests running as now:

- Subscriptions, pausing, unsubscribing and declarations (4.1). Peers, partners, referrals, introductions and busy peers (4.2, `busy.rs`). Holds and serving (4.3). The budget and records within it (4.5, `community_budget.rs`). Tests `community_sync`, `community_holds`, `community_peers`, `community_budget`, `community_leaving`, `community_rejoining`, and stage 5's.
- Picking sources (`rank_sources`), a checked download confirming a copy, and the evidence against sources with its retry controls: a peer that said it doesn't hold a file avoided for that file, the penalty for bad data, busy waits and the referral retry. Test `community_sources`.
- Room for several files at once (`ROOM_FILES`) and the per-file upload limit (`FileSends` in `store.rs`), with the files wanted now being new posts, opened ones and a newcomer's first fill.
- The `have` question and the claims it records, asked once for a newcomer's first fill, and fetching the files with the fewest holders first, ranked by what peers said rather than by confirmed copies.
- Authors' profiles passed on, and authors' nodes as the last sources: how often a fetch falls back to the author's node, and how often her profile goes stale.
- Part 1's harness (`osp-sim` `growth.rs`), the diagnostic counters (`community_diag.rs`, `diagnostic.rs`, `graph.rs`, `selection.rs`) and the fixed test clock.

**New for stage 4,** built in this order, one PR each, each with its diagnostic events:

1. The own-post hold on the author's community files (part A).
2. The timed survey and counted releases off for ordinary subscribers, with turnover by recent use in their place and transfers recorded by cause (part B). They go together: with the releases off and nothing else letting go, a subscriber's room would fill and take no new posts. Built 2026-12-10: counting is `SimSettings::community_counting`, off by default and on in the tests and `osp-sim` worlds that study it; `osp-hosting growth --counting` runs part 1 as the earlier runs did.
3. The first fill, its bounds and its progress kept across restarts (part C, built 2026-12-10).
4. Authors' profiles passed on by peers, and asking the author's node (part D, built 2026-12-10).
5. A busy author's node naming holders within the community.

Then 4.6's run.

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
- **Records:** a `get` answer whose records all passed the checking path and that Kim lacked. Records she already had, or that failed, count for nothing. Each record counts as its size in bytes.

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
4. **Each removal picks a new epoch** (ADR 0045 §2.4), once for the batch: records removed together in one transaction advance the epoch once, not once a record. Peers pulling from Kim then start over against what she now has. Each removal also resets Kim's own cursors for that community to 0, so when she has room again her pulls fetch, by the have/want comparison, only what she removed.

**A community whose records were removed shows nothing until it has caught up.** After step 3, or a resubscription, the node checks the founding record again (the Checking state of 4.1) and shows and serves none of the community's content until it has caught up: for each scope Kim may read, the list of at least one reachable peer read to its end. Scopes she may not read, and closed kinds, aren't waited for, and one peer is enough, so an unavailable peer or a scope out of her reach never keeps the community from recovering. Until then the app shows it as synchronizing, or as unavailable while no peer answers, and the node goes on trying in its ordinary pull rounds. So a delete removed with everything else comes back before the content it removes can be shown again.

**After unsubscribing,** a community's records are removed but for its founding record and Kim's own declaration and withdrawal, and the node picks a new epoch. Those remains count against the budget like any record. The node keeps them for at most 100 former subscriptions and within the budget: when either limit is reached, the oldest former subscription's remains go first. Removing them is only removing records. Whether Kim is subscribed lives in `community_subscriptions`, which an unsubscription empties and only her own subscribe request fills, so removing them doesn't undo a withdrawal, restore any role or authority, or subscribe her again.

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
- **Removing records depends on what depends on them** (4.5): nothing a kept record needs, deletes kept while records remain, deleted targets first, then oldest. Each removal picks a new epoch and resets the node's own cursors, so a raised budget fetches back what went. If even the founding record doesn't fit, the owner's limit wins, and a paused community holds nothing over it. A community shows nothing after removal until it has caught up, so a removed delete can't let old content back in.
- **Former subscriptions' remains** are kept within both 100 communities and the budget, oldest first, and removing them can't undo a withdrawal, restore authority or subscribe the owner again.

Accepted with two details for building, the same day, both made above (4.5):

- **Catch-up waits only for the scopes Kim may read,** from one reachable peer each. An inaccessible scope or an unavailable peer never stops recovery; until enough checked records arrive, the community shows as synchronizing or unavailable.
- **One new epoch per batch:** records removed together in one transaction advance the epoch once.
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
