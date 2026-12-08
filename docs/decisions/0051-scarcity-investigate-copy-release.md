# ADR 0051: Scarcity: what to investigate, what to copy, what to let go

**Status:** Accepted for exploration (2026-12-08). The maintainer accepted the direction and decided the six choices, with safeguards added ([the decisions](#the-maintainers-decisions-2026-12-08)). The variants below are experiments, built first as sim settings of the node and compared in small runs; the maintainer chooses the final rules from the results. Once a variant is chosen, it amends [ADR 0047 §4.4](0047-community-subscriptions-and-hosting.md#44-scarcity-first): what a node fetches, how it counts a confirmation for that, how its estimating checks are spent, and which wanted files may claim room. Letting a copy go (§4.4's three ways, the delay and the fresh checks) stays as it is.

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
2. **Scarce files get their copies no slower than today.** New files, older files whose last holders are leaving, and files that lose holders when subscribers go away, leave or drop copies, reach the target as fast as they do now. Copies spread stays met. Replacing too many copies with too few is a failure, not a saving.
3. **Letting go stays as strict.** Unverified claims never justify a release. A copy goes only after its delay, when the room is still needed and the target number of other endpoints pass a fresh check. No file is lost after a release.
4. **Checks go where they change a decision,** within the node's 600 a day, which isn't raised, and no kind of check starves another indefinitely.
5. **No file is picked again without new evidence.** A fetch that found no holder isn't repeated until something new is known.
6. **Claims set priority, never eligibility.** A dishonest claim can delay a copy only by a bounded time, and no one can decide through false claims alone whether a file gets copied. The liar is caught by the checks. The harm is stated with the attacker's effort.
7. **Temporary absences don't set off mass copying,** while real losses are answered.
8. **Busy holders are neither taken as gone nor hammered,** as in ADR 0047 §4.2's busy peers.
9. **It costs no more than today:** no more `have`s, checks or connections a day, and fewer failed fetches.

Fewer completed downloads aren't worse in themselves. A download that only makes an unneeded copy is better not made. The runs judge real availability, useful work, how storage is spread, and the resources used.

## Decision

The direction and the safeguards below are accepted for exploration (the [maintainer's decisions](#the-maintainers-decisions-2026-12-08)). The variants are experiments, built first as sim settings of the node; the final rules are chosen from the exploratory runs' results.

### Three questions, kept apart

For each file of a community that Kim's node doesn't hold, at each round, it puts what it knows into three counts:

- **Confirmed:** peers whose copy it confirmed in the last 7 days, and counted now (below).
- **Claimed:** peers whose latest `have` answer, within the last 2 hours, claims the file, and whose copy isn't confirmed (so no peer counts twice). Peers whose claims aren't taken (ADR 0047 §4.4's doubted peers) don't count.
- **Heard from:** peers whose latest word about the file, yes or no, is within the last 2 hours.

From these, each file is in one of four states:

| State | When | What the node does |
| --- | --- | --- |
| **Enough** | Confirmed reaches the target | Nothing: not wanted |
| **To investigate** | Confirmed is under the target, but confirmed and claimed together reach it | Doesn't fetch it while its deferral lasts (below). Its claims are checked first |
| **To copy** | Confirmed and claimed together fall short of the target and the node has heard from enough peers to tell: at least 8, or every ready peer if it has fewer. Or the deferral has ended | Eligible to copy: fetched from known holders only, as room allows (below) |
| **Unknown** | Confirmed and claimed together fall short, but too few peers heard from | Doesn't fetch it, except under variant E's early copying. The survey's `have`s, with unresolved files asked about first (below), bring the answers that decide it |

Claims never count as copies, and never toward letting a copy go. They can put off a copy for a bounded time, and they can order which eligible files come first. They can't make a file ineligible.

### The deferral, and its safeguards

A file under the target and unresolved (to investigate or unknown) is deferred for at most **24 hours of Kim's node online**. Then it's eligible to copy, whatever its claims say.

- **One clock a file.** It starts the first time the file is under the target and unresolved. Only two things close it: confirmed copies reaching the target, or Kim's node holding the file. A file that later falls under the target again starts a new deferral, because real confirmations closed the last one.
- **Nothing resets or extends it.** New claims don't restart it. Moving between to investigate and unknown doesn't. Neither does a restart of the node: the clock is in the database, and it counts the node's own running time, kept in the database too, so downtime neither spends it nor resets it. Busy or unreachable claimers don't extend it. Nor does a third check not yet being possible: with 2 checks a file in a rolling 24 hours, the third may come only when the deferral ends, or later, and the deferral doesn't wait for it.
- **Eligible, not copied.** The end of the deferral makes the file eligible. Whether it's copied then depends on room, a known holder that sends it, and the order below. Nothing guarantees the download succeeds.
- **Bounded storage.** There is at most one clock for each file Kim lacks that a live record of an active subscription uses. A clock goes when it closes, when the file's last live record goes (an author's delete), and when the subscription ends, so deleted files leave nothing behind.

### Counting a confirmation now

A confirmation is history: a peer had the file when it was checked. For the decision to copy, Kim's node also asks whether the peer can be reached now.

| The peer | For the decision to copy |
| --- | --- |
| Confirmed, and reachable | The copy counts |
| Confirmed, but unreachable lately: a pull, `have`, check or download failed to reach it in the last hour, not as busy | Not counted while that lasts. The confirmation is kept, and counts again once the peer is reached, if it hasn't expired |
| Confirmed, and busy | The copy counts, as ADR 0047 §4.2's busy rules keep it |
| Said it no longer holds the file: a `have` answer without it, a piece check showing it not held, or a download's attributable "not hosting" (below) | The confirmation is removed |
| Confirmed more than 7 days ago | No longer counted, as now |

This changes ADR 0047 §4.4 in two places. An estimating check that can't reach a peer no longer drops the confirmation; it's kept and discounted while the peer stays out of reach. And a download's attributable "not hosting" now removes the confirmation, as a `have` answer without the file does. The 2026-12-07 amendment had left the count alone. Letting a copy go doesn't change: its fresh checks count only peers that pass them then.

### Fetching only from known holders

- **Sources** are the confirmed holders, then the peers that claimed the file in the last 2 hours, in today's order. A fetch no longer explores peers nothing current is known of: `have` explores, for every file at once.
- **A file eligible with no known holder isn't picked.** It's looked at again when something new is known of it: a claim, a confirmation, or a newly ready peer. A timer alone doesn't bring it back. Status shows it as wanted with no holder known.
- **A fetch that fails** notes each source's word as today: said it doesn't host it, or couldn't be reached, and is left out for 2 hours. The file is picked again only if a known holder remains who isn't left out.
- **Busy holders** keep today's rule: a file whose known holders are all in their busy wait waits for them.

### Room, and the order of eligible files

Only an eligible file with a known holder may hold room or cause a copy to be let go. A file to investigate, an unknown file, or one with no holder known never makes the node let go of anything. At release time the need is planned again as now, by the same test.

Eligible files take room in this order:

1. **Files eligible for 24 hours of the node online or more,** the longest-eligible first. Claims play no part here, so a file pushed down by claims reaches this group within a day and is then served in turn.
2. **Then the rest:** the fewest confirmed copies first, then the fewest claims, then at random.

Claims can move a file down the second group, never out of eligibility. Storage is finite, so not every eligible file is copied. What the order prevents is a liar deciding which.

Letting go doesn't change: the most-confirmed copy first, the random delay of up to 72 hours, the new plan of the room, and the fresh checks of the target number of other endpoints, all as in ADR 0047 §4.4. Copies already far over the target aren't shed for being over it: a node lets go only when the room is needed, as now.

### Checks where they change a decision

The node's 600 stays in every variant. Each round's checks go:

1. **To files to investigate,** those closest to scarce first: the fewest confirmed and claimed together, then claims never confirmed before those confirmed earlier.
2. **To files near the target whose confirmations expire within a day,** held or not. At least 4 of each round's 16 checks go to these while any are due, so new investigations can't starve them.
3. **Last, other confirmed claims,** re-checked only if the allowance is left. A confirmed claim of a file at the target is due again only when its confirmation is within a day of expiring, not a day after it was made.

A file Kim lacks that is eligible with a known holder needs no check before it's copied: the download confirms the source. The checks keep scarce files Kim holds counted, so they aren't picked to be let go, and show when they fall under the target.

**A rolling 24 hours,** instead of the UTC day, for both allowances: the same rate, without the burst at each UTC midnight. The file's allowance is 2 checks in any 24 hours in variant C, and 3 for files to investigate (2 for others) in variant D.

### Asking `have` about unresolved files first

Each `have` still asks about up to 256 files of a community. They're the unresolved ones first (unknown, to investigate, and eligible with no holder known), then the rest at random. In a community of 120 files this changes nothing, since every file is asked about each time. In larger ones it brings the files that need answers to the front. No more `have`s are sent than today.

### Early copying (variant E)

Under strict rules a file stays unknown until 8 peers, or all of them, have been heard from. Rounds come every 3 minutes with up to 3 `have`s each, so that's usually about 9 minutes, but busy peers or a large catalogue can make it longer. Alice may post a file shortly before going offline.

Variant E lets Kim's node copy an unknown file early when:

- the file was posted in the previous 24 hours, by its record's time,
- a known holder of it is ready (confirmed, or claimed it in the last 2 hours), and
- confirmed and claimed together fall short of the target.

Early copies stay within the existing room, fetch concurrency and bandwidth limits, and take their place in the order above. Age alone isn't a bound: a busy community could post thousands of files in a day. No random wait before copying is added unless the runs show nodes copying a new file all at once.

### A dishonest claim: what it can do

Mallory runs a node that claims, in every `have` answer, to hold every file, and holds none. The harm is that a file that really is scarce looks to Kim's node as if it might not be, so its copy is put off or pushed down.

- **Effort.** Mallory has to be a reachable peer of Kim's, which means having served her a founding record that checks out. Each node she lies to catches her separately.
- **Caught by a check.** A file whose claims make the target goes to investigate, and its claims are the first checked. The survey checks claims in the same round it hears them, so usually within minutes. Mallory's fails as "not held". Within 10 minutes of her claim, that costs her every claim at Kim's node for 7 days, as ADR 0047 §4.4 already rules. A later check drops only that claim, and she can make it again at her next `have`, an hour later, to be checked and dropped again.
- **Caught by a download.** Until her claim is checked, Mallory is a known holder and can be offered as a source, during the deferral under variant E and after it in every variant. A download she answers with an attributable "not hosting" within 10 minutes of her claim costs her claims for 7 days, as a failed fresh check does. Attributable means an answer from the same endpoint that claimed the file, saying it doesn't host it: an explicit refusal, or an answer that it has none of the file. A generic transfer failure, an internal error, a busy answer or a closed connection isn't one. A peer that sends part of the file and then lacks a chunk holds part of it: that's counted apart, as a partial copy.
- **Bound.** One liar delays a copy until her claim's first check: minutes, unless the file's checks are spent. Several together need more checks to catch, at 2 a file in 24 hours. However many there are, the file is eligible after 24 hours of Kim's node online, and among the longest-eligible a day after that, where claims play no part.
- **What it can't do.** Make a copy be let go: releases count only fresh checks. Make a file ineligible. Keep a file at the bottom of the order for more than a day.
- **What it costs Mallory.** Only her claims at the nodes that caught her, for 7 days. It's a restriction on availability evidence, not a mark against her membership, partner standing or standing. An honest peer may also have let the file go between claiming it and being asked; the runs count those cases apart from false claims.

A host that serves only part of each file, as part 1a's partial-file hosts do, passes some checks and fails others. It stays the known limitation of the estimate (ADR 0047 §4.4): a passed piece check isn't a whole copy.

### The hour-72 transition

No rule here is built on it. A controlled run checks the leading explanation: the same small world with joining ending a day earlier. If the transition moves with the last join, the explanation stands, and the fall in completed fetches once budgets are full is expected. What wasn't expected, and what the rules above remove, is the failed fetches that came with it.

### What doesn't change

The target of 3 confirmed copies elsewhere, the release delay of up to 72 hours and the fresh checks before any release; how long a confirmation lasts; the node's 600 checks; what a failed check costs a peer, and the busy rules; the order of sources among known holders; `have`'s rate, size and peers; the referral and introduction rules; the marks.

## Exploring before choosing

The variants are compared in small, controlled runs, each on a fixed clock, on an idle machine, against today's rules on the same seed and world. One run suggests. The comparative results go to the maintainer, who chooses; the chosen variant is repeated before anything is concluded.

**The variants:**

| Variant | Rules |
| --- | --- |
| **A, today** | As built (main at e9e8e80) |
| **B, three questions** | The four states and the deferral, counting a confirmation now, fetching only from known holders, room only for files that can come and the order of eligible files, unresolved files asked about first |
| **C, B with checks reallocated** | B, plus the order of checks and the rolling 24 hours, 2 checks a file |
| **D, C with 3 checks a file to investigate** | C, with 3 checks in 24 hours for files to investigate. The node's 600 stays |
| **E, early copying** | C with early copying; and D with it, if D helps |

Each rule is a sim setting of the node first, as `community_copies` and `community_release_delay` were for the grid, so one binary runs every variant. The one chosen becomes the node's only rule.

**The worlds:**

1. **Growth, small.** Part 1's world at 60 subscribers for 5 days, which already shows the back catalogue copied and the fall once joining ends. Run again with joining ending a day earlier, to test the hour-72 explanation.
2. **Faults.** Part 1a's world (16 subscribers; Alice online 4 hours a day from day 2; the 3 partial-file hosts; subscribers going away and dropping copies), for 7 days, with these cases added:
   - **Dishonest claims:** 2 subscribers claim every file and hold none; colluding liars that claim chosen scarce files only; a liar that claims again after being caught; a liar that's often busy; claims arriving just before a deferral ends.
   - **Busy holders:** the only subscriber holding some files keeps few places for strangers, so it often answers busy.
   - **Files really scarce:** files Alice posts while online only 4 hours; files posted with a single subscriber's copy; an older file whose last known holder is about to leave.
   - **Subscribers leaving:** 2 unsubscribe for good on day 4, on top of those going away for 6 to 48 hours.
   - **Correlated departures:** several holders of the same files leave together while their confirmations are still current.
   - **Budgets nearly full:** budgets just above what the files need at the target, so room is tight from the start.
3. **Scale.** Part 1b's world, 3,000 files, for how long files stay unknown and how the survey covers them.

**What's reported, for each variant:**

- **Availability:** files lost, unavailable, and under the target, by the hour; each scarce file's hours to the target (new files, the older file losing its holder, files after departures).
- **Downloads by what they did:** useful (the file had fewer than the target reachable elsewhere then) or unneeded, by the harness's knowledge of every node; picks, failed fetches and repeated picks.
- **New files:** each new file's copies at 6 and 24 hours, how fast its first 3 copies spread, and Alice's upload, in bytes and as a share of all uploads.
- **Storage:** the copies each file has when joining ends and at the end; room used.
- **The deferral:** files deferred, how each deferral ended (confirmed, held, eligible at 24 hours), and hours deferred.
- **Unknown files:** hours unknown, and `have` answers about each unresolved file.
- **Dishonest claims:** the delay each liar caused each file, when it was caught, download attempts wasted on unchecked liars, and the order position of the files liars claimed; claims dropped by honest releases, apart from false ones.
- **Absences:** copies made while a confirmed holder was away, split by whether the holder came back (temporary) or didn't (a real loss).
- **Fairness:** the longest any eligible file waited for room, and the longest an expiring confirmation waited for a check.
- **Useful work and cost:** newcomers' peers and work, Alice's share; `have`s, checks by what they were for, connections, CPU a round.

**What qualifies a variant.** Against A: no file lost after a release; scarce files' hours to the target no worse; failed fetches and repeated picks far fewer; unneeded downloads far fewer; temporary absences not setting off mass copying; claims shown not to control which files are copied; newcomers' peers and work no worse; no more `have`s, checks or connections. A variant that is safe only because it copies nothing doesn't qualify.

**Then measured.** The chosen variant runs part 1 at 300 subscribers on the fixed clock and an idle machine, then again on the same binary, with the marks unchanged. No run at 1,000 subscribers comes before that repeat.

## The maintainer's decisions (2026-12-08)

1. **Claims put off a copy:** yes, for at most 24 hours of the node online, with the safeguards above.
2. **Peers heard from before few claims mean scarce:** start with 8, or every ready peer if fewer.
3. **No exploring by fetch:** yes, tested first.
4. **A rolling 24 hours for the estimating allowances:** yes.
5. **The file's checks:** both 2 and 3 (for files to investigate) as exploratory variants, C and D. The node's 600 stays in every variant.
6. **Copies far over the target:** no new reason to let go.

Also decided:

- **The order after the deferral:** claims may order eligible files (option a), with the aging above, so they set priority and never eligibility.
- **The order of checks:** as above, with expiring confirmations not starved.
- **Counting a confirmation now:** as in the table above; discounting doesn't delete the evidence; release unchanged.
- **Early copying:** approved for exploration, for files posted in the previous 24 hours, within the existing limits; no random wait without evidence.
- **Download "not hosting" after a claim:** the 10-minute rule and the 7-day restriction on claims, for attributable answers only, as availability evidence and nothing more.
- **Survey:** unresolved files asked about first, within the existing `have`s. No more survey traffic is authorized.
- **Unchanged:** the 3-copy target, the 72-hour release delay, the node's 600, the release's verification, and the marks.
- **Separate:** why late newcomers' contacts didn't make them reachable is looked into apart from scarcity (run E's write-up, corrected in #430), and invitations with several contacts are a future idea.

## Consequences

- **ADR 0047 §4.4 is amended** once a variant is chosen: "a file with no claim at all and a file with no confirmed copy are both scarce" gives way to the four states; a check that can't reach a peer keeps its confirmation, discounted; a download's attributable "not hosting" removes one; and the estimating allowances count a rolling 24 hours. ADR 0047's tests for wanting and checking change with it, and new tests cover each state, the deferral's safeguards and the order.
- **The node** keeps a deferral clock for each unresolved file and a count of its own running time, both in its database, and tells a download's attributable "not hosting" apart from a partial copy.
- **The harness** gains the fault world's new cases, the scale world's coverage measures and the reports above. The variants are sim settings until one is chosen.
- **Newcomers will fetch less in their first day.** That is the point, but newcomers' work was met in run E partly through the files they copied. Records still count, and new files still need copies. The runs report newcomers' work for each variant.
- **New files spread by claims.** A node fetches a new file once a peer claims it, so each hop from Alice outward can wait up to an hour for a `have`. Variant E is the test of whether that's too slow.
- **Alice's share may fall,** as budgets keep room for new files. That is a hope, not an aim of this change; the mark stays as written.
- **Discovery matters more.** A file that none of Kim's peers hold can't be fetched from them, today or under these rules. Today the node tries anyway and fails; under these rules it waits for a peer that holds it, and says so. Finding more peers stays ADR 0047 §4.2's job.
