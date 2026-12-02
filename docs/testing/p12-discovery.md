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
