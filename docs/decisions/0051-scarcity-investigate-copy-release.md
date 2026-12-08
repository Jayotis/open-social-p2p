# ADR 0051: Scarcity: what to investigate, what to copy, what to let go

**Status:** Proposed (2026-12-08), for the maintainer's review before anything is built. Once accepted it amends [ADR 0047 §4.4](0047-community-subscriptions-and-hosting.md#44-scarcity-first): what a node fetches, how its estimating checks are spent, and which wanted files may claim room. Letting a copy go (§4.4's three ways, the delay and the fresh check) stays as it is. Nothing here is built until the proposal is accepted, and nothing is fixed in numbers until the exploratory runs below have run.

## Context

ADR 0047 §4.4 says what Kim's node fetches: "files a community wants and Kim doesn't hold, fewest confirmed copies elsewhere first", and "a file with no claim at all and a file with no confirmed copy are both scarce." A confirmed copy is a peer that passed a 1 KiB piece check of the file, or sent part of a checked download of it, in the last 7 days. A claim is a peer saying in a `have` answer that it holds the file. Claims never count as copies.

So when Kim's node doesn't know whether a file is scarce, it acts as if it knows the file is. The diagnostic runs C to E of P12 4.6 ([results](../testing/p12-hosting.md#part-1s-diagnostic-run-e-2026-12-07-and-08)) show what that costs, with 300 subscribers, 120 files and budgets of about 40 files each. The figures are run e2's unless said otherwise. e3 and e agree with them.

### What the runs showed

1. **Newcomers copy the back catalogue.** In their first day, newcomers fetched about 41 files each, a full budget: the 210 who joined in hours 48 to 71 made 8,517 first-day fetches. On day 2, 86% of the picks of files at least an hour old were of files that 50 or more other nodes held online. By hour 71 the first files were on about 240 of the 300 subscribers, 80 times the target of 3, and they still were at the run's end. Newcomers didn't lack knowledge of these files: each `have` answer lists every file the peer holds, about 43 of them, and there were about 300,000 answers a day. They lacked *confirmations*. A node may make 2 estimating checks of a file a UTC day, so a newcomer's first day can confirm at most 2 copies of each file (4 if a UTC midnight falls in it), and the file stays "wanted" with fewer than 3.
2. **Hour 72 is when joining ended.** Nearly every fetch completed on days 0 to 2 was a newcomer's, filling its empty budget. The last subscriber joined in hour 71. From hour 72 no node had an empty budget, and fetches could only go into room freed by a release, about 150 to 190 a day. Runs D and D2, on different UTC clocks, turned at hours 72 and 73 too, so the transition follows the workload, not the UTC day. This is the leading explanation from the runs' data. A controlled run confirms it before anything relies on it (below).
3. **From then on, nearly every pick was of a file the picking node couldn't see.** From hour 72, 85% to 100% of the wanted pairs (a node and a file it lacks with fewer than 3 copies confirmed elsewhere) were of files 3 or more other nodes held online. On day 5, 99% of downloads had no known holder among their sources. That fits files that none of the picking node's own peers claim: a file its peers claim gets its claims checked, and within a day or two stops being wanted. To Kim's node, "none of my peers has it" looks the same as "it's scarce".
4. **The same picks failed again and again.** A fetch with no known holder asks up to 3 of the node's peers it has heard nothing current from. Each says it doesn't host the file or can't be reached, and is left out of that file's sources for 2 hours. The file is picked again with the next 3, until every ready peer is left out, and again when the 2 hours pass. On day 5: 22,313 picks, 210 fetches completed and 22,091 failed. 64% of picks were of a file the same node had already picked that day, and 576 node-file pairs were picked 10 times or more. On 184,994 more occasions a file was passed over because every ready peer had said no. Each failed fetch only found out what a `have` answer would have said about every file at once.
5. **The checks don't go where the decisions are.** With 120 files and 2 checks a file a day, a node can make at most 240 estimating checks a day. Nodes made about 220 a day on average, of their 600, so the node's 600 can't bind at this size. It binds only past 300 files. Every file with a claim due got its 2 checks every day, whether it had 0 confirmed copies or 20: a claim confirmed a day ago is due again, though a confirmation counts for 7 days. And the UTC day turns all at once: 30,500 to 36,700 checks passed in the hour of each UTC midnight, against about 600 to 700 in the median other hour.
6. **What works.** New files reached 3 holders other than Alice within 0 to 2 hours at the median. Every file posted a day before had 3 reachable copies at 95% of hours. The sampled fetches from outside got 239 or 240 of 240 a day. No file was lost, and every release passed its fresh checks or was cancelled.

What the cycle costs: about 13,000 to 23,000 failed fetches a day on days 3 to 5, with their connections; budgets full of files 80 times over target, which leaves new files only the room releases free; and, as others fetch few whole files, Alice sending 16% to 27% of file bytes on days 4 and 5, against a mark of 10%.

### What the code does today

Checked on main at e9e8e80.

- **What's wanted.** `wanted_by_scarcity` (`crates/osp-node/src/db/community_copies.rs`): files the node doesn't hold with fewer than the target confirmed elsewhere, the fewest first, at random among equals. Claims play no part.
- **Asking.** `survey_copies` (`crates/osp-node/src/community_copies.rs`): each round asks up to 3 reachable peers `have`, each at most once an hour, about up to 256 of the community's files at random: every file, in a community of 120.
- **Checking.** `claims_to_check`: claims never confirmed, or confirmed more than a day ago (`RECHECK_AFTER_MS`), the files with the fewest confirmed copies first, at most 16 a round. Each takes one of the file's 2 for the UTC day and one of the node's 600 (`take_estimate_check_or_spent`).
- **Room.** `plan`: wanted files take free room in turn. The first that doesn't fit holds the room and schedules releases of held files with the target confirmed elsewhere, up to 8 waiting. Any wanted file can do this, whether or not anyone is known to hold it.
- **Sources.** As amended 2026-12-07: confirmed holders, then peers that claimed the file in the last 2 hours, then up to 3 peers nothing current is known of (`EXPLORE_A_FETCH`). A file every ready peer is left out for isn't picked.

### What this must establish

The rules below are judged by these aims, and the runs test each one.

1. **Not knowing never causes a download by itself.** Kim's node fetches a file only when its evidence says the file needs another copy, and only from a peer it has reason to think holds it.
2. **Scarce files get their copies no slower than today.** New files, and files that lose holders when subscribers go away, leave or drop copies, reach the target as fast as they do now. Copies spread stays met.
3. **Letting go stays as strict.** Unverified claims never justify a release. A copy goes only after its delay, when the room is still needed and the target number of other endpoints pass a fresh check. No file is lost after a release.
4. **Checks go where they change a decision,** within the node's 600 a day, which isn't raised.
5. **No file is picked again without new evidence.** A fetch that found no holder isn't repeated until something new is known.
6. **A dishonest claim can only delay a copy, by a bounded time, and the liar is caught by the checks.** The harm is stated with the attacker's effort.
7. **Busy holders are neither taken as gone nor hammered,** as in ADR 0047 §4.2's busy peers.
8. **It costs no more than today:** no more `have`s, checks or connections a day, and fewer failed fetches.

## Decision (proposed)

### Three questions, kept apart

For each file of a community that Kim's node doesn't hold, at each round, it puts what it knows into three counts:

- **Confirmed:** peers whose copy it confirmed in the last 7 days. Unchanged.
- **Claimed:** peers whose latest `have` answer, within the last 2 hours, claims the file, and whose copy isn't confirmed (so no peer counts twice). Peers whose claims aren't taken (ADR 0047 §4.4's doubted peers) don't count.
- **Heard from:** peers whose latest word about the file, yes or no, is within the last 2 hours.

From these, each file is in one of four states:

| State | When | What the node does |
| --- | --- | --- |
| **Enough** | Confirmed reaches the target | Nothing: not wanted. Unchanged |
| **To investigate** | Confirmed is under the target, but confirmed and claimed together reach it | Doesn't fetch it. Its claims are checked first (below). If the checks haven't brought it to the target after 24 hours of the node online, because claims failed or couldn't be checked, it's treated as **to copy** whatever its claims say |
| **To copy** | Confirmed and claimed together fall short of the target, and the node has heard from enough peers to tell: at least 8, or every ready peer if it has fewer | Fetches it, from known holders only (below), and may claim room for it |
| **Unknown** | Confirmed and claimed together fall short, but too few peers heard from | Doesn't fetch it. The survey's hourly `have`s, unchanged, bring the answers that decide it. Discovery's rules don't change |

Claims never count as copies. They can only put off a fetch, and for at most 24 hours of the node online before the file is fetched anyway. They never count toward letting a copy go.

### Fetching only from known holders

- **Sources** are the confirmed holders, then the peers that claimed the file in the last 2 hours, in today's order. A fetch no longer explores peers nothing current is known of: `have` explores, for every file at once.
- **A file to copy with no known holder isn't picked.** It's looked at again when something new is known of it: a claim, a confirmation, or a newly ready peer. A timer alone doesn't bring it back. Status shows it as wanted with no holder known.
- **A fetch that fails** notes each source's word as today: said it doesn't host it, or couldn't be reached, and is left out for 2 hours. The file is picked again only if a known holder remains who isn't left out.
- **Busy holders** keep today's rule: a file whose known holders are all in their busy wait waits for them.

### Room only for files that can come

Only a file **to copy with a known holder** may hold room or cause a copy to be let go. A file to investigate, an unknown file, or one with no holder known never makes the node let go of anything. At release time the need is planned again as now, by the same test. This keeps a node from letting go of a copy it has confirmed elsewhere to make room for a file it can't fetch.

Letting go doesn't change: the most-confirmed copy first, the random delay of up to 72 hours, the new plan of the room, and the fresh checks of the target number of other endpoints, all as in ADR 0047 §4.4. Copies already far over the target aren't shed for being over it: a node lets go only when the room is needed, as now.

### Checks where they change a decision

The node's 600 a day and the file's 2 stay. What changes is which claims they go to, and how a day is counted:

1. **The order.** First, the claims of files to investigate, the fewest confirmed first, claims never confirmed before those confirmed earlier. Next, files at the target whose confirmations would drop below it within a day, as the oldest reach 7 days. Last, other confirmed claims, re-checked only if the allowance is left.
2. **No daily re-check of copies already enough.** A confirmed claim of a file at the target is due again only when its confirmation is within a day of expiring, not a day after it was made. Releasing has its own fresh checks and needs none of these.
3. **A rolling 24 hours instead of the UTC day,** for both allowances: at most 2 estimating checks of a file and 600 on the node in any 24 hours. The rate is the same, and the burst at each UTC midnight goes.

With claims putting off fetches, a newcomer doesn't need 3 confirmations in its first day to leave a well-held file alone, so the file's 2 no longer pushes it to copy the back catalogue. Whether 2 a file is then enough is measured, not assumed. A choice below asks whether one exploratory variant may try 3 for files under investigation, within the 600.

### A dishonest claim: what it can do

Mallory runs a node that claims, in every `have` answer, to hold every file, and holds none. The harm is that a file that really is scarce looks to Kim's node as if it might not be, so its copy is put off.

- **Effort.** Mallory has to be a reachable peer of Kim's, which means having served her checked records of the community. Each node she lies to catches her separately.
- **Caught.** A file whose claims make the target goes to investigate, and its claims are the first checked. The survey checks claims in the same round it hears them, so usually within minutes. Mallory's fails as "not held". Within 10 minutes of her claim, that costs her every claim at Kim's node for 7 days, as ADR 0047 §4.4 already rules. A later check drops only that claim, and she can make it again at her next `have`, an hour later, to be checked and dropped again. Either way Kim's node goes back to counting the real holders.
- **Bound.** One liar delays a copy until her claim's first check: minutes, unless the file's 2 for the day are spent. Several liars together need more checks to catch, at 2 a file a day. However many, the file is copied after 24 hours of Kim's node online.
- **What it can't do.** Make a copy be let go: releases count only fresh checks. Make Kim's node fetch from her: a claim that fails a check takes her out of the sources, as today.

A host that serves only part of each file, as part 1a's partial-file hosts do, passes some checks and fails others. It stays the known limitation of the estimate (ADR 0047 §4.4): a passed piece check isn't a whole copy.

### The hour-72 transition

No rule here is built on it. A controlled run checks the leading explanation: the same small world with joining ending a day earlier. If the transition moves with the last join, the explanation stands, and the fall in completed fetches once budgets are full is expected. What wasn't expected, and what the rules above remove, is the failed fetches that came with it.

### What doesn't change

The target of 3 confirmed copies elsewhere, the release delay of up to 72 hours and the fresh check before any release; what confirms a copy and for how long; the node's 600 checks and the file's 2; what a failed check costs a peer, and the busy rules; the order of sources among known holders; `have`'s rate, size and peers; the referral and introduction rules; the marks.

## Exploring before measuring

The policies are compared in small, controlled runs before any full measured run. Each runs on a fixed clock, on an idle machine, against today's rules on the same seed and world. One run suggests; the chosen policy is repeated before anything is concluded.

**The policies compared:**

| Variant | Rules |
| --- | --- |
| **A, today** | As built (main at e9e8e80) |
| **B, three questions** | The four states, fetching only from known holders, room only for files that can come |
| **C, B with checks reallocated** | B, plus the check order, no daily re-check of copies already enough, and the rolling 24 hours |
| **D, C with 3 checks a file under investigation** | Only if choice 5 allows it |

Each new rule is a sim setting of the node first, as `community_copies` and `community_release_delay` were for the grid, so one binary runs every variant. The one chosen becomes the node's only rule.

**The worlds:**

1. **Growth, small.** Part 1's world at 60 subscribers for 5 days (`growth --subscribers 60 --days 5`, minutes rather than hours), which already shows the back catalogue copied and the fall once joining ends. Run again with joining ending a day earlier, to test the hour-72 explanation. Reported: the copies each file had when joining ended and at the end; picks, failed fetches and repeated picks; fetches completed; newcomers' peers and work; Alice's share; new files' hours to 3 holders; checks by what they were for; cost.
2. **Faults.** Part 1a's world (16 subscribers, Alice online 4 hours a day from day 2, the 3 partial-file hosts, subscribers going away and dropping copies), with the five cases asked for:
   - **Dishonest claims:** 2 subscribers claim every file and hold none (a new sim setting).
   - **Busy holders:** the only subscriber holding some files keeps few places for strangers, so it often answers busy.
   - **Files really scarce:** files Alice posts while online only 4 hours, plus files posted with a single subscriber's copy.
   - **Subscribers leaving:** 2 unsubscribe for good on day 4, on top of those going away for 6 to 48 hours.
   - **Budgets nearly full:** budgets just above what the files need at the target, so room is tight from the start.

   Reported: files lost, unavailable, and under the target by the hour; each scarce file's hours to the target; the delay each liar caused and when it was caught; releases made and cancelled, and any file lost after one; checks by what they were for; failed fetches; cost.

**What qualifies a variant.** Against A: no file lost after a release; scarce files' hours to the target no worse; failed fetches and repeated picks far fewer; the back catalogue's copies fewer; newcomers' peers and work no worse; no more `have`s, checks or connections. A variant that is safe only because it copies nothing doesn't qualify: copies must still go to the files that need them, as the maintainer asked of the grid (ADR 0047, choice 2). The tables go to the maintainer, who chooses.

**Then measured.** The chosen variant runs part 1 at 300 subscribers on the fixed clock and an idle machine, then again on the same binary, with the marks unchanged. No run at 1,000 subscribers comes before that repeat.

## Choices for the maintainer

1. **Claims put off a fetch.** Leaning: **yes, for at most 24 hours of the node online,** and never toward a release. This is the step that stops the back catalogue being copied. The other choice is waiting for confirmations, as today, which keeps newcomers copying well-held files until a second UTC day.
2. **How many peers make "few claims" mean scarce.** Leaning: **8, or every ready peer if fewer.** Fewer would call a file scarce on too little; more would leave a newcomer, with 3 or 4 peers, never sure.
3. **No exploring by fetch.** Leaning: **yes, none.** `have` already asks every ready peer each hour about every file of a community this size. The other choice is to keep exploring, but at most once a file a day, if the faults world shows scarce files waiting for it.
4. **A rolling 24 hours for the estimating allowances.** Leaning: **yes:** the same rate, without the burst of checks at each UTC midnight.
5. **The file's 2 checks a day.** Leaning: **keep 2,** and see whether reallocating the checks makes it enough. Variant D tries 3 for files under investigation, within the node's 600, only if this choice allows it.
6. **Copies far over the target.** Leaning: **no new reason to let go.** A copy over the target costs nothing while its room isn't needed, and it serves. Room is taken back when a file to copy needs it, as now.

## Consequences

- **The amendment to ADR 0047 §4.4** replaces "a file with no claim at all and a file with no confirmed copy are both scarce" with the four states, and the estimating budget's UTC day with a rolling one if choice 4 is taken. ADR 0047's tests for wanting and checking change with it, and new tests cover each state and its changes.
- **The harness** gains the fault world's new cases and the reports above. The variants are sim settings until one is chosen.
- **Newcomers will fetch less in their first day.** That is the point, but newcomers' work (serving a record or a whole file) was met in run E partly through the files they copied. Records still count, and new files still need copies. The exploratory runs report newcomers' work for each variant, and a variant that loses it says so.
- **New files spread by claims.** A node fetches a new file once a peer claims it, so each hop from Alice outward can wait up to an hour for a `have`. Today new files reach 3 holders within 0 to 2 hours at the median. Aim 2 holds the change to that, and the runs measure it.
- **Alice's share may fall,** as budgets keep room for new files. That is a hope, not an aim of this change; the mark stays as written.
- **Discovery matters more.** A file that none of Kim's peers hold can't be fetched from them, today or under this proposal. Today the node tries anyway and fails; under this proposal it waits for a peer that holds it, and says so. Finding more peers stays ADR 0047 §4.2's job.
