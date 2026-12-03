# ADR 0047: Community subscriptions and hosting

**Status:** Proposed (2026-12-02). The spec for stage 4 of the [P12 build plan](../42-p12-build-plan.md#stage-4--subscriptions-and-community-hosting-docs-23-34-adr-0047). It carries out [Doc 23](../23-p12-3-subscriptions-synchronization-and-hosting.md)'s parts A, B, D, E and F and decisions 11–18 of [Doc 34](../34-p12-technical-subscriptions-sync-and-hosting.md), on [ADR 0045](0045-community-records-and-sync.md)'s records and sync, [ADR 0023](0023-followers-keep-working-together.md)'s partners and [ADR 0026](0026-help-distribute.md)'s holds. Code follows in parts 4.1–4.7, one PR each, once the maintainer has answered [the choices](#choices-for-the-maintainer).

## Context

Stage 2 lets records travel between nodes that carry a community, but "carry" is a table that tests and a development command fill in. Stage 4 turns it into what an owner chooses: Kim subscribes to a community, and her node pulls its records, keeps a share of its media and serves it to the others, while her phone is in her pocket or off. Four things come with that. Her node finds other subscribers without depending on the founders. It keeps the copies that are scarce, not the popular ones. It lets a copy go without many nodes letting the same one go at once. And it does all this within one storage budget Kim sets, however many communities she joins.

What the code has today, checked on main at fc2577e:

- **Carrying** (`db/community.rs`, `community.rs`): `community_carried` lists each community with the peers to pull from. Every 3 minutes the node pulls each community from each listed peer, scopes in a fixed order, at most 10 pages a peer. `osp community carry <id> --from <endpoint>` fills it, behind `community-fixtures`.
- **Records with media:** none. `fixture_note` is text. Community posts with media come with stage 6's placements.
- **Partners** (`db/partners.rs`, ADR 0023): per swarm, keyed by the media's author. At most 4 partners and 16 nodes on record a swarm. Each direction's faded bytes and its days in the last 30 are kept apart. A fetch gives partners 1 of its 3 places (`PARTNER_PLACES` in `sync.rs`, after the gate run of 2026-11-29); the other 2 go to nodes not worked with.
- **Holds** (`holds` table, ADR 0026 step 1): one row per reason a file is kept: hash, kind and an ID (`post`). The kinds are own, replica, distribute, prefetch and cache. A file's bytes go with its last hold. Endpoints serve from lists: the media endpoint the public list (own, replica, prefetch when shared), the hosting key the distribute list, the owner's devices anything held.
- **Quotas** (`storage` in `config.toml`): `replica_quota_mb` (10 GiB) and `cache_quota_mb` (5 GiB). Each counts the files held under it, so a file held twice counts in both and is on disk once. Own media has no quota.
- **Piece checks** (`store.rs`, ADR 0025): a random 1 KiB chunk from a node that says it holds a file, checked against the file's hash. A node without the file can't pass.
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
- **Pausing** stops all of the community's network work, serving included, and keeps its holds and records. It's for Kim's bandwidth, so it stops her upload too. Other nodes asking a paused node get the answer for something it doesn't have.
- **Unsubscribing** takes effect at once, before anything is sent. The node stops pulling, fetching and serving the community, releases its community holds (bytes go if no other hold keeps them), forgets its peers and cursors for it, and signs a withdrawal (below). It doesn't wait for anyone. Records already received stay in the store as legitimately received knowledge, unserved. Partner records stay and fade as they do now, so work Kim did isn't wiped if she comes back within their 30 days. Nothing is restored automatically if she does.
- **Viewing, opening or discovering a community never subscribes.** Only the subscribe request does, and it's never sent as a side effect.
- **The phone isn't needed.** All of it runs on the node.

**The participation declaration** (Doc 36, decision 35). On subscribing, the node signs a `participation` record with Kim's identity: the community, nothing else, and the usual `actor` and `published`. On unsubscribing, it signs a `withdrawal` naming the declaration. Both are in the membership scope, which stays closed: in stage 4 they're kept on Kim's node and served to nobody. Stage 6 decides who sees them, when Subscribers can reply. Building them now means a subscription has its declaration from the first day, and stage 6 doesn't have to reach back to subscriptions made before it.

### 4.2 Community peers and partners

**Peers.** A new table `community_peers`: for each community, nodes known to carry it, by media endpoint, with where each came from, when it last answered and when it last failed. At most 64 a community and 4,096 on the node. When full, the one with the oldest last answer goes. One that hasn't answered for 14 days is forgotten.

Kim's node learns peers from:

1. **The contact she subscribed through.**
2. **The founders,** once stage 9 gives a descriptor listing them. They're first contacts only, never required: once Kim has other peers, nothing goes through them.
3. **Nodes that pull from her** with an `ids` request for that community. Asking for it means carrying it, or at least reading it: a lead, nothing more.
4. **Referrals:** a new `peers { community }` request on `osp/community/0`. Bob answers with up to 8 of his peers that answered him in the last 7 days, chosen at random each day and the same 8 all day to anyone asking, so asking again learns nothing new. He answers only nodes in his own peer table for that community, so a stranger can't walk the list.

A referral is a lead, never evidence of work and never permission for a direct link (ADR 0018). Every peer is reached through its media endpoint, which is relay-only (ADR 0045 choice 5), so no address is given out.

**Partners.** ADR 0023's tables, with the community as the swarm: the swarm key is `community:` and the community ID, so it can never be mistaken for an author's key. Two kinds of work make a partner:

- **Media:** a complete download of a community file, every chunk checked, either way, as now.
- **Records:** a `get` answer whose records all passed the checking path and that Kim lacked. Records she already had, or that failed, count for nothing. Each record counts as its size in bytes.

The rest is ADR 0023's: at most 4 partners and 16 on record per community, each direction and its days kept apart, fading with ADR 0011's record. Stage 5 reads "served me, on which days" from this record for vouching; stage 4 only keeps it.

**Who Kim pulls from and fetches from:** in each round, 3 peers: 1 partner place and 2 for peers she hasn't worked with, at random among those that answered in the last 14 days (choice 3). If she has no partner yet, all 3 are other peers. A busy or absent partner gives its place to the next peer at once, as in ADR 0023. The same rule picks sources for a file.

**Nothing about Kim's partners or peers is sent anywhere** but the 8 referrals above, which name peers and say nothing about work.

### 4.3 Community holds

- **A new hold kind, `community`,** whose ID is the community ID. One hold per file and community: a file used by three records in one community is one hold. A file used by two communities has two holds and is on disk once.
- **A file is held for a community only while a live record of that community uses it.** When an author's delete takes the last such record, the hold goes, at once and without the stagger (4.4). A hold for another community, or another kind, stays.
- **Serving:** the media endpoint's public list gains files under a community hold of an active subscription. Community content is public (ADR 0045's rights table), so anyone may fetch such a file by its hash, as with a hosting reshare. A paused or ended subscription's files leave the list at once. A file on disk only for another reason isn't served because a community also uses it.
- **For stage 4's tests and run,** `fixture_note` gains an optional list of media references, behind `community-fixtures` like the rest of it. Stage 6's placements use the same hold code.

