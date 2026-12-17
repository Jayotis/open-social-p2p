# ADR 0046: `@-` tags and emerging groups

**Status:** Accepted (2026-12-01), the maintainer took every leaning in [Choices](#choices-for-the-maintainer). Revised the same day after an outside review ([Revision](#revision-2026-12-01)), and amended with [§3.2a Kept evidence](#32a-kept-evidence) when 3.4's planning found that strangers' evidence didn't last, and again on 2026-12-02 to [drop by relationship](#amendment-2026-12-02-dropping-by-relationship) when 3.4's run found none of 250 groups at a full store. The spec for stage 3 of the [P12 build plan](../42-p12-build-plan.md#stage-3----tags-and-emerging-groups-docs-21-31-adr-0046). It carries out parts A–C and the stage 3 rows of F in [Doc 21](../21-p12-1-discovery-and-organic-formation.md), with the technical direction in [Doc 31](../31-p12-technical-discovery-and-formation.md). Matching established communities (Doc 21 D) and proposals (E) are stage 9's. Code follows in parts 3.1–3.5, one PR each, in the order 3.1, 3.2, 3.3, 3.5a (node requests), 3.2b (kept evidence), 3.4, 3.5b (the app).

## Context

Alice, Jimmy and Kim post about prospecting and reshare each other's posts. Some of their posts carry `@-gold`, which says the post belongs to a community about gold before any such community exists. After a few days of this, Kim's node should notice that these people keep sharing each other's `@-gold` posts and show her an emerging group on Discover: "people around `@-gold` your node has seen, and three who could found it". It's a local observation. It makes nobody a member, sends nothing, and needs nobody online.

What the code has today, checked on main at cec3529:

- **Posts** are `Note`s in `objects`. Replies are kept apart (ADR 0028) and are never posts. A post's `published_ms` is its signed date, clamped to when it arrived, so a post can't date itself in the future.
- **Reshares** are `Announce`s in `objects`. `refs` maps each one to the post it reshares. A reshare carries no text: its tags are its original's, if this node holds the original.
- **The search index** (ADR 0014) is kept in step with posts by `index_for_search` and `remove_from_search`, called on every way a post comes and goes: stored (`insert_object`), deleted or blocked (`drop_objects`), hidden by the hide list (through `drop_objects`), evicted, signed by a revoked key (`drop_revoked`), and opened-only or no longer opened-only (`db/opened.rs`). An opened-only post is never indexed. It's derived, so `Db::open` builds it when it's missing.
- **The Universe** (ADR 0034) groups people from their public acts with Louvain (`cluster.rs`) into one tree where everyone is in exactly one group. `world.rs` keeps the result and regroups a large world on a background thread. Neither fits overlapping groups, and Doc 31 says to leave both as they are.
- **Unicode:** `icu_normalizer` and `icu_properties` 2.3 are already built into every node, through iroh → url → idna. Using them directly adds no new crate to the tree.
- **The app** has Home, Universe and You. There's no Front Page tab yet; Doc 42 puts it behind a switch in Advanced until P12's core is done.

## Decision

### 3.1 Tags

**The grammar** (choice 1). A tag is `@-` followed by a name:

- **Where one starts:** at the start of the text, or after whitespace or one of `( [ { " ' “ ‘ «`. So `alice@-gold` is not a tag, and neither is anything inside a link such as `https://x.org/@-gold`, because a URL never has whitespace before its `@`.
- **The name:** letters, marks and digits (Unicode general categories L, M and N), with single hyphens between them. It ends at the first other character. A trailing hyphen isn't part of it, so `@-gold-.` is `gold`. Two hyphens in a row end it, so `@-gold--x` is `gold`. Underscores and dots end it too.
- **Its key,** what matching uses: the name uppercased, then lowercased (Rust's `to_uppercase` and `to_lowercase`, Unicode's full case mappings), then in NFC. `@-Gold` and `@-gold` are one tag, and so are a precomposed `é` and `e` with a combining accent. Going through uppercase makes letters with two small forms meet: `σοφοσ`, `σοφος` and `ΣΟΦΟΣ` are one tag, and so are `Straße` and `STRASSE`. Turkish dotless `ı` folds into `i` too. Lookalikes from different scripts (Latin `a` and Cyrillic `а`) stay different tags, as Doc 21 asks. The text shown is the author's own spelling.
- **Bounds:** a key of at most 64 characters, and at most 16 different keys in a post. A longer name isn't a tag at all; it's not cut short to fit. After the 16th, further tags in the post are ignored.
- **Nothing else changes:** `#gold` stays plain text, and so does `@alice`. The signed text isn't touched, and older apps show the tag as the text it is.

The parser goes in `osp-proto` (`osp_proto::tags`), so the node, `osp-sim` and later the app's renderer all read tags the same way. Posts are plain text with no code blocks or markup, so there are no code rules.

**The index** is a new derived table:

```sql
CREATE TABLE post_tags (
    tag          TEXT NOT NULL,     -- the key
    post         TEXT NOT NULL,     -- object ID
    actor        TEXT NOT NULL,
    published_ms INTEGER NOT NULL,
    shown        TEXT NOT NULL,     -- the author's spelling
    PRIMARY KEY (tag, post)
);
CREATE INDEX post_tags_by_post ON post_tags(post);
```

It changes everywhere the search index changes for a post: one helper `index_post(conn, id, note, published)` calls both, and `remove_from_search` for a post removes its tags. So it follows stores, deletes, blocks, the hide list, eviction, revocation and the opened-only rules with no new call sites to forget. Like the search index it isn't in `MIGRATIONS`: `Db::open` builds it from `objects` when it's missing, skipping opened-only posts. (**Amended 2026-12-16:** a migration now makes it, on a database that hasn't got it, built the same way from `objects`. The triggers that mark tags name this table, and SQLite won't drop or rename a column in a database where a trigger names a table that isn't there: a new database, whose migrations ran before the index was built, refused such a migration. `Db::open` still builds it again if it has gone missing.) Its size is bounded by the posts this node keeps, at most 16 rows each.

### 3.2 Evidence

**Only reshares make links** (Doc 21's table). Jimmy resharing Alice's `@-gold` post is one act between Alice and Jimmy under `@-gold`, dated by the reshare's day (UTC). Alice's own tagged posts show interest, not a link to anyone. Likes, views, follows, directory listings, replies and work never make a link. A reshare of your own post doesn't count.

The evidence isn't a second table to keep in step. It's read when a tag is evaluated (*superseded by [§3.2a](#32a-kept-evidence): evidence is read from the kept store, which outlives ordinary copies*):

```sql
SELECT a.actor, t.actor, a.published_ms
FROM objects a JOIN refs r ON r.id = a.id JOIN post_tags t ON t.post = r.ref
WHERE a.kind = 'Announce' AND t.tag = ?1 AND a.published_ms >= ?2 AND a.actor <> t.actor
```

A deleted, blocked, hidden, evicted or opened-only post or reshare isn't in those tables, so it isn't evidence either.

**From acts to a link's weight** (starting values from Doc 21, explored in 3.3 before the measured run):

- **A 30-day window** of reshare dates.
- **At most one act per pair per day per tag,** whichever direction. Jimmy resharing ten of Alice's posts on Monday is one day of contact. That's the cap Doc 31 asks for, and it means one busy afternoon can't build a link.
- **The weight** is the sum over the pair's days of `0.5^(age in days / 14)`: a 14-day half-life.
- **A link's days:** how many different days it has an act on.

**Changes mark tags to evaluate again.** A table `tags_due(tag PRIMARY KEY, since_ms)`. When a tagged post is indexed or removed, its tags are marked. When a reshare is stored or removed and its original is tagged, the original's tags are marked. Once a day every tag with a candidate is marked too, because weights fade and acts leave the window as days pass even when nothing arrives.

### 3.2a Kept evidence

*Added 2026-12-01, before the measured run.* Planning 3.4 found that §3.2's evidence barely exists for strangers. Kim's node keeps what a directory lists of Jimmy, at most his 5 newest posts and 5 newest reshares, and drops the rest each time his listing changes (`keep_found_with`, ADR 0015, ADR 0025). If Jimmy reshares a few `@-gold` posts a day, Kim's node holds about one day of his acts at any time, so a link with him never reaches the 3 days a seed needs. Groups among people Kim follows work, because their reshares come by sync and stay. But Doc 21's Kim mostly notices groups of people she doesn't follow yet.

So a node keeps the **evidence** of strangers' acts, not their reshares: enough to show that an act happened, in a store of its own with its own bound.

**What's kept: one record per counted act.** §3.2 counts at most one act per pair per tag per day. A kept act is one per resharer, author, tag and UTC day. It's directed, because a potential founder is someone whose post was reshared. If Jimmy reshares ten of Alice's `@-gold` posts on Monday and she reshares one of his, two acts are kept, not eleven. Each act keeps the signed reshare that backs it and the signed original it points at, so it can be checked again and removed. Duplicates are dropped before any limit is applied. One reshare of a post tagged `@-gold @-tin` backs two acts and is stored once, and an original backing many acts is stored once. If the kept reshare is deleted, its day's act goes, even if another reshare that day could have backed it: spares aren't kept.

**One store for all evidence.** Every counted act has a record in the store, whatever brought its reshare: a follow, a directory listing, or a post opened and then reshared. An act is recorded when the node holds both the reshare and its tagged original, so a reshare that arrives before its original counts once the original does. §3.2's evidence is then read from the store alone, not from `objects`. That way the limits below govern all evidence alike, and nothing depends on whether an ordinary copy is still around.

**Copies move in when ordinary copies leave.** While the node holds the reshare and the original as ordinary objects, the record points at them and nothing is stored twice. When either leaves `objects` for a reason other than being removed, its signed copy moves into the store, in the same transaction. That covers an eviction, a found person's listing moving on, and an unfollow followed by the posts' eviction. So Kim unfollowing Jimmy, or her node evicting his posts for space, doesn't take away the days he's already shown.

**Nothing comes back that was taken away.** A record or a copy is admitted through the protections that already guard `objects`, not new ones:

- A reshare or original with a tombstone, which the node keeps once it knows of a `Delete`, is never recorded again. A `Delete` of an object the node keeps only as a copy leaves a tombstone, as one of a held object does. That holds even when a directory still lists an outdated copy.
- One signed by a key revoked from before its signing is refused, as `objects` refuses it.
- A person whose withdrawal from listings the node knows, by date (`withdrawn_people`, `taken_back`), isn't recorded from an older listing.
- The block list and the hide list are checked on the way in, as for any object.

**A store of its own.** The ordinary rules for found content don't change: a found person's 5 posts and 5 reshares, and what is shown of them, stay as ADR 0015 and ADR 0025 have them. Kept evidence:

- isn't in `objects`, so it never reaches the feed, search, the Universe, profiles or replies, and it's never served or passed on;
- keeps no media: neither attachments nor a hold on any file;
- is only read when a tag is evaluated.

**It goes when its acts stop being acceptable,** through the same paths that remove ordinary objects, so each removal reaches both:

- **Deleted:** a `Delete` of the reshare or of the original, however the node learns of it (from a follow or from a listing, as ADR 0025 reads them).
- **Blocked:** either person, the reshare or the original.
- **Hidden:** by the hide list, as anything it names is.
- **Revoked:** signed by a key revoked from before it was signed.
- **Withdrawn:** either person's own profile says they may not be listed (`withdrawn_people`). Evidence outliving a listing is the point. Outliving someone's choice not to be listed isn't.
- **Old:** acts older than the 30-day window, whatever the store holds.

A directory merely no longer listing someone removes nothing.

**Fair limits, in acts and in bytes.** Keys cost nothing, so neither first-come nor strongest-first decides what's kept:

- **Per identity:** each resharer has a cap on their kept acts, across tags. A cap per tag isn't enough, because one person could then fill every tag.
- **Overall:** the store has two budgets, a number of acts, which bounds a pass's work, and a hard limit in bytes, which bounds the disk. Signed posts vary in size, so a count alone doesn't bound bytes. The bytes counted are a fixed amount per act and per copy plus each copy's signed JSON, as measured in SQLite (see the numbers below).
- **Between tags:** when either budget is full, every tag above a level is cut to it, so the store is shared evenly between tags. Equal tags give up acts lower name first. A copy goes when no kept act needs it, or when its object is held again. The pass trims the store before it evaluates tags: acts past the window first, then acts past a resharer's cap, oldest first, then the drops for the budgets.
- **Within a tag, by relationship** ([amended 2026-12-02](#amendment-2026-12-02-dropping-by-relationship); it was by resharer). The unit is a pair under the tag, Alice and Jimmy, whichever of them reshared. A pair's *link* is one act on its newest day, and its newest act the other way if that day has none. Its *depth* is one act on each of its two days before that. Everything else is *surplus*. The order:
  1. Surplus, oldest first. One pair's thirty days never cost another pair its first three.
  2. Pairs fall into two pools. *Established* pairs have acts on three days, or are marked (below). *New* pairs are the rest. New pairs are guaranteed a quarter of the tag's room, so established groups can't take it all and a new one can still reach three days. Either pool may use what the other leaves.
  3. New pairs: one-day pairs first, then the oldest. A flood of isolated acts fills the reserve and nothing else.
  4. Established pairs with no act in 7 days, whole, oldest first, so inactive relationships expire.
  5. The rest of the established, in classes: depth where both people keep another pair with depth, then links where both keep another link, then someone's last pair with depth, then someone's last link. A member needs only links into a group; only a few pairs need three days to seed it. Within a class, the person keeping the most gives one up, to their partner ranked highest in a fixed order (a BLAKE3 hash of the identity). A large group keeps a dense core and everyone else linked into it. A thin, even spread would leave too few triangles to grow from, and a small group beside it keeps its own.
- **The mark** (`tag_pairs_marked`). A pair is marked when an act gives it acts on three different days within the window, and the mark goes with the pair's last act, however that goes: past the window, a trim, a delete, a block, the hide list, a revoked key or a withdrawal. The mark only keeps a pair in the established pool once its older days are dropped; otherwise a pair cut to its link would compete as new. **A mark isn't evidence.** Links, seeds and groups come from acts alone, and §3.3 seeds only from three days of acts the node holds. Marks count against the byte budget.

The split between tags keeps a burst under `@-gold` from touching `@-prospecting`'s share. Within a tag, isolated acts go before recurring relationships: 30 new keys resharing once each, or a person resharing hundreds of posts a day, fill the new pairs' reserve and don't break three prospectors' days. A pair keeps at most four acts under pressure, so one prolific pair can't take a tag. Directories' limit on new listings an hour slows how fast new keys arrive at all.

**What fairness doesn't do.** It shares the store evenly. It isn't a defence against coordinated abuse. Thousands of new identities under one tag thin out every resharer's share in it, and thousands of new tags thin out every tag's share, until real groups lose days they needed. Nothing extra is built against that in stage 3. The measured run sends these floods at a full store, reports how discovery behaves, and writes the limits it finds here. Stage 9's founding relies on witnessed evidence (Doc 36), not on this store.

**The numbers** (choice 6, fixed 2026-12-01 from exploring on the Pixel 3 XL and x86; checked again on the ODROID M1S when it arrives):

| Limit | Value |
|---|---|
| Per identity | 1,000 acts |
| Overall | 100,000 acts |
| Disk | 256 MiB, as counted |
| Window | 30 days (§3.2) |

**What's counted against the 256 MiB:** 1,000 bytes for each act, 250 for each mark (measured at about 170 on x86), and for each copy its signed JSON plus 450 bytes. Measured in SQLite (`dbstat`), an act's record and its indexes take about 800 bytes as filled and about 950 once trims have churned the pages. A copy takes about 440 bytes beyond its JSON (its id and author in the row and two indexes), whatever the JSON's size, so a fixed amount fits where a percentage didn't: copies came to 170% of their JSON for 280-character posts and 115% for 10,000-character ones. With every act's reshare and post kept as a copy, 100,000 acts of ordinary posts take a 200 MiB file and count 218 MiB, so the act budget binds. With long posts the byte limit binds first, at about 30,000–40,000 acts. Filling adds at most 58 MiB of WAL between checkpoints.

**Trimming costs almost nothing when nothing is over.** Triggers keep running totals in the same transaction as each change: acts, copies and copy bytes in all (`tag_act_totals`), each resharer's acts (`tag_act_resharers`), and each resharer's under each tag (`tag_act_counts`), with each copy's size stored when it's kept. A copy goes the moment no act needs it, or when its object is held again. Expired acts are found through an index on the day, so expiry is checked every pass. A trim then reads the totals and indexes, not the acts. A large cleanup goes in batches of 100 acts, each its own transaction, letting go of the database lock between them, so it doesn't stop the node serving media, syncing or answering the app. Only a tag to cut is read, a thousand acts at a time, and its drops are chosen with no lock held (`db::evidence::order`).

| On the Pixel 3 XL, store full | Before | After |
|---|---|---|
| Trim, nothing to drop | 0.75 s | under 1 ms |
| Trim, 100 acts over | 1.7 s | 80 ms |
| Trim, a tenth over (10,000 acts) | 4–6 s, one transaction, 75 MiB WAL | 15–20 s in 100 batches, others wait at most 0.36 s, 8 MiB WAL |
| Whole pass (trim, evaluate 20 tags, save) | 1.0 s | 0.25 s |

What's left in a batch is mostly the flash's sync at each commit. The exploration is `db::evidence::explore`, an ignored test, run by hand on the hardware being sized.

**What it can't do:** if Kim's node finds Jimmy today, it can't recover his last 30 days, because no directory lists them. It collects his acts from that day on, so a group that's been active for weeks shows up some days after her node finds it, not at once.

### 3.3 Candidate groups

**Seed expansion,** pure code over one tag's links like `cluster.rs` (a new module `groups.rs`; numbers are starting values, choice 3):

1. **Seeds** are links with acts on at least 3 different days, strongest first. A short burst never seeds.
2. **Growing** a seed (*amended 2026-12-01, see [Amendment: growth and checking](#amendment-2026-12-01-growth-and-checking)*): a group's **fitness** is the share of its members' weight under the tag that stays inside it, each link inside counting for both its people. Someone joins when they have links to **at least two** of its members and adding them raises the fitness. Whoever raises it most joins first (ties to the most weight to the group, then the lower identity), and it repeats until nobody raises it or the group has 200 people. Needing two members means one prolific author can't pull in everyone who reshared them: each of those has a link to the author only. Nobody is asked for a share of their own weight while the group is still small, so an even group of any size grows whole. Someone from another group with a few links to this one brings all their other links with them, which lowers the fitness, so they stay out.
2a. **Checking** what grew: a member who gives the grown group less than **a third** of their weight under the tag leaves, repeated until nobody does. A bridge, Dana active in two groups, gives each about half and stays in both.
3. **The next seed** is skipped if both its people are already in one group. Two groups sharing two-thirds of their people (Jaccard) are one: the larger is kept.
4. **A group is suggested** when it has at least 3 people, acts inside it on at least 3 different days in the window, coming from at least 2 different pairs (with any one pair's acts left out, at least 2 of those days remain), and at least 3 **potential founders**: members with a tagged post of their own that another member reshared, links to at least two other members, and acts inside the group on at least 2 different days. A group that doesn't qualify yet is kept and looked at again. It's never shown. A group of 2, a seed pair nobody joined, is never kept: it could never be suggested.

The same tag can give several groups (prospectors and investors both using `@-gold`), and one person can be in several, under one tag or many. Nothing here names a member, a founder or a community: a candidate is a suggestion to the owner only.

**For comparison** (3.4 only, not in the node), the same tag graph goes through `cluster.rs`'s Louvain, which can't put anyone in two groups. The report shows where the two differ.

**Kept between passes:**

```sql
CREATE TABLE tag_groups (
    handle      INTEGER PRIMARY KEY,  -- random, local only
    tag         TEXT NOT NULL,
    shown       TEXT NOT NULL,        -- the spelling most used in its posts
    members     TEXT NOT NULL,        -- JSON identities, sorted
    founders    TEXT NOT NULL,        -- JSON identities, sorted
    days        INTEGER NOT NULL,
    suggested   INTEGER NOT NULL,     -- 0 or 1
    first_ms    INTEGER NOT NULL,
    updated_ms  INTEGER NOT NULL,     -- the pass that last saved it
    last_act_ms INTEGER NOT NULL      -- the day of its last act, for the limits
);
CREATE TABLE tag_group_answers (
    handle   INTEGER PRIMARY KEY,
    answer   TEXT NOT NULL,           -- interested, later, no
    until_ms INTEGER                  -- for later
);
CREATE TABLE tag_group_dismissed (
    id       INTEGER PRIMARY KEY,
    tag      TEXT NOT NULL,
    shown    TEXT NOT NULL,
    members  TEXT NOT NULL,           -- JSON identities, sorted, at most 500
    at_ms    INTEGER NOT NULL
);
```

**A handle stays with its group** as the group changes. When a tag is evaluated again, new and old groups of that tag are paired one to one: the pair sharing the most people (Jaccard) first, then the next, ties going to the older handle, and only pairs sharing at least half. So a group that gains or loses a few people keeps its handle and the owner's answer. When a group splits or two merge, only the closest part keeps the handle; the others get new handles with no answer, so Interested is never copied onto a group the owner didn't answer. An old group nothing matches is removed, with its answer. A handle is never sent anywhere and isn't a community ID.

**When it runs:** a pass every 10 minutes, the first 10 minutes after the node starts, on a blocking thread as the Universe's background grouping is. A pass evaluates due tags, oldest mark first, until it has used 2 seconds, checking the time between seeds as well as between tags. A tag cut off in the middle stays due at the front of the queue, and the next pass resumes it at the seed it reached if its evidence hasn't changed since, or starts it over if it has. In a tag's graph each person keeps only their 200 strongest links, as many as a full group has (a link stays when it's among the 200 strongest of both its people; 50 until the [growth amendment](#amendment-2026-12-01-growth-and-checking)), so one prolific person can't fill the graph and push others out, and the graph is bounded at 20,000 links, dropping the links whose last act is oldest. At most 1,000 tags and 200 suggested groups are kept; past that, the ones inactive longest are dropped first, not the weakest, so a small new group isn't pushed out by large old ones.

**Interested, Later, No** (choice 4): saved by handle. Later hides the group for 7 days. No hides it until the owner takes it back. Interested only marks it in stage 3. Stage 9 is where interest starts coordination; until then it sends nothing.

**A No outlives its group.** Answering No also saves a record in `tag_group_dismissed`: the tag and the group's members (its strongest 500 if ever more). The record stays when the group itself is removed. A group that later forms under the same tag and shares at least half its people with a record (Jaccard) stays hidden, so a group that fades and comes back isn't suggested again. Taking the No back removes the record.

### 3.4 Measured run

Real nodes on the simulated network, with the test clock moving through 30 days. `docs/testing/p12-discovery.md` sets out the dataset, seed, expected groups and limits **before** the run, as Doc 21 F asks, then reports it once.

| Case | Passes when |
| --- | --- |
| Prospectors and investors, 8 people each, share `@-gold`, with Dana in both | Two groups, Dana in both, on every observing node that holds most of either's acts |
| *Added with the growth amendment:* 10 and 50 prospectors all resharing each other | One group each |
| A group resharing on only 2 days | No suggestion |
| One prolific author with 50 resharers who don't reshare each other | No group containing more than the author and one resharer |
| A burst: 30 new identities resharing each other's `@-gold` posts within one day | No suggestion |
| Strangers listed together in one directory, all using `@-gold`, never resharing | No suggestion |
| Churn: a quarter of the nodes restart and a tenth stop for good | Handles and answers survive. No group is suggested again after a No |
| Deletes, blocks and the hide list | Removed posts and reshares stop counting at the next pass |
| *Added with §3.2a:* three strangers, found through a directory, resharing each other daily | Group discovered |
| Strangers whose listings move on several times a day | Their earlier days' acts are still counted |
| Kim's node finds a group already active for weeks | Discovered from the acts kept from then on |
| Prolific resharers, hundreds of reshares a day | Hold no more than their share of kept evidence |
| A small group alongside a large one under the same tag, the store full | Both still discovered |
| A burst of new keys under one tag, the store full | Other tags' kept evidence is untouched |
| An original or reshare deleted, a person blocked or withdrawn | Its kept acts are gone once the node knows |
| Node restart | Kept evidence survives |
| Budget exhausted | Eviction follows the fair order, and the store stays within its budget |
| Kept evidence | Never in the feed, search, the Universe or a profile, and never served |
| Kim unfollows Jimmy, and her node then evicts his posts | His acts' days still count |
| Jimmy deleted a reshare, and a directory lists an outdated copy of it | The act isn't recorded again |
| Thousands of new identities under one tag, and thousands of new tags, at a full store | Reported, not passed or failed: how discovery degrades, written into §3.2a's limits |

**Cost at 5,000 people** with `osp-crowd`'s world given tags: CPU time of a pass with every tag due, peak memory, and the tables' disk size, on x86_64 and on the Pixel 3 XL as the SBC's stand-in. It also reports how long the passes take to clear every due tag, the largest backlog of due tags, and the longest a tag waited. Limits for the report: a pass with every tag due within 2 s of CPU on the Pixel, with no growth in the Universe's or the feed's response times. The run also checks that no network traffic comes from discovery: a pass reads the database and nothing else.

### 3.5 App and node requests

**Split around the run** (maintainer, 2026-12-01): the node requests and the CLI are built before 3.4, so the measured run answers groups through them and the churn case tests the real requests. The app's Front Page tab follows the run. `SimSettings::groups_every` lets tests and the harness run the pass more often than every 10 minutes.

- `ClientRequest::EmergingGroups` → one entry per suggested group not hidden by an answer: handle, the tag as shown, how many people, the potential founders and a few members as profiles this node holds (named people the owner follows first), a few of its posts, its days, and the answer if any. Bounded to 50 groups, 20 people and 10 posts each. The entry is built from the current tables when it's asked for, not from the last pass, so a deleted or hidden post and a blocked person are gone from it at once. A switch in the request lists the dismissed groups instead, from `tag_group_dismissed`, so a No can be found and taken back.
- `ClientRequest::AnswerGroup { handle, answer }`, with `answer` one of interested, later, no, or none to take an answer back. A dismissed group whose own group is gone is taken back by its record's ID, with `ClientRequest::TakeBackGroup { record }`.
- The CLI gets `osp groups` and `osp groups answer`.
- **Pages and order** (maintainer, 2026-12-02, after 3.4 kept 164 friend groups and showed 35): `EmergingGroups` takes a `page`, counted from 0, and answers whether there's a next one, so every kept group can be reached. The groups are ordered by newest activity, and a page holds at most 3 of one tag (`GROUPS_PER_TAG`) while other tags have groups left. The rest wait for a later page, ahead of newer ones. A page with room left and no other tag's groups to fill it takes the waiting ones, so one tag's ten groups are still one page. The order is built from the current tables on each request. If it moves between two pages, the app skips a group it has already shown. The dismissed list pages the same way, by 50.
- **The app:** the Front Page tab arrives behind a switch in Advanced (Doc 42), holding only Discover, which holds only the emerging groups. Each says "Seen from your node", with no count presented as global. Activity says nothing about emerging groups in stage 3.

## Tests

- **3.1:** parser vectors: case, final and plain sigma, `ß` and `SS`, NFC against decomposed text, Japanese and Arabic names, lookalikes kept apart, starts after whitespace and brackets, not after a letter or inside a URL, hyphen rules, 64 and 65 characters, the 17th tag, `#gold` and `@alice` unchanged. The index: the same post twice, a delete, a block, a hide, eviction, an opened-only post (never indexed) and its promotion (indexed), a restart, and a rebuild from scratch equal to the index kept incrementally.
- **3.2:** ten reshares by one pair in one day weigh as one; a self-reshare and a like don't count; the 14-day half-life and the 30-day window under the test clock; a deleted reshare leaves the evidence; each change marks the right tags.
- **3.3:** on fixed graphs, two groups sharing a tag and a bridge in both; a star (one author) gives no group; a two-day group isn't suggested, nor one whose three days all come from one pair, nor one whose founders each acted on one day; a person with hundreds of links keeps only 50 and doesn't push others out; handles survive a member joining and leaving, and a restart; a split keeps one handle and its answer, and Interested isn't copied; a group answered No that fades and comes back stays hidden; a tag cut off by the time limit resumes and ends with the same groups as an uncut pass; the same evidence gives the same groups.
- **3.4:** the measured run above.
- **3.5:** the requests' bounds and answers; a post deleted and a person blocked after a pass are gone from the next request; the dismissed list and taking a No back; and an app test for the Discover list's labels.
- **No regressions:** the existing search, feed, Universe and reply tests stay as they are.

## Choices for the maintainer

Choices 1–5 accepted as leaned, 2026-12-01. Choice 6 came with §3.2a, and was fixed the same day as explored.

1. **The grammar.** Leaning: **as above**: NFC and lowercase (uppercase first since the [revision](#revision-2026-12-01)), letters, marks and digits with single inner hyphens, 64 characters, 16 tags a post, starting only after whitespace or an opening bracket or quote. Doc 42 leaned towards the `unicode-normalization` crate; **`icu_normalizer`**, already built into every node, does the same and adds nothing. The other choice for the key is NFKC, which also makes full-width `ｇｏｌｄ` and `gold` one tag. It folds more than Doc 21's "don't assume lookalikes are identical" wants, so the leaning is NFC.
2. **Which day an act is on.** Leaning: **the reshare's signed date**, clamped to its arrival as every post's is. The other choice is the day it reached this node. That would stop backdating, but a node that comes across a group late would get all of its acts on one day and wait days before seeing a group that's been running for weeks. The harm from backdating: Mallory makes a dozen keys, signs reshares between them dated over three days, and gets them listed in a directory Kim reads. Kim then sees an emerging group around Mallory's tag on Discover. That costs Mallory an evening, and gets a suggestion on the nodes that hold the posts. It doesn't get members, authority or messages. Founding (stage 9) uses witnessed evidence (Doc 36), not these dates.
3. **The seed-expansion numbers.** Leaning: **start with** 3 days for a seed, 2 members and a third of the weight to join, 200 people at most, two-thirds overlap to merge, half to keep a handle, 3 people, 3 days and 3 founders to suggest. 3.3 explores them on the test graphs first, and they're fixed and written here before the measured run. They aren't tuned afterwards to pass. **Fixed in 3.3 as started** (see [Numbers](#numbers-fixed-in-33)).
4. **Later and No.** Leaning: **Later hides for 7 days; No hides until taken back.** Doc 21 says future interest can reopen coordination, so a No isn't permanent, but nothing reopens it except the owner.
5. **The pass.** Leaning: **every 10 minutes, at most 2 seconds of CPU**, with the daily marking for fading. A group then shows up within about 10 minutes of the act that completes it, which is plenty for something that takes three days to form.
6. **The kept evidence's limits** (§3.2a, added before the run). Leaning: **explore from** 1,000 acts per identity and 100,000 in all on the Pixel 3 XL, with a hard byte limit set from what those measure in SQLite, then fix all three here before the measured run. The other choice is fixing them now. The store's cost on an SBC isn't known yet, and the run shouldn't measure numbers picked blind. **Fixed as explored** (§3.2a): 1,000 per identity, 100,000 in all, 256 MiB. Exploring found the trim, not the store's size, was the cost, so the maintainer kept the numbers and had the trim made cheap and batched instead of lowering them.

## Revision (2026-12-01)

An outside review of the accepted ADR raised eight points; all were judged valid and are written into the sections above.

1. **Fairness in the bounds** (§3.3 When it runs): each person keeps their 50 strongest links per tag, instead of the tag keeping its 2,000 people with the most weight, which let a few heavy resharers decide who is seen. At the tag and group limits the longest inactive go first, not the weakest.
2. **A No outlives its group** (§3.3): `tag_group_dismissed` keeps the tag and members; a returning group sharing half its people stays hidden, and the groups request can list dismissed groups so the No can be taken back.
3. **Handles match one to one** (§3.3): closest overlap first, ties to the older handle. Interested is never copied onto a split or merge.
4. **The key** (§3.1): uppercased, then lowercased, then NFC, so a final or plain sigma and `ß`/`SS` meet. Unicode case folding would do the same, but no crate already in the tree offers it, and this gets the same result for these cases. The maintainer agreed.
5. **Days from more than one pair** (§3.3 step 4): a group's 3 days come from at least 2 pairs, and each founder has acts on at least 2 days, so one pair resharing on three days can't carry a group.
6. **The time limit inside a tag** (§3.3 When it runs): checked between seeds, and a cut-off tag resumes in the next pass.
7. **The run reports the queue** (§3.4): time to clear every due tag, the largest backlog, and the longest wait.
8. **Requests read the current tables** (§3.5): removed posts and blocked people vanish from the groups request at once, not at the next pass.

## Numbers fixed in 3.3

3.3 tried the starting values on the test graphs of the 3.3 tests and the 3.4 cases (two groups sharing `@-gold` with a bridge, a star of 50 resharers, two-day and one-pair groups, founders active on one day, one person with 300 links). Every case came out as the measured run expects with the starting values, so they stay as they are, for 3.4 to measure:

| Number | Value | In the code |
| --- | --- | --- |
| Links kept per person, per tag | 200 strongest, kept by both (50 before the growth amendment) | `groups::KEEP_LINKS_EACH` |
| Links per tag | 20,000, oldest last act dropped | `groups::MAX_LINKS` |
| Days on a seed link | 3 | `groups::SEED_DAYS` |
| To join: links to members, and raising the fitness | 2 | `JOIN_LINKS` |
| To stay once grown: share of weight | a third | `MEMBER_SHARE` |
| Most people in a group | 200 | `MAX_PEOPLE` |
| Overlap to merge | two-thirds | `MERGE_OVERLAP` |
| Smallest group kept | 3 | `KEEP_PEOPLE` |
| To suggest: people, days, days with any one pair left out, founders | 3, 3, 2, 3 | `SUGGEST_*` |
| A founder: links to members, days | 2, 2 | `FOUNDER_LINKS`, `FOUNDER_DAYS` |
| Overlap to keep a handle, or to be hidden by a No | half | `db::groups::SAME_GROUP` |
| Tags and suggested groups kept | 1,000 and 200 | `MAX_GROUP_TAGS`, `MAX_SUGGESTED` |
| Pass | every 10 minutes, 2 s | `PASS_EVERY`, `PASS_BUDGET` |

Three points the text above left open, settled in 3.3:

- **"From at least 2 pairs"** means the days don't all hang on one pair: with any one pair's acts left out, at least 2 of the group's days remain. Alice and Bob resharing each other on three days, with Carol and Dan joining on one of them, isn't suggested.
- **Whether a cut-off tag's evidence changed** is checked by reading its links again and comparing them with the ones the cut-off expansion used. No change counter is kept. A new day changes every weight, so a tag cut off before midnight starts over after it.
- **The daily marking** runs in the first pass of each UTC day, the node's first pass after it starts included.

## Amendment (2026-12-01): growth and checking

Choice 6's exploration found that the growing rule in §3.3 never found an evenly knit group of 8 or more. From a seed pair, everyone else had 2 of their 7 or more links in the group, under the third of their weight it asked for, so nobody joined and the pair was dropped. The more evenly connected a community, the harder it was to find, the opposite of the intent. Counting links instead of weight fails the same way, and starting from a triangle only moves the failure to 12. The maintainer had it fixed before the measured run, on the principle that **people shouldn't become harder to discover for having more healthy relationships**.

The fix separates growing from checking (§3.3 steps 2 and 2a). Growing asks a newcomer only for links to two members and for making the group more closed on itself (the fitness of local community detection, as in Lancichinetti, Fortunato and Kertész, 2009). Checking asks each member of the grown group for a third of their weight. The graph is sorted on the way in, so the order evidence arrives in changes nothing, and each person keeps 200 links, so a full group where everyone reshares everyone keeps all its links. No other number changed.

Explored on these graphs, now tests in `groups.rs` (a group "found" is suggested with exactly its people):

| Graph | Before | Now |
| --- | --- | --- |
| 10, 50 or 200 people all resharing each other | Nothing | One group each |
| 50 people each resharing 6 others of them; 200 each resharing 8 | Fragments of 3; nothing | One group each |
| One author with 50 resharers who don't reshare each other | No group | No group |
| Two groups of 10 with Dana fully in both | Nothing | Two groups, Dana in both |
| Two groups of 10, a few one-day links between them, or each prospector resharing an investor as often as each other | Nothing | Two groups |
| A chain of four groups of 8, each sharing 2 people with the next | Nothing | Four groups |
| A group of 4 beside one of 50, a few links between | The 4 only | Both |
| Two groups of 12 sharing 3, among 1,000 people resharing at random | Nothing | The two groups, nobody from the noise |
| The overlapping and linked groups, their evidence shuffled | Nothing to compare | The same groups |

The earlier graphs (Dana bridging two groups of 8 through three people each, thin evidence, a prolific person) give what they gave. A tag of 1,000 noisy people with 30 reshares each takes 65 ms on x86. The approach is frozen for 3.4, and §3.4's cases include the even groups of 10 and 50.

## Amendment (2026-12-01): kept evidence

Planning 3.4 found that a node holds only the latest 5 reshares of each person found through a directory, so stranger groups rarely seed. The maintainer set the direction: keep evidence, not volume; keep it apart from ordinary found content; share the store fairly, with per-identity and overall limits explored on home-node hardware; and test the directory path in 3.4. A second pass the same day added: a hard byte limit next to the act limit, measured in SQLite; evidence that survives its ordinary copies' eviction and an unfollow (so one store holds all evidence); no replay of what was deleted, revoked or withdrawn, through the existing protections; and floods of identities or tags measured and written down, not defended against. §3.2a has the rules, the 3.4 table the added cases, and choice 6 the limits. It's built as part 3.2b, before the run.

## Amendment (2026-12-02): dropping by relationship

3.4's measured run filled the store as planned and found none of the 250 friend groups at a full store (the [report](../testing/p12-discovery.md#part-3-cost-a-full-store-and-floods)). Within a tag, the drop order took from the resharer with the most acts, and those were the group's own members, who reshare each other most. Each friend group kept about one act per resharer, and no pair kept three days. The maintainer read it as fair storage mistaken for fair discovery. The aim isn't an equal number of records per identity, but for every legitimate emerging community to have a chance to be discovered. Direction:

- keep the limits, the split between tags and the per-identity cap: it's an allocation problem, not a capacity problem
- drop by relationship within a tag
- reserve room for new relationships
- explore the order before fixing it

The order was explored in memory over part 3's world (`groups::drop_order`; [Exploring the drop order](../testing/p12-discovery.md#exploring-the-drop-order-2026-12-02)). The world: 248 friend groups of 20, `@-opal`'s 4 and 50, a new group from day 20, one that stops on day 10, a prolific resharer, a burst and three floods. The old order found 1 friend group on day 30. Keeping everything found all 248 but at 17% precision, each swollen to its whole region. Dropping whole pairs, oldest first or spread evenly, lost `@-opal`'s 50. The order in §3.2a found 248 at 95% precision, `@-opal`'s 4 exactly and 47 of its 50, and the new group on its third day, and let the stopped group expire. Seeds 7 and 1234 agree. With no reserve the new group never emerged. A 50% reserve filled with outsiders and precision fell to 62%.

Carried into the build (maintainer, 2026-12-02):

- **The mark isn't evidence.** It never stands in for three days of acts when a pair seeds a group.
- **Its lifecycle:** recorded when a pair reaches three days within the window, removed with its last act through expiry, deletion, withdrawal or any other removal.
- **It's counted:** marks and their index count against the byte budget. The batched cleanup and short lock times stay.
- **Model parity:** the database's trim gives the same acts and marks as the in-memory model, under act pressure and under byte pressure (`db::evidence::parity`, after every trim of 40 days with deletes, a withdrawal and a resharer over the cap).
- **Detected, kept and shown are reported apart.** At most 200 suggested groups are kept and 50 shown by a request, so a world of 250 groups can't be shown whole.

The measured run's parts 1 and 3 were run again on the build; the results are in the report. Three of part 3's misses were the harness's, and were measured again (each trim checked as it's made, the burst replayed on two copies, the network after startup), with no change to the order: all met but one cut kept one act over its target during a flood. `@-opal`'s 50 is still missed, at 37 of 50: a listing carries 5 reshares a day, and its members each make 10 (`groups::drop_order::explore_arrival`). On the Pixel 3 XL a pass with every tag due takes 0.37–0.40 s of CPU and a trim holds a reader up at most 0.43 s. The maintainer accepted 3.4 on 2026-12-02 with these exceptions: `@-opal`'s 50 as a known limitation, the tag-flood difference to investigate, and the one cut over target left unresolved (the report's "Acceptance").

## Consequences

- One new table follows posts the way search does, three keep candidates and answers, and one marks tags due. Nothing is sent over the network, and no protocol changes.
- The Universe, search, feeds and reply distribution don't change. The Universe's tree still puts each person in one group; emerging groups are a separate structure.
- Kept evidence (§3.2a) adds a store bounded by its own budgets, in acts and bytes, which no feed or list reads. §3.2's evidence is read from it alone. Within a tag it keeps relationships before isolated acts. Fair sharing isn't a defence against coordinated floods of keys or tags; the run measures how discovery degrades under them. A node finds strangers' groups from the day it finds them, not before.
- A suggestion is only ever as good as what this node holds. Two nodes can disagree, and neither is wrong. The app says so.
- Fabricated groups are possible with backdated keys, at low cost and low harm (choice 2). Stage 9's founding is where evidence has to hold up.
