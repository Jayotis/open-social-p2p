# P12 3.4: emerging groups, measured

**Status:** plan, marks set before the run (2026-12-02). Nothing below has been run. The run happens once, after the maintainer accepts the marks. Its results are added under [Results](#results), and the marks aren't changed after it.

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

**On the Pixel.** Like `db::evidence::explore`, the pass-cost measure is an ignored test, `groups::cost`. It opens the database it's given (`OSP_GROUPS_DB`), marks every tag due, runs one pass with no time limit, and prints its CPU time and `VmHWM`. It's cross-built as the runbook's phone probe describes and run with `adb`. The Pixel 3 XL stands in for the SBC until the ODROID M1S arrives, and is labelled that way in the results.

## What's reported

- The marks above, each met or missed, with its number.
- Per observer and day: the groups suggested, recall and precision, and handles kept or changed.
- The Louvain comparison for `@-gold`.
- Part 3's costs, and the floods.
- The harness command and the commit it ran on, so the run can be repeated.

## Results

Not run yet.