### 4.4 Scarcity first

**What Kim's node counts.** For each file a live record of an active community uses, the peers *confirmed* to hold it: those that served her a complete, checked download of it, or passed a 1 KiB piece check of it, in the last 7 days. A peer saying it holds a file is a claim, not a copy.

- **`have { community, blobs }`**, a new request on `osp/community/0`: up to 256 hashes, answered with which of them the node holds under that community's hold. It gives claims. It answers as for anything else a node doesn't have for files held only under other holds, or under a paused subscription.
- **A claim becomes a confirmed copy** when a piece check from that peer passes. At most 4 piece checks per file per day, and 600 a day for the node. A failed check is a mark against the peer, as in ADR 0025.
- Kim counts herself apart: "copies elsewhere" never includes her own.

**What to fetch.** Files a community wants and Kim doesn't hold, fewest confirmed copies elsewhere first, at random among equals so subscribers don't all fetch the same one. A file with no claim at all and a file with no confirmed copy are both scarce. Old or unpopular files aren't ranked lower for being old or unpopular. Fetching stops at the community's share of the budget (4.5) or when every wanted file has at least the target number of confirmed copies elsewhere (choice 2).

**Letting a copy go** (Doc 34, decision 16), when the community's share is full and a scarcer file wants the room, or the budget or a share is lowered:

