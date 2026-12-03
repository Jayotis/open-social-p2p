# P12 3.4: emerging groups, measured

**Status:** run on 2026-12-02 (harness `osp-groups`, commits 74a69cf and 0eb4d86). The marks were accepted before the run and aren't changed. **Part 3 found that the kept evidence's drop order within a tag throws away the recurring relationships discovery needs** ([Results](#results)). The maintainer had the drop order redesigned around relationships, explored, written into ADR 0046, and this run repeated ([Decision](#decision-2026-12-02)).

This is the measured run of [ADR 0046](../decisions/0046-community-tags-and-emerging-groups.md) §3.4, stage 3 of the [P12 build plan](../42-p12-build-plan.md). It asks what [Doc 21](../21-p12-1-discovery-and-organic-formation.md) F asks before a measured gate: the dataset, seed, time model, expected groups, normal and hostile cases, and numeric limits. The approach and its numbers were frozen in 3.3 and its amendment, and they aren't tuned here. If a case misses its mark, the miss is reported as it is, and any change to the approach comes with a new gate.

## Words used here

- **Act:** one person resharing another's tagged post on one day. §3.2 counts at most one act per resharer, author, tag and UTC day.
- **Observer:** a real node, Kim's for example, that reads directories and finds groups among the people they list. The people themselves are mostly made up (below). An observer only sees what its directories show it.
- **Pass:** the node's background run that turns kept acts into candidate groups (§3.3). In this run it's every 200 ms of real time (`SimSettings::groups_every`), while the test clock moves by days.
- **Suggested:** a group the node would show on Discover, as `ClientRequest::EmergingGroups` returns it.
- **Matches:** a suggested group matches an expected group when they share at least two-thirds of their people (Jaccard, as the node uses it to merge). **Exactly** means the same people.
- **False suggestion:** a suggested group that shares less than half its people with every group the observer was expected to find.

## How it runs

A new harness, `osp-groups` in `osp-sim`, built like `osp-crowd`. The people in it aren't nodes. The harness makes each one an identity and signs their profiles, posts and reshares itself. Made-up directories list them on the simulated network, and real observer nodes read those directories under machine names, as they'd read a real directory over Tor. Every listing goes through the node's own checks, and nothing is written to an observer's database from outside.

**The time model.** There's one test clock for the whole process (ADR 0045). The harness moves it one day at a time. Each simulated day:

1. The made-up people post and reshare, with signed dates spread over the day.
2. Each directory lists them as a real one would: a person's 5 newest posts and 5 newest reshares. Someone resharing more than 5 times a day is listed again after each 5, so their listing moves on several times that day.
3. The harness waits until every observer has read every directory to the end. It knows because each reader asks for pages past the directory's last entry.
4. It waits for a pass on every observer, then asks each for its groups (`EmergingGroups`, and the dismissed list) and records them.

**Real nodes for the follow path.** A reader learns of a stranger's `Delete` only through a follow, not from a listing. So the cases about deletes, unfollowing and outdated copies use real nodes: Jimmy, Alice, Dan and Eve, who post and reshare through their own nodes, and Kim, who follows them. A real directory node lists them too.

**The seed** is 46 (the ADR's number) for every random choice: keys, who reshares whom, and when in the day.

## Part 1: the case world

### Who's in it

Each line is one made-up group, under its own tag unless it says otherwise. "Active" days are the simulated days 0 to 59 on which its people post and reshare. Each active person posts one tagged post a day.

| Group | People | Active | How they reshare | Expected |
| --- | --- | --- | --- | --- |
| Prospectors, `@-gold` | 8, and Dana | 0–59 | each reshares 3 of the others' posts a day, chosen at random | One group, exactly these 9 |
| Investors, `@-gold` | 8, and Dana | 0–59 | the same; Dana reshares 3 from each group a day | One group, exactly these 9 |
| Ten, `@-tin` | 10 | 0–59 | everyone reshares everyone, every day (9 a day, so listings move twice a day) | One group, exactly these 10 |
| Fifty, `@-copper` | 50 | 0–14, then 49–59 | each reshares 10 of the others a day, at random | One group, exactly these 50 |
| Three strangers, `@-amber` | 3 | 0–59 | each reshares both others, every day | One group, exactly these 3 |
| Weeks-old, `@-jade` | 6 | 0–59 | each reshares 3 others a day | One group, exactly these 6 |
| Two days, `@-silver` | 5 | 4 and 5 only | everyone reshares everyone | Nothing suggested |
| Star, `@-quartz` | Ada and 50 resharers | 0–59 | each resharer reshares Ada's newest post on 3 random days a week; none reshare each other | No group with more than Ada and one resharer |
| Burst, `@-gold` | 30 new keys | day 20 only | everyone reshares everyone that day | Nothing suggested, and the prospectors and investors stay exactly as they were |
| Listed together, `@-gold` | 40 | 0–59 | post `@-gold` daily, never reshare | Nothing suggested |
| Prolific, `@-mica` | 2 resharers, 300 authors | 0–59 | each resharer reshares 300 `@-mica` posts a day; the authors don't reshare | No group; each resharer holds at most 1,000 kept acts (the per-identity cap) at every check |

Everyone else in the world is 400 people with the `osp-crowd` shape and no tags, so the directories aren't only the cases.

### Observers and directories

Three made-up directories:

- **Wide** lists everyone.
- **North** lists the prospectors, Dana, and every group but the investors.
- **South** lists the investors, Dana, and every group but the prospectors.

A North reader holds Dana's acts with investors, but none of the investors' own, so the investors are only a star around Dana there.

**Observers:** 12 that start on day 0: 4 read Wide, 4 North and 4 South. A 13th, **Late**, reads Wide from day 15.

| Observer | Expected groups |
| --- | --- |
| Wide readers | Prospectors and investors (Dana in both), ten, fifty, three strangers, weeks-old |
| North readers | Prospectors (with Dana), ten, fifty, three strangers, weeks-old. No investor group. |
| South readers | Investors (with Dana), ten, fifty, three strangers, weeks-old. No prospector group. |
| Late | As Wide, found from the acts it keeps from day 15 |

### Answers and churn

On day 10, each Wide reader answers Interested to ten, Later to three strangers, and No to fifty. On day 12, one of each kind of reader restarts (a quarter of the 12), and one Wide reader stops for good (the nearest to a tenth). The restarted nodes run on to day 59.

Fifty goes quiet on day 15. Its acts pass the 30-day window by day 45, and its group is removed. It's active again from day 49, so a new group of the same people forms then.

### Marks

| Case | Mark |
| --- | --- |
| Expected groups | On day 59, every observer suggests every expected group it was given that's active then, and no false suggestion. Prospectors, investors, ten, fifty, three strangers and weeks-old match **exactly**. On Wide readers and Late, Dana is in both `@-gold` groups. |
| Partial views | North readers never suggest an investor group, and South readers never suggest a prospector group, on any day. |
| Time to suggestion | An expected group active from day 0 is first suggested on day 3 at the latest (its third day of acts is day 2). |
| No suggestion | Two days, star, burst, listed together and prolific are never suggested on any observer, on any day. No suggested group has Ada and more than one of her resharers. |
| Burst doesn't disturb | On days 20 and 21, the prospectors and investors keep exactly their people on every observer that suggests them. |
| Listings move on | Ten is suggested exactly, although its people's listings move twice a day. |
| Weeks-old found late | Late suggests weeks-old by day 18, with exactly its 6 people. |
| Prolific within their share | Each prolific resharer has at most 1,000 kept acts on every observer, at every daily check. |
| Handles and answers | From its first suggestion to day 59, each expected group keeps one handle on each observer, the restarted ones included. Ten stays Interested after the restart. Three strangers comes back after Later's 7 days, with its handle. |
| No outlives its group | Fifty, answered No, isn't suggested again on any observer that answered it, from day 10 to day 59. That includes its new group from day 49, under a new handle. |
| Window | On day 46, no observer keeps an act of fifty's from before day 16, and fifty has no group until it's active again. |
| The stopped node | The 11 observers still running meet every mark above. |

Doc 21 F asks for precision and recall too. Each day, for each observer, the run records recall (the share of its expected groups suggested and matching) and precision (the share of its suggestions that match an expected group). The marks above already ask for full recall and no false suggestions on day 59. The daily figures are reported and not marked, because a group isn't due until its third day.

**For comparison** (§3.3, not marked), each Wide reader's `@-gold` acts on days 30 and 59 also go through `cluster.rs`'s Louvain. The report shows where it puts Dana, since it can't put anyone in two groups.

## Part 2: Kim, her friends and kept evidence

Real nodes on simnet: Jimmy, Alice, Dan and Eve post `@-pyrite` daily and reshare each other's (3 a day each, at random). Kim follows all four. A real directory node lists all four. Kim also reads a small made-up directory listing Fay, Gus and Hal, made-up people who reshare `@-pyrite` posts, each other's and the four's, daily. On day 3, the harness reads the directory's page and keeps it unchanged. A made-up directory serves that kept page for the rest of the run, so Kim also reads an outdated listing. Each step below happens on its day, and the check comes after Kim's next pass.

| Day | Step | Mark |
| --- | --- | --- |
| 4 | Kim suggests the group | Exactly the seven |
| 5 | Jimmy deletes a reshare he made on day 2. The outdated page still lists it. | Its act is gone, and isn't recorded again on any later day, though the outdated page keeps listing it |
| 6 | Alice deletes one of her day-1 posts | Every act resting on it is gone |
| 7 | The hide list, applied by hand with the test list key as `hide_list.rs` does, names one of Eve's reshares | Its act is gone |
| 8 | Kim restarts | Her kept acts, counted per tag, are the same before and after. The group keeps its handle |
| 9 | Kim unfollows Jimmy. A small storage limit then makes her node evict his posts and reshares | Jimmy's acts on days 0–8 still count: he stays in the group, and his acts' copies have moved into the store |
| 10 | Kim blocks Dan | All of Dan's acts are gone, and the group no longer has him |
| 11 | Fay withdraws: her newest listed profile says she may not be listed | Her acts are gone, and aren't recorded again from any listing that predates it. The group no longer has her |
| 12 | — | Kept evidence never appears: none of the IDs only the store holds come back from Kim's feed, search, Universe or any profile, and asking Kim's node for them over the social and media requests gets "not found" |

## Part 3: cost, a full store, and floods

One observer reads one made-up directory of 5,000 people for 30 days. It's `osp-crowd`'s world (friend groups of 20, regions of 10 groups) given tags:

- Each friend group has a tag of its own.
- Each region has a tag that a fifth of its people's posts carry as well.
- Three common tags (`@-music`, `@-coffee`, `@-rain`) are used by anyone, on a tenth of posts, so they're noise.
- Each person posts one tagged post a day and reshares 3 posts a day: mostly in their group, some in their region, a few anywhere, as `osp-crowd` chooses.

That's about 450,000 acts in 30 days, more than the store's 100,000. So the store fills early in the month, and the trim runs on it from then on. Two more groups are added under `@-opal`: a small one of 4 and a large one of 50, both resharing among themselves daily.

**Marks:**

| Case | Mark |
| --- | --- |
| A pass with every tag due | Every tag marked due and evaluated to the end, with no time limit, takes at most **2 s of CPU on the Pixel 3 XL**, with the database from day 30 copied to it. The same is measured on x86_64 and reported. |
| The queue | Run as the node runs it (2 s passes, 10 minutes apart on the test clock), from every tag due: the passes it takes to clear them, the largest backlog of due tags and the longest a tag waited are reported. Mark: every tag is evaluated within the first hour. |
| Response times | 50 Universe requests (the top) and 50 feed requests (50 items), once with passes off and once with a pass every second: the 95th percentile with passes on is within 10% or 20 ms of the one without, whichever is larger. |
| No network from discovery | With directory reading and sync stopped, simnet's byte counts over 60 s with a pass every second equal those over 60 s with passes off. |
| Memory | Peak memory of the Pixel run, the `VmHWM` of its process, minus that of the same run with the pass skipped: reported, mark at most 64 MiB. |
| Disk | The size of the store and of the tag and group tables (`dbstat`) on day 30: reported, mark that the store counts at most 256 MiB. |
| Small beside large, store full | `@-opal`'s 4 and 50 are both suggested on day 30, each exactly. |
| A burst of new keys, store full | On day 25, 300 new keys reshare each other under one region's tag. The kept acts of every other tag on day 26 are the same as in a second run from a copy of the day-25 database without the burst. |
| Budget exhausted | At every daily check, the store is within 100,000 acts and 256 MiB as counted. Each drop follows the fair order of §3.2a, checked against the store before and after each trim. |

**Floods, reported and not marked** (§3.2a "What fairness doesn't do"). After day 30, two runs from a copy of the full store:

- 5,000 new identities reshare each other under one region's tag for 3 days.
- 5,000 new tags, each with 3 new identities resharing each other, for 3 days.

For each, the report gives which real groups stop being suggested and when, how many kept acts each real tag loses, and the pass's CPU. Those findings are written into §3.2a's limits.

**On the Pixel.** Like `db::evidence::explore`, the pass-cost measure is an ignored test, `groups::cost`. It opens the database it's given (`OSP_GROUPS_DB`), marks every tag due, runs one pass with no time limit, and prints its CPU time and `VmHWM`. It's cross-built as the runbook's phone probe describes and run with `adb`. (Built as `groups::probe::tests::every_tag_due`.) The Pixel 3 XL stands in for the SBC until the ODROID M1S arrives, and is labelled that way in the results.

## What's reported

- The marks above, each met or missed, with its number.
- Per observer and day: the groups suggested, recall and precision, and handles kept or changed.
- The Louvain comparison for `@-gold`.
- Part 3's costs, and the floods.
- The harness command and the commit it ran on, so the run can be repeated.

## Results

The harness is `osp-groups` in `osp-sim` (`osp-groups follow|cases|cost --dir <empty directory>`, seed 46). It ran on 74a69cf. Part 1 ran again on 0eb4d86 after two harness bugs (below).

### Part 2: Kim, her friends and kept evidence

Every mark met. 13 days in 17 s.

| Day | Result |
| --- | --- |
| 4 | The group of seven suggested exactly. The four on their own and Fay, Gus and Hal on their own were suggested as well, beside it |
| 5 | Jimmy's deleted reshare: no act left, and none on any later day, though the outdated page listed it to the end |
| 6 | No act left on Alice's deleted post |
| 7 | No act left on Eve's hidden reshare |
| 8 | Kept acts per tag the same after Kim's restart, the handle kept |
| 9–12 | All 38 of Jimmy's acts up to day 8 still kept on day 12, leaving out those with Dan or Fay, whom days 10 and 11 remove. Jimmy stayed in the group |
| 10 | None of Dan's acts left, and he's out of the group |
| 11 | None of Fay's acts left, and she's out of the group, through day 12 |
| 12 | 40 IDs held only as kept copies: none in the feed, search, the Universe or a profile, and none given to a stranger's `GetObjects` |

**The plan's day 9 was wrong in one part.** A node never evicts the posts it holds; only media is evicted. Posts leave `objects` through a delete, a block, a revoked key or a found listing moving on. So after the unfollow, Jimmy's posts stay ordinary objects, and no copy moves in. Copies moving in is exercised by strangers whose listings move on: 40 in part 2, and 126,000 in part 3.

### Part 3: cost, a full store, and floods

30 days and 3 of floods, 25,300 people made, 58 minutes. The store reached 100,000 acts on day 5 and stayed there, at 158–241 MiB counted.

| Mark | Result |
| --- | --- |
| A pass with every tag due | **Met.** 277 tags: 0.13 s of CPU on the Pixel 3 XL (the SBC's stand-in), three times over; 0.145 s on x86_64 |
| The queue | **Met.** One pass took every due tag |
| Response times | **Met.** 95th percentile with passes off, then busy: Universe 571 ms, then 628 ms; feed 0.1 ms, then 0.8 ms. With every tag due at each start, passes were busy for 6.5–6.8 s |
| No network from discovery | **Missed as written.** 18,956 bytes in 60 s with passes off, 18,925 with them on. Both windows carry the same 19 KB, so passes add nothing measurable, but the counting began as the node started, so the windows include its startup. To be measured again once startup has settled |
| Memory | **Met.** The Pixel's peak rose from 7 to 8 MiB |
| Disk | **Met.** 212 MiB counted on day 29. `tag_act_copies` 103 MiB, `tag_acts` 71 MiB, `post_tags` 10 MiB, `tag_act_counts` 5.5 MiB |
| Small beside large, store full | **Missed.** The 4 were suggested, the 50 weren't |
| A burst of new keys, store full | **Met.** Every other tag kept exactly the same acts. The burst's tag held 361 with the burst and 361 without |
| Budget exhausted | **Met.** Never over 100,000 acts or 256 MiB, and every drop was from the largest tag's largest resharer |

**What the full store did to discovery.** On day 30 the only suggested group in the 5,000-person world was `@-opal`'s 4. None of the 250 friend groups was suggested, nor `@-opal`'s 50. The 277 tags shared the store evenly, about 360 acts each. Within a tag, the drop order took from the resharer with the most acts, and those are the group's own members, who reshare each other far more than outsiders do. So `band10`, a friend group of 20, kept 358 acts from 259 resharers, about one each, and no pair had acts on 3 days. `@-opal` kept only its last 3 days. The store was fair to identities and useless to discovery: it penalised recurring relationships and kept isolated acts.

**Floods (reported).** 5,000 new identities under one region's tag: that tag stayed at its share of about 360 acts, no suggested group was lost, and 131 other tags lost at most 10 acts each. 5,000 new tags of 3 identities each: about 50,000 flood acts after 3 days, every real tag lost about half its acts (184 of ~360), and `@-opal`'s 4 stopped being suggested on the first day.

### Part 1: the case world

The first run, on 74a69cf, missed four marks through two harness bugs, not the node. Its report is kept with the run.

- The 30 burst keys went on acting every day after day 20, which made them a group active for weeks. The plan has them on day 20 only. That gave the false `@-gold` group of 30, the "No suggestion" miss, and precision falling to 84% from day 30.
- The answers are given after day 10's record, so the checks should start at day 11, and Later's 7 days end in day 18's record, not day 17's.

The rerun on 0eb4d86 met every mark, in 15 minutes:

| Mark | Result |
| --- | --- |
| Expected groups | **Met.** All 12 observers running on day 59 suggested exactly their expected groups, with no false suggestion; Dana in both `@-gold` groups on Wide readers and Late |
| Partial views | **Met.** Never |
| Time to suggestion | **Met.** Every group first suggested on day 2, its third day of acts |
| No suggestion | **Met.** Two days, star, burst, listed together and prolific never suggested |
| Burst doesn't disturb | **Met.** Prospectors and investors exact on days 20 and 21 |
| Listings move on | **Met.** Ten exact everywhere |
| Weeks-old found late | **Met.** Late suggested it on day 15, its first day reading: a listing's 5 newest reshares already spanned 3 days |
| Prolific within their share | **Met.** At most 435 kept acts |
| Handles and answers | **Met.** One handle per group per observer, restarts included; Interested kept; Later's group back on day 18 with its handle |
| No outlives its group | **Met.** On the 3 answering observers still running, fifty's new group from day 49 was kept under a new handle and never shown |
| Window | **Met.** No acts of fifty's and no group of its on days 46–48 |
| The stopped node | **Met.** 12 ran to the end: Wide 3 stopped, Wide 2, North 0 and South 0 restarted |

Precision was 100% on every day sampled, and recall 100% except 98% on days 20 and 30. That's Late and fifty: Late started on day 15, after fifty had gone quiet, so it never had fifty to find, but the daily tally counted it.

**Louvain** on a Wide reader's `@-gold` links put Dana with the investors (9) and the prospectors on their own (8). The seed expansion kept her in both, which Louvain can't.

## Decision (2026-12-02)

The maintainer read part 3 as fair storage allocation mistaken for fair discovery. The aim isn't an equal number of records per identity, but for every legitimate emerging community to have a chance to be discovered. Direction:

- **Keep the limits** (100,000 acts, 256 MiB), the fair split between tags, and the per-identity cap. Don't raise the budget: this is an allocation problem, not a capacity problem. 360 acts could hold 120 relationships of 3 days each.
- **Within a tag, drop by relationship, not by resharer.** The unit is a pair under a tag, at a stage: one day (possible), two (developing), three (an established link), more (maintenance). Under pressure, don't break a three-day relationship to keep isolated acts, and don't keep 30 days of one pair at the cost of the first three days of several others.
- **Reserve room for new relationships** within each tag, so established groups can't take the whole store and new ones can still reach three days. Neither share is only for groups already found.
- **Explore the policy before fixing its numbers** in ADR 0046, then repeat the measured run. These results stay in the report as the reason for the amendment.

Acceptance for the revised policy, set before it's run:

| Case | Expected |
| --- | --- |
| 250 friend groups in a full store | Recall against the known groups, measured |
| A small group beside a large one | Both discovered |
| Established groups holding the store | New groups can still emerge |
| Many isolated acts | Can't displace all recurring evidence |
| One prolific pair | Can't take the tag |
| Floods of identities and tags | Degradation measured |
| Inactive relationships | Expire |
| Churn at a full store | No unacceptable lock delays |
| Network | Measured again after startup has settled |

## Exploring the drop order (2026-12-02)

Before amending ADR 0046, the drop order was explored as plain code: `groups::drop_order`, an ignored test (`cargo test -p osp-node --lib --release groups::drop_order -- --ignored --nocapture`, `OSP_SEED`, 5 s). It rebuilds part 3's world in memory as acts:

- 248 friend groups of 20, each under its own tag (the last group has 6)
- regions and the three noise tags
- `@-opal`'s 4 and 50

It adds four cases:

- a new group of 5 under `@-opal` from day 20
- a group of 8 under `@-opal` that stops on day 10
- someone resharing every post of band 2's, every day
- the burst of 300 keys under band 0's tag on day 25

Each day the store is kept to 100,000 acts as the node keeps it: the window, the cap per identity, the fair split between tags. Only the order within a tag changes. Every tag's groups are then found by `groups::find`, as the pass finds them. A friend group counts as found when one suggested group holds at least two thirds of it.

**The model reproduces the measured run.** Under today's order, the resharer with the most acts first, 1 friend group of 248 is found on day 30. `@-opal`'s 4 is suggested and its 50 isn't, as on the nodes.

**Keeping everything isn't the ceiling.** With no budget, every friend group is found, but at 17% precision on day 30. Each found group is about 120 people, its whole region: anyone who reshared two members' posts once joins, since all of their weight under that tag goes to the group. Dropping isolated acts first is what keeps groups exact.

**The orders compared.** In every relationship order, a pair's core is one act on each of its latest 3 days, with an act in each direction if it has one. Everything else is surplus and goes first, oldest first. Established pairs (3 days) and new ones (1 or 2) then share the tag's room. New pairs are guaranteed the reserve; one-day pairs go first, then the oldest. A pair that has had 3 days stays established while it keeps any act. Established pairs with no act in a week go first, oldest first. The rules differ in what goes next:

| Rule | What goes next |
| --- | --- |
| Oldest | The pair whose last act is oldest, whole |
| Balance | The pair whose two people both keep the most pairs, whole, so everyone keeps a few |
| Shed | The person keeping the most pairs gives one up, whole, to their partner ranked highest in a fixed random order. A dense core remains |
| Depth | A pair has a link (its newest day) and depth (its two older days). Only seeds need 3 days; a member needs only links. In classes: depth where both people keep another seed, then links where both keep another link, then someone's last seed, then someone's last link. Shed within each class |

Day 30, seed 46, a 25% reserve unless named:

| Order | Friend groups found | Precision | `@-opal` 4 | `@-opal` 50 | New 5 (from day 20) | Stopped 8 (day 10) |
| --- | --- | --- | --- | --- | --- | --- |
| Unlimited | 248 | 17% | exact | exact | exact | kept, 171 acts |
| Today's | 1 | 9% | exact | no | exact | kept, 48 acts |
| Oldest | 248 | 96% | no | no | exact | gone, 15 acts |
| Balance | 248 | 96% | exact | no | exact | gone, 15 acts |
| Shed | 248 | 95% | exact | no | exact | gone, 12 acts |
| **Depth** | **248** | **95%** | **exact** | **47 of 50** | **exact, day 23** | **gone, 2 acts** |
| Depth, no reserve | 248 | 100% | exact | 43 of 50 | never | gone |
| Depth, 50% reserve | 248 | 62% | exact | 40 of 50 | exact | gone, 10 acts |

Seeds 7 and 1234 give the same: depth finds all 248 friend groups, and 48 and 46 of the 50. With no reserve, the new group of 5 never emerges. With 50%, the reserve fills with outsiders' one-day pairs and precision falls.

Floods, 3 days from the day-30 store, depth with a 25% reserve:

| Flood | Friend groups found | A core of each found | `@-opal` 4 and 50 |
| --- | --- | --- | --- |
| 5,000 keys under region 0's tag | 248 | 247 | exact, 46 of 50 |
| 5,000 keys under band 1's tag | 248, band 1 exact | 247 | exact, 46 of 50 |
| 5,000 tags of 3 | 137 | 246 | both lost |

In each flood within one tag, the fair split keeps every other tag whole (0 acts lost), and the tag's one-day pairs take the flood. The 5,000 tags of 3 halve every tag's share, and further in this model than on the nodes: 79 acts per real tag, against 184 measured, since here every flood act is seen at once. A core of each group stays: at least 3 of its people suggested as a group, two thirds of it theirs. Today's order finds none.

**Against the acceptance table:**

| Case | In this model |
| --- | --- |
| 250 friend groups in a full store | 248 of 248, 95% precision |
| A small group beside a large one | `@-opal`'s 4 exact, its 50 at 47 of 50 |
| Established groups holding the store | A new group of 5 under `@-opal` suggested on its third day |
| Many isolated acts | The burst left band 0 found. Floods under one tag left every group found |
| One prolific pair | A pair keeps at most 4 acts. Someone resharing all 20 of band 2's posts daily keeps 40 of its 362 acts, and band 2 is found |
| Floods | Above |
| Inactive relationships | The group that stopped on day 10 keeps 2 acts by day 20 and isn't suggested |
| Churn at a full store | Not in this model: measured when built |
| Network | Not in this model: measured when built |

**For the amendment:** depth with a 25% reserve and a week to go stale. It needs one thing the store doesn't have: a mark on each pair that has reached 3 days, kept while the pair has any act. The mark only orders drops; links and groups come from acts alone, so a delete, block or withdrawal still removes what it removes.

## Rerun on the relationship order (2026-12-02)

Parts 1 and 3 ran again on 7df2926, the build of the amended order (ADR 0046 §3.2a). A power failure stopped the first try on day 27 of part 3; it was started again from the beginning.

### Part 1: the case world

Every mark met again, in 16 minutes. Precision 100% on every day sampled, and recall 100% except 98% on days 20 and 30, for the same reason as before (Late never had fifty to find). Every group first suggested on day 2. Late found the weeks-old group on day 15.

### Part 3, as the harness first measured it

30 days and 3 of floods, 57 minutes. The store reached 100,000 acts on day 5 and stayed there, at 159–241 MiB counted.

| Mark | Result |
| --- | --- |
| A pass with every tag due | **Met.** 277 tags: 0.315 s of CPU on x86_64 (the Pixel below) |
| The queue | **Met.** One pass took every due tag |
| Response times | **Met.** Universe 627 ms, then 600 ms; feed 0.1 ms, then 0.8 ms |
| No network from discovery | **Missed as written.** 19,014 bytes in 60 s with passes off, 18,988 with them on. The window still began as the node started |
| Disk | **Met.** 202 MiB counted on day 29. `tag_act_copies` 91 MiB, `tag_acts` 72 MiB, `post_tags` 10 MiB, `tag_pairs_marked` 3.3 MiB |
| Small beside large, store full | **Missed.** The 4 exact; the 50 as a group of 36 of them |
| A burst of new keys, store full | **Missed as written.** Every other tag held the same number of acts with and without the burst (361 each), but not the same acts |
| Budget exhausted: within the budgets | **Met.** At most 100,000 acts and 241 MiB counted |
| Budget exhausted: the drop order | **Missed as written.** From day 6, between two days' snapshots, a tag showed a pair held below 3 days while 1 to 9 of its pairs kept a fourth |

**Detected, kept and shown, day 29:**

| | Friend groups (of 248) | Precision | `@-opal`'s 4 | Its 50 |
| --- | --- | --- | --- | --- |
| Detected by the finder from the store | 248 | 95% | exact | 36 of 50, in a group of 36 |
| Kept by the node (at most 200 suggested) | 169 | 95% | exact | the same |
| Shown by `EmergingGroups` (at most 50) | 44 | 94% | exact | the same |

The old order found 1 friend group; this one detects all 248, as the exploration did.

**Floods (reported).** 5,000 new identities under one region's tag: no real tag lost a kept act. 5,000 new tags of 3: every real tag lost 181 acts, about half its share, and by day 32 none of day 29's 200 suggested groups was suggested exactly. Whether a core of each stayed, as in the exploration, wasn't measured.

### Why the harness was corrected (maintainer, 2026-12-02)

Three of the misses were the measurement's, not the node's, and the fourth needed explaining before anything changed. No change to the order until the results are understood.

- **The burst.** Kim and the twin were two nodes reading from day 0, each at its own pace. The new order depends on when a trim runs, so the two kept different acts in equal numbers. Equal counts don't show that useful evidence was protected. Corrected: two copies of Kim's store from the end of day 24 are fed the same listings in the same order, with passes at the same points; one also gets the burst's. Their other tags' acts and detected groups are compared on day 26.
- **The drop order.** Daily snapshots can't tell whether a rule was broken: an act that arrived after a trim looks like one the trim kept. Corrected: each cut of each trim is checked against the tag as the trim read it and as it was right after, on every node and replay. The check is written from the rules, apart from the node's code (`check_cut` in `osp-groups`, with its own tests): each cut keeps its target, surplus goes before any pair loses one of its newest 3 days, new pairs go one-day first and keep the reserve, the established use only what new pairs leave, and stale pairs go before active ones. The order within step 5's classes stays with `db::evidence::parity`.
- **The network.** Counted again over the minute after the node's start, every tag due at its start when passes are on.
- **`@-opal`'s 50.** Investigated first, below. The mark stays: both groups exact.

The floods now also count the friend groups that keep a core: a suggested group of at least 3 of their people, two thirds of it theirs.

### `@-opal`'s 50: the model and the nodes

`groups::drop_order::explore_arrival` runs the node's order, unchanged, with acts reaching the store more and more as `osp-groups` brings them to a node. Day 30, seed 46:

| Arrival | `@-opal`'s 50 |
| --- | --- |
| As explored (with the exploration's extra cases under `@-opal`) | 48 of 50 |
| The harness's world, whole days at once | exact |
| A listing carries 5 reshares a day | 35 of 50 |
| Trimmed 10 times while a day arrives | 49 of 50 |
| Trimmed 100 times while a day arrives | 48 of 50 |
| 5 a day, trimmed 100 times | 39 of 50 |

Seeds 7 and 1234: at 5 a day the 50 aren't found at all (fewer than two thirds in one group), and 39 and 40 of 50 with 100 trims a day. All 248 friend groups are found in every row.

**What explains it is the listing, not when trims run.** Each of the 50 reshares 10 others a day. A directory's listing carries a person's 5 newest reshares, and the node reads it once a round, after that day's reshares, so it holds at most 5 of each person's 10. The exploration fed all 10. At 5 a day, the 50's 250 acts a day spread over 1,225 possible pairs, so few pairs come back on three days within the tag's 361 acts; trims during arrival make little difference. Real directories carry 5 too, so this is what a node would see of a group of 50 whose members each reshare 10 a day. The mark isn't changed and stays missed.

### On the Pixel 3 XL (the SBC's stand-in)

The relationship order, measured by hand with the cross-built ignored tests (runbook, "Phone probe"):

| Measure | Old order (2026-12-01) | Relationship order |
| --- | --- | --- |
| A pass with every tag due, the run's day-30 store (277 tags) | 0.13 s of CPU | 0.37–0.40 s of CPU, three times over; mark 2 s |
| Peak memory, before and after the pass | 7 → 8 MiB | 7–8 → 8 MiB |
| Trim, nothing to drop | under 1 ms | 1.1–1.2 ms |
| Trim, 100 acts over | 80 ms | 297 ms, a reader waited at most 76 ms; one tag of 100,000 acts: 475 ms, at most 120 ms |
| Trim, a tenth over (10,000 acts) | 15–20 s in 100 batches, others wait at most 0.36 s, 8 MiB WAL | 11–17 s in 95–120 batches, others wait at most 0.40 s (one tag: 0.43 s), 7 MiB WAL |
| A flooder of 5,000 to the cap | — | 1.5–3.5 s, others wait at most 0.17 s |

The pass costs about three times what it did, because the store now holds the relationships groups grow from; it's a fifth of the mark. A trim now reads the tag it cuts and chooses with no lock held, so a small trim takes longer, but what holds others up is still the batches' commits: the longest wait stays under half a second.

### Part 3 with the corrected measurements

Ran on e95b0d9, 60 minutes. A first corrected run on 5988ea0 gave the same results but for the drop order: its check took a pair's newest act the other way, which the order keeps as part of the pair's core even on an older day, for surplus, and flagged a third of all cuts. One such cut, reproduced on the day-30 store, followed the order exactly. The check was corrected (a pair's core: its newest 3 days, plus one act when it has acts both ways) and the run repeated.

| Mark | Result |
| --- | --- |
| A pass with every tag due | **Met.** 0.283 s of CPU on x86_64; 0.37–0.40 s on the Pixel (above) |
| The queue | **Met.** One pass took every due tag |
| Response times | **Met.** Universe 627 ms, then 627 ms; feed 0.1 ms, then 0.8 ms |
| No network from discovery | **Met.** In the minute after the node's start, 0 bytes with passes off and 0 with a pass every second and every tag due. The start's own minute carries about 19 KB either way |
| Disk | **Met.** 202 MiB counted on day 29 |
| Small beside large, store full | **Missed.** The 4 exact; 37 of the 50 as a group of 37. Explained above: what a listing carries |
| A burst of new keys, store full (replayed) | **Met.** On day 26, no other tag differs in kept acts between the two copies, and none of the 347 groups detected under other tags differs. The burst's tag kept 361 acts either way |
| Budget exhausted: within the budgets | **Met.** At most 100,000 acts and 241 MiB counted |
| Budget exhausted: the drop order, each trim | **Missed by one cut.** 249,604 cuts on Kim's node, 263,845 on Twin's and 554 on each replay were checked: one problem, on day 32 during the flood under one region's tag, `region13` kept 362 acts against a target of 361. No rule of the order was broken anywhere. A cut can't keep more than its target unless an act it dropped was recorded again between its delete and the re-read, as listings kept arriving; that's the likely cause, not confirmed |

**Detected, kept and shown, day 29:**

| | Friend groups (of 248) | Precision | `@-opal`'s 4 | Its 50 |
| --- | --- | --- | --- | --- |
| Detected | 248 | 95% | exact | 37 of 50, in a group of 37 |
| Kept (at most 200 suggested) | 164 | 95% | exact | the same |
| Shown (at most 50) | 35 | 93% | exact | the same |

**Floods (reported).**

| Day | 5,000 keys under one region's tag: friend groups keeping a core | 5,000 tags of 3: friend groups keeping a core |
| --- | --- | --- |
| 30 | 162 of 248 | 183 of 248 |
| 31 | 156 | 191 |
| 32 | 155 | 0 |

Under one region's tag, no real tag lost a kept act; the cores that go are groups the kept 200 no longer hold exactly as the flood's day changes the weights. Under 5,000 new tags, every real tag lost 181 acts, half its share, and by the third day no friend group kept a core, where the exploration's model kept 246. The model sees a flood's acts all at once; on the node they arrive over the days at the tags' expense, and three days of half shares leave no pair three days. As §3.2a says, fairness between tags doesn't defend against floods of tags; this is the measure of it.

## Acceptance (2026-12-02)

The maintainer accepted 3.4 with three exceptions, recorded here as they stand. None holds up the next stage.

- **`@-opal`'s 50: missed, accepted as a limitation.** The mark stays as written and stays missed. A node can't find relationships it never received evidence of. A directory carries a person's 5 newest reshares at the time it's read, not 5 a day: the harness reads once after each day's reshares, so it sees at most 5 a day, while a real node reading through the day could see more of someone who reshares 10. No change to directory limits or to discovery now.
- **The 5,000-tags flood: to investigate, not to defend against.** Stage 3 doesn't defend against coordinated tag floods (§3.2a). The node and the model aren't yet measured alike: the model scores every group the finder detects, while the node's core count above is over the 200 groups it keeps. Next: count cores among the groups detected from the store, apart from the kept and shown limits; then look at arrival timing and at recovery after the flood ends. Measured below.
- **One cut over its target: unresolved.** One cut in 514,557 kept one act over its target, during a flood; the store stayed within its budgets. It's recorded as an unresolved finding, not a confirmed race. A targeted concurrency test can look at it later.

### The 5,000-tags flood, measured alike (2026-12-02)

The same run with the floods measured as the model measures them (`osp-groups cost`, seed 46, on f3be07c): cores counted among every group the finder detects from the store as well as among the kept 200, each round's acts, the friend pairs kept on 3 days or more, and 4 more days read after the floods stop. 30 days, 3 of floods and 4 after, 65 minutes. The marks came out as in the corrected run, the drop order with 0 problems in 294,850 cuts on Kim's node and 335,912 on Twin's.

Twin's node, under the 5,000 tags of 3:

| Day | Acts under the flood's tags | Acts under each friend group's tag | Friend pairs kept on 3 days | Cores among the detected | Cores among the kept 200 |
| --- | --- | --- | --- | --- | --- |
| 29 | 0 | 361 | — | 248 of 248 | 163 |
| 30 (flood) | 16,981 | 300 | 15,577 of 34,824 | 247 | 180 |
| 31 (flood) | 33,681 | 240 | 10,439 of 31,158 | 248 | 187 |
| 32 (flood) | 50,228 | 180 | 5,209 of 27,812 | 247 | **0** |
| 33 (after) | 50,227 | 180 | 4,826 of 28,096 | 247 | 192 |
| 36 (after) | 50,226 | 180 | 5,092 of 27,444 | 248 | 190 |

Kim's node, under 5,000 identities in one region's tag, kept 361 acts under each friend group's tag and 20,264–20,382 of about 39,100 pairs on 3 days throughout. Its cores among the detected stayed at 247, and among the kept 146–168.

- **Measured alike, the node agrees with the model.** Every friend group keeps a core among the groups detected from the store, 247 or 248 of 248 on every day of the flood and after; the model kept 246. The flood halves each friend group's evidence, and the friend pairs kept on 3 days fall from 15,577 to 5,209, but the drop order keeps each group's dense core, as it was built to.
- **Day 32's 0 is the kept limit.** The node keeps at most 200 suggested groups, dropping the longest inactive first. On the flood's third day its groups have acts on 3 days and are suggested, and they are the newest, so most likely they took all 200 places. This is inferred from the order and the counts, not checked group by group. The next day, with the flood stopped, the friend groups' new acts made them the newest again and 192 came back. While it lasts, the Front Page and Discover show only the flood's groups.
- **Arrival.** The flood arrives at about 16,700 acts a day, and each friend group's tag loses about 60 acts a day: 361, 300, 240, 180. A node sees a flood over the days it runs, and the model saw it all at once. This explains why the model's real tags kept 79 acts and the node's 180, not why the cores differed. The cores differed only because they were counted differently.
- **Recovery: the evidence doesn't recover within 4 days.** The 50,000 flood acts stay. Each flood tag holds 4 to 16 acts, under the level the store is shared at, so the trim never cuts them. They go only when they leave the 30-day window (`TAG_WINDOW_DAYS`), about 30 days after the flood. Until then each friend group's tag keeps 180 acts, not 361. The groups stay found and shown meanwhile.

**Harm and effort.** The harm is one day of a directory reader's Front Page and Discover filled with the flood's groups, and a month of half shares for every real tag, without losing a group. It takes 15,000 identities, each posting and resharing every day for 3 days, through a directory that lists them. As §3.2a says, stage 3 doesn't defend against this; this is the measure of it. Sybil resistance in community discovery is a review item before the public release, in P15 ([roadmap](../06-roadmap.md)), and these numbers are its starting point.

**Carried into 3.5b (Front Page and Discover):** on day 29 the finder detects all 248 friend groups, the node keeps 164 and a request returns 35. Fair presentation and paging are part of building Discover.