1. Pick the held file with the most confirmed copies elsewhere, if that's at least the target.
2. Wait a random delay, uniform over 0 to 24 hours (choice 2).
3. Check again: a fresh `have` to its peers and piece checks of the claims.
4. Let it go only if the confirmed copies elsewhere are still at least the target. Otherwise keep it and mark it not to be picked again for 7 days.

At most 8 files of one community waiting at once, so the checks after the delay stay bounded.

**What overrides the wait** (Doc 23, part D): free disk under the node's 2 GiB floor, an author's delete, and unsubscribing. Under disk pressure, the node lets go of community copies with the most confirmed copies elsewhere first, without the delay or the check, until it's back over the floor, and says so in its status. Community holds never push out own posts, replicas or distributions. They come below them, above prefetched copies and the cache.

This mitigates many nodes letting the same file go together; it doesn't guarantee any number of copies. A local count is a local count, never taken as the network's.

### 4.5 One budget

- **One setting, `storage.community_quota_mb`** (choice 1), counting every file under a community hold, and community records' bytes. Like the other quotas, it counts holds: a file held by two communities counts in each of their shares, and once on disk.
- **Shared out by need, the same way tags share the evidence store** (ADR 0046 §3.2a): each community wants the bytes of the files it would fetch or keep under the target, plus its records, and the budget is cut level from the top, so a community wanting less than an even share keeps all of it and the rest is shared among the larger ones. A busy community can't take a small one's room. Kim never has to divide it herself.
- **A limit per community,** optional, in megabytes, set from the app's advanced settings. It caps what that community wants. It never raises a share past the budget or past the disk.
- **Records** count toward a community's share but aren't let go in stage 4: their retention is stage 12's. If a community's records alone fill its share, the node fetches no media for it and says so in its status ("can't keep any of its media in its share"), instead of looking healthy.
- **No community gets its own worker.** Pulls stay in the one 3-minute loop, one community after another, at most 10 pages each per peer. Media fetches go through the store's background fetches, at most 2 community files at once for the whole node, taken from the communities in turn. They count within `serving.max_upload_mbps` and the existing download limits like any other transfer, behind followed authors' media and anything an owner opened.

### 4.6 The measured run

In `osp-sim` on the simulated network, with real nodes. The marks go in `docs/testing/p12-hosting.md` before it runs, after an exploratory run, labeled as such, that tries targets of 3, 5 and 8 copies and delays of up to 6, 24 and 72 hours. Scenarios, from Doc 42 and Doc 23's table:

- One community growing from 20 to 1,000 subscribers: the founder's upload, peers and traffic per node as it grows, and whether newcomers get work.
- One node in 20 communities of different sizes and media: each one's share, and the busy one not starving the small ones or ordinary feeds.
- The author and the founders offline: what's still reachable.
- Many nodes letting copies go at once, with and without the stagger, and under disk pressure: files left with no confirmed copy.
- Subscribers telling lies: claims with no copy, and failed piece checks. They mustn't keep a real copy from being fetched.
- One node unsubscribing under normal and disk pressure, and one coming back.

Each reports availability (a file has a reachable confirmed copy) and reachability (a fetch of it succeeds), and the node's CPU, memory, disk and traffic.

### 4.7 The app

Behind the Front Page switch in Advanced, as stage 3's screens.

- **The subscribe sheet** says plainly what Kim's node will do before she says yes: it keeps part of this community's posts and media, up to her community budget, and sends them to other subscribers, using her upload; other subscribers can see that her node carries this community and which of its files it holds; it doesn't tell anyone what she reads, doesn't reshare anything under her name and doesn't make her a member. It names the budget, with a link to change it.
- **Each subscription** shows its state and a Pause, Resume and Unsubscribe button, what it holds, and any "can't keep" message from 4.5.
- **The community budget** sits under You → Home node, with the space used, each community's share, and the advanced limits.

Requests: `CommunitySubscribe { community, contact }`, `CommunityPause`, `CommunityResume`, `CommunityUnsubscribe`, `CommunitySubscriptions` (each with state, held bytes, files, files under the target, problems) and `CommunityLimit { community, mb }`. The quota goes through the existing config request.

## Tests

- **4.1:** subscribe, pause, resume, unsubscribe through every state; subscribing twice changes nothing; a founding record that fails its check, or no answer for 10 minutes of test clock, leaves no row, hold, peer or declaration; unsubscribing releases only that community's holds and stops serving at once, before the withdrawal is signed; opening a community's posts through a viewing endpoint subscribes nothing.
- **4.2:** the peer table stays within 64 and 4,096; referrals go only to peers, 8 at most, the same all day; partners are made by checked records and checked media and not by records already held; 1 partner place in 3; a busy partner's place goes to the next peer; a community swarm key never matches an author's.
- **4.3:** a file in two communities and a reshare is on disk once with three holds; releasing one leaves the others and their serving; an author's delete releases the community hold and not a replica of the same file; the media endpoint doesn't serve a file under a paused subscription or held only in the cache.
- **4.4:** fetch order by confirmed copies, unknown first; a claim without a passed piece check isn't a copy; letting go waits, checks again and cancels when copies fell; the piece-check limits; disk pressure, deletes and unsubscribing skip the wait; the 8-file bound.
- **4.5:** the level cut gives a small community all it wants; a per-community limit holds; quotas count holds, disk counts files once; records filling a share give the status message; with 20 communities, at most 2 community files fetched at once.
- **On the simulated network, with real nodes:** Kim subscribes through Bob and ends up pulling from and fetching from peers other than Bob, with Bob and the founder offline; a lying peer's claims don't stop a real copy being fetched; Kim unsubscribes and Alice's node, pulling from her, finds what it needs elsewhere.

**Exit (from Doc 42):** the rows of Doc 23's table (part G) that don't need standing or governance: a subscriber's phone disconnects and its node goes on; the author or founders offline; growth to 1,000 subscribers without a full mesh; 20 communities on one node; old unpopular and new scarce files under storage pressure; many nodes letting copies go at once; one file under several communities and other holds; unsubscribing under normal and urgent pressure; an author's delete; false hosts and stale claims; busy peers, concentrated partners and a small community; restarts and records out of order; and ordinary OSP unchanged. Returning with unexpired evidence, a founder's departure and restricted scopes wait for stages 5, 9 and 10.

## Choices for the maintainer

1. **The default community budget.** Doc 42's leaning, the node profile's storage limit, has nothing to take: node profiles (Doc 18) aren't built. Leaning: **10 GiB**, the same as the replica quota, a size an SBC node with a 128 GB disk can give, shown on the subscribe sheet with a link to change it, and never past the 2 GiB disk floor. The other choices: 0 until the owner picks one at the first subscription, as ADR 0026 does for Help Distribute (an extra step before the first subscription does anything useful), or a share of the free disk (changes as the disk fills, so the share of each community moves on its own).
2. **The copies to aim for, and the delay before letting one go.** Both explored first (4.6), as Doc 42 asks. Leaning: **start the exploration at 5 copies and a delay of up to 24 hours**, and fix both from it before the marks are written. Five is enough that a node letting one go still leaves four, and few enough that a 20-subscriber community can reach it. A day covers the nodes that let go when they all hit their budget the same evening.
3. **Partner places.** Leaning: **1 in 3**, ADR 0023's tested value, as `PARTNER_PLACES` is now, for both pulling records and fetching media.
4. **Pausing stops serving too.** Leaning: **yes**, as in 4.1: an owner pauses to get back her bandwidth. The other choice is pausing only fetching and pulling and going on serving what's held, which helps the community more but uses her upload while she has said pause.
5. **Records count against the budget but aren't let go until stage 12.** Leaning: **yes**, as in 4.5, with the "can't keep" status when they fill a share. The other choice is to leave records out of the budget until stage 12, which is simpler but lets a busy community's records grow past what the owner set.

## Consequences

- An owner has one decision to make, subscribing, and one setting, the budget. Everything else is automatic and shown.
- A community needs no server and no founder online: any subscriber's node serves what it holds, and the scarce files are the ones nodes keep.
- Other subscribers can tell that Kim's node carries a community and which of its files it holds. That's what serving them means, and the subscribe sheet says so. Nobody learns what she reads, and partners and work stay on her node.
- `community_carried` and `osp community carry` go; tests move to the subscription.
- New things an attacker could try: filling Kim's peer table (bounded, and the oldest answer goes, not a working peer); lying about copies to make others let theirs go (a claim isn't a copy until a piece check passes, and letting go checks again); asking for referrals to list subscribers (only peers get answers, 8 a day). Sybil resistance in community discovery is reviewed before the public release, in P15 ([roadmap](../06-roadmap.md)).
