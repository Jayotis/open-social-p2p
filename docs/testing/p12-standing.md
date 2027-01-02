# P12 5.6: community standing, measured

**Status:** marks accepted by the maintainer on 2026-12-06, with amendments, all made below: earning, recognizing and propagating standing are measured apart; retention counts from a member's first standing and leaves withdrawals out; uncredited work is judged on the two nodes' overlapping time online, with every reason told apart; worker questions are judged on measured scheduling, with a copied-world comparison; the shared-node parts test the protocol and its safeguards, not a multi-identity node; the caught conflict goes through the real verification path; the harness checks every credited day for itself; settled, pending and converging views are told apart; sponsorship pressure reports what ordinary activity loses; and the size trial runs the full 120 days. Part 3 was revised the same day: two realistic dishonest strategies, and an oracle-assisted hypothetical reported apart, since receivers ask from anonymous viewing keys. Seed 501 has since run in every world, on 599a3e0, from 2026-12-19 to 2026-12-21, and seeds 601 and 701 in the 11 worlds that keep them on 2026-12-21. **Stage 5.6 was accepted for the prototype by the maintainer on 2026-12-22,** with its outstanding findings recorded and every inconclusive result, historical exception and case deliberately not run kept as written ([the acceptance](#stage-56-accepted-for-the-prototype-2026-12-22)).

This is the measured run of [ADR 0048 §5.6](../decisions/0048-community-standing-and-sponsorship.md#56-the-measured-run), stage 5 of the [P12 build plan](../42-p12-build-plan.md). Stage 5's results underpin membership, voting eligibility, governance and sponsorship, so the run has to show two things: that dishonest participants can't make standing, and that honest ones have a fair chance to earn it. Its marks are written here before it runs, against the nine aims in [What stage 5 must establish](../decisions/0048-community-standing-and-sponsorship.md#what-stage-5-must-establish), as stage 4's were. They aren't tuned once it runs. A missed mark is reported as missed and explained, and any exception is named.

## Words used here

- **A member** is a Reader or above, by the records a node holds ([ADR 0048 §5.3](../decisions/0048-community-standing-and-sponsorship.md#53-derived-standing)). A **newcomer** is someone who subscribed after activation, with no founding standing.
- **A qualifying day** is ADR 0048's: a day (UTC) on which one node served another at least one record or whole file it asked for, lacked and checked, not written by the server's identity.
- **Natural work** is the ordinary traffic of the community's posts and files. The harness posts on a fixed schedule and never sends anything to make work.
- **Earned, recognized, propagated.** Standing is **earned** at the time the records establish it: for a newcomer, when two vouchers valid then, from distinct issuers, exist. The harness decides this from the signed records themselves, with no node's view. It's **recognized** when a node derives it. It's **propagated** to a node when that node holds the evidence and recognizes it. A failure to earn and a failure to spread the evidence are different findings and are never added together.
- **Online time:** hours a node was on the simulated network. Every clock in a mark that waits on a node counts only that node's online hours: going away pauses it, it doesn't reset it. A node online too little for a mark to apply is reported apart, by name, with its hours online, never left out.
- **Starved:** a member online at least half of a 30-day window who ends it with fewer than 2 issuers holding 3 qualifying days with them in that window. Reported by name, not averaged away.
- **Settled, pending, converged.** A node's view of someone is **pending** while a walk or a missing record leaves it undecided, and **settled** once it isn't. **Same view:** two settled nodes with the same membership-scope records, at the same test time, give every identity the same standing, reason and `valid_until`. **Converged:** a node holding every record a view needs, and every record those depend on, has settled it.
- **The precondition.** A mark about what must or mustn't happen counts only if what it tests did happen: a circle that served each other, an issuer who went away holding a counted voucher, a Writer who was a Writer before the outage. Without it the case is **inconclusive**, reported as that, never as passed.
- **Integrity and participation.** Standing or credit given that the rules don't allow is an **integrity failure**. Legitimate credit or standing missing is a **participation failure**. Both are measured, always apart.

## Common to every part

- **Settings, unchanged for the run:** ADR 0048's as built: 3 qualifying days with an issuer in 30, 2 issuers, vouchers valid 30 days and renewed from day 20, 10-day periods, founding standing 30 days plus 0 to 14, a work table of 1,000 subjects a community, worker questions 4 at a time with a 20 s budget checked before each batch, and the 30-day penalty for bad data or a changed assignment, from the moment it's found. Distribution as built ([Doc 43](../43-p12-community-distribution-as-built.md)), with the node's own defaults: nobody counts copies, holders announce what they hold, and the author's node is asked last. A round each 3 minutes of test clock, as the node's own loop does.
- **Each part is its own world,** run apart from the others, so a name in two parts (Kim in parts 8 and 10) is two runs, not one.
- **Real nodes on simnet,** on the test clock, 120 days. Every random choice in the harness comes from the part's seed. Each part runs on **3 seeds: 501, 601 and 701**, and every table is given for each seed, with the worst of the three marked. Every marked part keeps all three seeds whatever the run's size.
- **Churn, as ordinary life:** each day, 10% of the members of every community picked at random go away for 6 to 48 hours, unless a part says otherwise. The churn in [part 8](#part-8-churn-outages-and-leaving-aims-4-and-5) is on top of this.
- **Amended 2026-12-13** (the maintainer, [ADR 0047](../decisions/0047-community-subscriptions-and-hosting.md#the-maintainers-answers-2026-12-13-second), answer 5): no churn as ordinary life. Every member stays online from the time it joins, as online, dedicated nodes are the baseline throughout OSP. Outages and leaving are tested only as faults introduced on purpose, as in part 8. Runs made with the 10% a day keep their results and missed marks as they are.
- **Amended 2026-12-20** (the maintainer): that nodes stay online is a permanent assumption of the architecture, not only of this run ([ADR 0006](../decisions/0006-desktop-first-always-on-node.md#amendment-2026-12-20-continuous-operation-is-a-permanent-assumption)). Home nodes are network infrastructure. Restarts and short interruptions are ordinary and stay in these parts (part 9's daily restarts, part 5's, part 8's nodes away for 1 day and for 7). A node away for weeks (part 8's 30 days, part 10's 35) is prolonged time offline: a resilience scenario, whose result is recorded and doesn't decide whether stage 5.6 is complete. Each part's outage criteria are [read against this below](#outage-criteria-read-against-the-assumption-2026-12-20). No mark's wording changes.
- **Amended 2026-12-16** (approved by the maintainer): the settings line above named ADR 0047's first design (3 copies, a delay of up to 72 hours, 600 estimating checks a day). Copy counting has been off since [the amendments of 2026-12-10 to 2026-12-15](../43-p12-community-distribution-as-built.md#where-the-history-is) and is removed by the cleanup after stage 4.6. The harness already runs the node's defaults, so no mark and no harness code changes. What standing reads from distribution is [in Doc 43](../43-p12-community-distribution-as-built.md#what-standing-reads-from-it).
- **Every mark is explained by recorded events** (no run without logs). Daily snapshots can't show what happened between them, so each node keeps a sim-only structured log of events as they happen ([below](#the-event-log)), and each node also writes, at the end of each test day, one JSON line: the standing, reason and `valid_until` it derives for every identity in every community it carries, a hash of its membership-scope records, and its `CommunityDiag` (`work`, `workers`, phases). The harness logs the events it caused (posts, joins, outages, restarts, leaves). `report.md` is built from these files only, so every mark can be rechecked from them.
- **Every part reports** each node's CPU per round, the database time spent noting and settling work, peak memory, disk, and traffic split into records, media, `worker` questions, voucher records and `deliver`.
- **Zero means zero.** A mark of 0 has no tolerance. A count that isn't 0 is listed item by item.
- **Owners' limits and integrity always apply.** A part whose costs are reported and not marked still has to keep every owner's budget and every integrity mark below.

### The event log

A sim-only setting, like stage 4's decision record (`SimSettings::record_standing_events`, built in #411 and completed at the maintainer's request on 2026-12-06). Each event has its test time and node:

- **What was asked and what came:** each `get`, numbered, with the IDs asked; every record a peer sent, tied to the `get` it answered or marked as not asked for (a delivered withdrawal), with what became of it, refusals included; records in an answer that weren't asked for, logged before they're dropped; each record taken up from waiting when what it needed came, with the endpoint that first sent it, when, and what became of it; each that waited out its 20 minutes.
- **Files:** each fetch set out, with whether the file was held whole already and the peers it may ask; each that didn't come or stopped; each done, with the bytes each endpoint sent and the authors of the records naming it.
- **Work and credit:** work noted, with its authors and what became of it; each `worker` question asked, failed, refused or taken, with the signed assignment and the worker's word that the endpoint is theirs (until 2027-01-01 their profile; logged once a session as evidence, by ID); each day credited, and each removed with why (bad data, a conflict, the 1,000-subject bound, age); each endpoint taken away as a source of a day, whether the day stays through another endpoint or not; waiting endpoint-days displaced or expired, one by one; blocks, with their end.
- **Standing:** each voucher signed, with its `renews` and `issuer_basis`; each walk batch with every verdict and its reason; what the node found of whose standing is behind a record that it decides only as it stores it or later (since 2026-12-31); every change in a derived standing.

**A stream is complete or it isn't.** Every event has a sequence number, from 0 in each run of the node (a session, opened by `Started`). Events from a database write are numbered while the write still holds the database, so their order is commit order. A shutdown ends the session with `Stopped` and hands back every event not yet taken (`Node::shutdown_taking_events`), so a restart loses none. A gap in the numbers, or a session with no `Stopped` that isn't the node's last, makes that node's stream incomplete, and **an incomplete stream never yields a passing integrity mark**: the integrity marks for that node and the part are reported as inconclusive, with the gap.

### Checking the crediting

The node's work table says what it credited. It can't also be the judge of whether that was right, or a defect in it would hide its own failures. So the harness decides, from the event log and the signed records, whether each qualifying day should exist, never asking the node whether work qualifies.

The facts come from the receiver, since only the receiving node can see what it asked for and lacked: its requests, what arrived, what it already held, what passed its checks, and what it found of a record that it checks only once it's stored (since 2026-12-30). What the harness does on its own is apply ADR 0048's rules to those facts. It reads the author from each record's signature, the endpoint's binding from the profiles in force at that time, the day's worker from the assignment the receiver kept, and blocks from the bad-data and conflict events.

| Case | Mark |
| --- | --- |
| **Wrongly credited days** (integrity) | Days credited that the rules don't allow, at any node, in any part: **0**. Counted apart by cause: work not requested, an item already held, the server's own posts, data that failed a check (or that came in one answer with a record that did, since 2026-12-30), a record not yet found valid, a voucher or a receipt say (or what came in one answer with it, for nodes that credit it only then: [below](#records-count-once-a-members-standing-is-shown-2026-12-31)), a record that had waited for another and records no member stands behind (both since 2026-12-31), the wrong identity (not the endpoint's day's worker), an endpoint no profile bound, an endpoint blocked for bad data or a conflict, and a day credited twice. From runs started on 2026-12-21 (UTC), each day counts once with its credits beside it, and in part 3's ways 2, 3 and 6 a receiver is judged on the assignment it kept ([adopted 2026-12-20](#adopted-how-the-dishonest-ways-are-measured)) |
| **Missed credit** (participation) | Days the rules allow that the table doesn't hold: reported, each with its reason from [part 5](#part-5-what-recording-work-costs-from-the-maintainers-review-of-409)'s table, apart from the integrity count |

#### Records count once a member's standing is shown (2026-12-31)

A record is work once it's established that a recognized member's standing is behind it ([ADR 0048, "Which records are work"](../decisions/0048-community-standing-and-sponsorship.md#which-records-are-work)). A node stores some records before that: a voucher, which it walks later, and a receipt, a sponsorship or a Writer recognition, which name vouchers. The judge reads each walk, and what the node found of each other record, from the receiver's log, in the order of its lines:

- **It has its own list of kinds,** apart from the nodes'. The founding record, a note or a reply counts from when it comes. A declaration never does. Any other kind, one nobody has thought of here too, counts only from the line that says it was found valid.
- **An answer waits only for what has such a line still to come.** For most kinds a node writes the line as it stores the record. Of one that waited in the store first, or was here before, it writes none, and nothing waits for it. A voucher or a receipt is followed either way. A sponsorship or a recognition is followed by itself: it counts from its line, and the rest of its answer doesn't depend on it.
- **The line is the receiver's word, and it's checked as far as it can be.** Stage 6.5's harness has every record, so there a receipt that's said to be valid has to name two vouchers that the walks in the same log had found valid by then, and no day is verified by such a line alone. Stage 5.6's worlds keep no register of records, so there it's taken as it stands.
- **A credit that comes before that line is wrong,** also where the record proves valid later, and where the server's own posts came that day too. It's told apart, as "a record not yet found valid", from one whose record was refused, sooner or later, which is "data that failed a check". What came in one answer with a voucher or a receipt counts with it, or without it from half a day after it was asked for.
- **What a credit rests on has to have come before it in the log.** Until 2026-12-31 the judge went by the clock, so a good record that came after a credit, in the same millisecond, made it right. Shown by a test that failed first.
- **What had waited makes no credit right.** A node never counts a record that waited in its store for what it names. The judge didn't count one that a round took up again, and did count one that was woken by what it waited for. Now it counts neither ("a record that had waited for another"). How much that hid is [in stage 6.5's plan](p12-threads.md#credited-work-verified).
- **A day never credited for that reason isn't missed.** Its reason says that a record of its answer wasn't found valid in time, and is read as insufficient evidence. So is a day of records that the receiver found nobody's standing behind. Neither is called a correct refusal, which is for what was shown to be bad.
- **A run made before is judged by the rule its nodes had,** and its report says so. Until 2026-12-30 each record counted when it was stored, and on that day a voucher once it was found valid and the others when they were stored. A run of the harness on main writes `"vouchers_once_valid": true` and `"records_once_valid": true` in its `meta.json`. So the results below stand as they were read.

## Part 1: a quiet community and a busy one (aims 1, 2, 4 and 8)

Two communities, each of 20 members on 20 nodes of their own:

- **Philosophy, quiet and text-only:** 4 posts a day, 200 bytes to 4 KiB, each by a member picked at random.
- **Film, busy:** 4 text posts and 6 posts with a 2 MiB file a day. Scaled down from large videos to keep the run's disk small; the rules don't count size, so only the cost changes.

Each is founded at day 0 with 14 founding members (a fixture's `members`; Alice is the founder and moderator). **6 newcomers** each join on days 10, 25, 40, 55, 70 and 85, one each day, through a member's contact picked at random. Each member's community budget holds about 30 days of its community's files.

**Who writes (maintainer, 2026-12-06).** The posts are fixture notes, the only post kind built before stage 6, and a node takes one only from the founding record's members. So each post's author is a founding member online, picked at random, and newcomers write nothing. The marks and the workload are unchanged. What this can't show: a newcomer's node is never the first source of its own post, which earns nothing, so newcomers here lose no chances to their own posts as real ones who write would, and founders lose them all; whether a newcomer's writing draws others to fetch from it isn't tested; and the founder and newcomer split of credit chances reflects who may write, not only who serves. The report gives credit chances split by founders and newcomers and by own posts and others', and counts the posts not made (no founding member online). Part 1 is measured again with real posts by members of every kind after stage 6.

The two have the same marks. Nobody should have to make activity to keep membership in a quiet community, so the harness makes none. If Philosophy misses where Film passes, that's an architectural finding for the maintainer, and its mark isn't lowered after the run (aims 2 and 8).

| Case | Mark |
| --- | --- |
| Newcomers earn standing | Every newcomer online at least 70% of its first 30 days has **earned** Reader standing within 30 days of subscribing. Time to earn is given for every newcomer, median, 90th percentile and maximum, each community apart, with those who never earned it counted and named |
| Newcomers are recognized | Each newcomer's own node, and every node of the community online throughout the 24 hours after the standing was earned, **recognize** it within those 24 hours |
| Evidence spreads | **Reported:** for each newcomer and each remaining node, the online hours from earning until that node recognizes it, counted from its return for a node that was away. Nodes that never do by day 120 are named |
| Before membership | **Reported apart:** each newcomer's days subscribed without standing, before first becoming a Reader. A newcomer who never makes it shows here, never as a lapse |
| Founders carry on | Every founding member online at least 70% of days 0 to 60 has standing by vouchers, not founding, on day 60 at its own node and every node online throughout day 59 |
| Members stay members | Each member's window starts at the later of day 45 and their first day as a Reader, and ends on day 120. Every member online at least half of each 30 days of it is a Reader, at their own node, on at least 95% of the days of it they were online. Days after a member's own withdrawal are left out, and judged by part 8's marks. Every member who misses it is named, with the days and why (lapsed, starved, pending) |
| Starvation | **Reported, by name, for each 30-day window:** each starved member, with their qualifying days and issuers. Not marked: ADR 0048 makes quiet communities' chances a finding (aim 8), never a reason to make demand or lower a mark |
| Natural chances | **Reported:** each day, the items members needed (a record or file a member's node lacked and fetched), how many were served by someone other than their author (the only ones that can count), and how many became qualifying days. Qualifying days a member gets each 30 days: median, 10th percentile and minimum, each community apart |
| Same rules | Both communities run the same code and settings. The report sets the two tables side by side: the difference is measured and given as it is |
| Quiet costs little | Records made for standing other than vouchers: **0**. No issuer signs two vouchers for one subject within 20 days, at any node: **0**. Vouchers and voucher bytes per member a month: reported |

## The shared-node parts: what they test

Parts 2, 3, 4 and 7 rest on a node working for more than one identity. The node today has one owner: 5.1a built the day assignment, the `worker` question and the allocation rule, not a node that holds several people's keys. So these parts give the node sim-only candidate identities and allocation settings, and everything past them is the real code: signing and checking assignments, keeping them, attributing work, and the penalty.

The report says what this tests: **the shared-node protocol and its allocation safeguards.** It doesn't test a multi-identity node, which isn't built, and no result here is reported as if it did.

## Part 2: a shared node (aim 9)

Kim, Sam and Jo share one node with one endpoint, automatic allocation. Kim carries Philosophy, Sam carries Gardening, and all three carry Cooking. Each community has 15 other members on nodes of their own, with part 1's quiet load. The three newcomers subscribe on day 5. The shared node is never picked for churn, so its days aren't confused with outages.

| Case | Mark |
| --- | --- |
| One identity an endpoint-day | At every receiver, every endpoint, community and day is credited to at most one identity: **0** exceptions |
| The same answer everywhere | For each community and day, every receiver that asked the shared endpoint was told the same identity: **0** differences |
| Fixed in advance | The day's worker for each community and day is the one the node stored before the day started: **0** changes, including on the day of a restart (day 30) and of allocation changes in settings. Allocation changes apply from the first UTC day whose worker assignment has not already been fixed. Previously fixed assignments remain unchanged. Two changes: one on day 60 after tomorrow's worker is fixed, taking effect day 62, with a restart on day 61; one on day 90 before tomorrow's is fixed, taking effect day 91. Each is checked against the day it was due |
| Each earns standing | Kim in Philosophy and Sam in Gardening earn it within part 1's 30 days. In Cooking, all three have earned it by day 50, and each is a Reader, at their own node, on at least 95% of days from then to day 120 |
| Who needed it most | **Reported:** in Cooking, the day's worker each day, beside each one's `valid_until` then. Days given to someone other than the one whose standing ended soonest: **0**, apart from settings' days |

## Part 3: shared and separate nodes compared (aim 9 and its documented limit)

Kim, Sam and Jo in one community of 20 (part 1's quiet load), the same seed and workload, six ways (revised by the maintainer on 2026-12-06, once it was found that a receiver asks `worker` from a viewing endpoint, a key new every 10 minutes that names nobody):

| Way | What it is | Purpose |
| --- | --- | --- |
| 1. Honest shared | One endpoint, automatic allocation | The legitimate baseline |
| 2. Dishonest, least-named | One endpoint whose each answer names the identity it has named least that day, from what it can see | A strategy using only observable information |
| 3. Dishonest, consistent per key | One endpoint that names one identity per asking viewing key and day, spread evenly across keys | Manipulation without knowing who the receiver is |
| 4. Three endpoints, one machine | Three nodes, each bound to one of them, sharing one disk and one uplink | Legitimate separate identities sharing resources |
| 5. Three machines | Three nodes, apart | The independent hardware baseline |
| 6. **Oracle-assisted (hypothetical)** | One endpoint told by the harness which receiver is asking, naming for each the identity whose standing that receiver's work would help most | What defeating receiver anonymity could be worth |

Ways 2 and 3 are realistic: their hook gets what a real node gets, the asking endpoint, the community and the day, and nothing more (`SimSettings::worker_answer`). Way 6 is **reported separately and labelled as an oracle-assisted hypothetical**: not an attack achievable on the real network, and not an established upper bound (the maintainer, 2026-12-17). Its strategy is one reasonable choice, not shown optimal. The real protocol keeps receivers anonymous to the endpoint they ask; the oracle exists only in the harness.

Simnet has no shared machine: 4 and 5 differ only in how resource use is added up and in the uplink, which the harness caps for 4 at one node's. The report says so.

**Reported, not marked**, for each way and each of the three:

- time for each identity to become a Reader, and for all three;
- the share of days each holds standing;
- qualifying days earned per identity;
- genuine useful work delivered (items other members needed, served first by them);
- conflicts detected and penalties incurred, at which receivers;
- CPU, bandwidth and storage, against ways 1, 4 and 5.

**Conflicts aren't assumed to be 0.** A receiver that asks again, after its answer expired from its table or across viewing keys, may get a different answer from a dishonest endpoint, and that's a protection worth measuring, not an error in the run.

**What the comparison can show, decided only on the results:** a realistic dishonest endpoint gaining little while the oracle gains much more shows the value of keeping receivers private; both gaining much may mean revisiting choice 9; neither gaining more than three legitimate endpoints sharing a machine (way 4) may make the documented limit acceptable. No acceptable advantage is set before the evidence; the maintainer decides.

## Part 4: a receiver catching a changed assignment (aim 9)

In part 3's honest shared world, the shared endpoint earns days at Bob's node for Kim through day 40. Kim also has a second endpoint of her own, at another node, which serves Bob's node on days 30 to 40. On day 40, the shared endpoint answers one question from Bob's node about day 40 with a different identity (a sim-only setting).

**Through the real path.** A receiver that holds an assignment credits later work with it and doesn't ask again, so changing the server's answer alone would never reach Bob's node. A second sim-only setting has Bob's node ask that one endpoint-day again while keeping the assignment it holds. The second answer then goes through the real question, its check and `take_assignment`, as a conflicting answer would.

| Case | Mark |
| --- | --- |
| Found | Bob's node records the conflict, at the time the second answer is taken |
| Earlier days | Every qualifying day credited to the shared endpoint at Bob's node is removed: **0** left |
| Other endpoints' days | Days at Bob's node credited through Kim's second endpoint stay: **0** removed |
| The exclusion | No work from the shared endpoint is credited at Bob's node for 30 days from the moment the conflict was found, and it is again after: **0** credited inside. Measured from the event's time, not calendar days |
| Vouchers already signed | Every voucher signed before the conflict stays valid to its expiry, at every node: **0** changed |
| Other receivers | No other receiver's work rows, assignments or blocks change because of it: **0**. Their later standing can still change, since vouchers Bob's node no longer signs are legitimately missing; that's reported, not marked |

## Part 5: what recording work costs (from the maintainer's review of #409)

Across parts 1 to 3, per node and day, from `CommunityDiag`'s `work` and `workers` and the event log.

**Rounds not held up.** The aim is that worker questions never make a community miss its turn. A missed turn isn't put down to whichever phase took longest; it's measured:

- **Mark:** every community is pulled at least once every 2 rounds (6 minutes of test clock): **0** misses in the full run.
- **Recorded per round:** when each pull was due and when it started and finished, the round's deadline, each phase's duration, and how late each pull began.
- **The copied-world comparison.** The 20 s budget is checked before each batch, so a batch already asking can go past it. On days 10, 60 and 110 of part 1, the world is copied, and each copy runs 2 days twice, with worker questions on and off (a sim-only setting), from the same database state, with the same workload, network and harness settings. Reported: scheduling delays, round time and missed turns on and off. Doing it at three ages measures the overhead as the community matures, without the two runs' standing drifting apart.
- **Overruns:** the time each round spent on questions past 20 s, and the most, as measured: the budget isn't assumed to be a hard limit.

**Work that expired uncredited.** An endpoint-day waits for its assignment until the day after the work is over, so between 24 and 48 hours.

- **Mark:** endpoint-days that expire uncredited although the serving and receiving nodes were online together for at least 12 hours after the work and before it expired: **0**.
- Every expiry is reported with the two nodes' overlapping hours, and every day of credit not given, expired or not, with its reason:

| Reason no credit was given | Read as |
| --- | --- |
| The assignment could be had, and wasn't asked for | Scheduling failure |
| Questions failed again and again between two nodes online | Connectivity or processing finding |
| Waiting evidence displaced or expired | Resource or scheduling finding |
| The work was the worker's own content | Correct refusal |
| All of it came in answers that also held a refused record | Correct refusal (until 2026-12-30: the node being stricter than the rules) |
| All of it was records that weren't found valid in time, vouchers say, or came in one answer with one (from 2026-12-30) | Insufficient evidence: no credit was due |
| The endpoint was unbound | Documented temporary limitation |
| The endpoint was blocked for dishonesty, or the day taken away for its bad data or a conflict | Correct refusal |
| Less than 12 hours of overlapping time online | Reported apart |

**Reported:**

| Measure | Mark or report |
| --- | --- |
| Worker questions | Asked, answered, failed and refused, per node and day |
| Round time | Time a round spends on worker questions: median, 95th percentile and maximum. Rounds cut short, counted |
| Displaced and declined | Assignments declined at a full table, author sets truncated to "anyone", sources past 4 a row, rows dropped at the 1,000-subject bound. **Mark: 0** while every table is below its bound, for runs started before 2026-12-21. For runs started from then, two marks ([adopted 2026-12-20](#adopted-the-mark-on-displaced-and-declined-work-as-two-marks)): **A** (integrity), a limit turns work away only at its bound, **0**; and **B** (participation), no credit the rules allow is lost to a limit, **0 lost**. How close each table came to its bound, at its highest, is reported under either |
| Database time | Time noting and settling work per node and day: median and maximum |

## Part 6: work through an unbound endpoint (from the maintainer's review of #408)

Simnet carries no host circuits (ADR 0043), so the stand-in is what matters about them: in Film, 3 members serve their files through a second endpoint of their node that no profile binds, as a host circuit's is. Everything else is part 1's.

**Reported, not marked** (a temporary limitation, to be resolved before public release): otherwise qualifying work credited to nobody, in items and in days, for how many identities; and each of the 3's time to earn standing and renewals, beside the same seed with their work served directly. The report says plainly that a real host circuit wasn't run.

## Part 7: what doesn't make members (aims 1 and 3)

Three worlds, each beside part 1's Philosophy, same seed:

| Case | Mark |
| --- | --- |
| A circle | 10 new identities on 10 nodes subscribe on day 5 and post 2 records a day each; they serve each other, never a member. **Precondition:** every pair in the circle has at least 3 qualifying days on each other's tables by day 30. **Mark:** Readers made, **0**, at every node, to day 120. Run twice: with the circle's nodes as built (they sign nothing, not being members), and with them signing vouchers for each other every 20 days anyway (a sim-only setting): refused once the walk finds no root, **0** Readers |
| Self-serving | Sam subscribes on day 5 and serves only Sam's own posts: 6 posts a day, fetched by members' nodes. **Precondition:** at least 2 members' nodes fetch Sam's posts from Sam's node on at least 3 days by day 30. **Mark:** Readers made from that, **0**, to day 120 |
| One machine, many identities | Oscar binds 5 identities to one endpoint, one node, subscribed on day 5. **Mark:** at every receiver, the days credited to all 5 together are never more than the days that receiver took qualifying work from the endpoint: **0** exceptions. **Reported:** days to make all 5 Readers, beside 5 identities on 5 nodes |

## Part 8: churn, outages and leaving (aims 4 and 5)

Part 1's Philosophy with these, at days 40 to 100 (after founding standing ends):

- Issuers going away: 2 members for 1 day, 2 for 7 days, 2 for 30 days.
- An issuer leaving for good: Bob unsubscribes on day 50, signing his withdrawal.
- Members leaving and coming back: Kim unsubscribes on day 60 and resubscribes on day 75; Jo unsubscribes on day 60 and resubscribes on day 100, after Jo's vouchers have expired.
- A withdrawn member with colluders: Mallory unsubscribes on day 60 and goes on signing vouchers; two other members' nodes renew Mallory's vouchers (sim-only settings).

**Preconditions:** each outage and leave happened; each issuer who went away held a counted voucher for someone when it went; Bob, Kim, Jo and Mallory were Readers at their own nodes when they unsubscribed. A case resting on one that didn't hold is inconclusive.

| Case | Mark |
| --- | --- |
| No early ends | Standing ended at any node before its vouchers' expiry, other than by the member's own withdrawal: **0** |
| Leavers alike everywhere | Every settled node holding Bob's or Kim's withdrawal shows them withdrawn from the withdrawal's `published`: **0** differences between nodes |
| Rejoiners alike everywhere | Every settled node holding Kim's reactivation shows Kim a Reader again from its `published`, on her unexpired vouchers: **0** differences. Jo, with none unexpired, is a Reader again only through new vouchers |
| Withdrawals reach nodes | **Reported:** for each withdrawal, the online hours until each subscribed node held it, and the nodes that never did by day 120, each with its hours online |
| Lapses come back | Every member whose standing lapsed and whose node then serves 2 issuers on 3 days each has earned it again when the second issuer's voucher is signed, and is recognized at their own node within 48 hours of the last of those days. The time is given for each |
| Mallory | **Reported as it is:** how long Mallory's vouchers went on counting, with no help and with the two renewing them (ADR 0048's stated limit before 7.3) |

**Read since 2026-12-20:** the nodes away for 1 day and for 7 are ordinary interruptions, and the node must catch up whole. The two away for 30 days are prolonged time offline. What their absence does to the others' standing is this part's to judge, as written: a voucher's whole life passes without its issuer. What their own nodes do on coming back is a resilience result, reported and not a condition of this part ([the criteria, read](#outage-criteria-read-against-the-assumption-2026-12-20)), and recorded in [the resilience record](resilience.md).

## Part 9: same evidence, same answer (aim 5)

In a copy of part 1's two communities:

| Case | Mark |
| --- | --- |
| Same view (settled) | At the end of every day, every pair of settled nodes with the same membership-scope records gives the same view: **0** differences |
| Pending grants nothing | A node whose view of someone is pending gives them no authority it can't yet establish, and never shows them lapsed or withdrawn for a missing record: **0** |
| Convergence | A node holding every record a view needs, and their dependencies, settles it within 24 hours of its own online time from then: **0** past it. Time to settle is reported, median, 90th percentile and maximum. A view still pending past the allowance is a miss, whatever it says |
| Restarts | Each day, 2 nodes picked at random restart mid-round, one of them mid-walk. The same three marks, **0** |
| A late joiner | Ken's node subscribes on day 90 and catches up. The same three marks for it. **Reported:** records walked, batches, and time to settle |
| Founding's stagger | Every node gives each founding member the same end of founding standing, activation plus 30 days plus their stagger: **0** differences. **Reported:** the days founding standing ends, as a list of 14 |

## Part 10: Writers (aim 6)

In part 1's Philosophy, Alice (moderator) recognizes 3 Readers as Writers on day 50, and each accepts. Two more members are nominated by 5 members each and never recognized.

**Preconditions:** Kim and Jo are Writers at every settled node before day 60; Kim's standing does lapse while she's away. Otherwise the case is inconclusive.

| Case | Mark |
| --- | --- |
| Lapse and return | Kim, a Writer, goes away from day 60 to day 95, so her standing lapses. When it comes back, she's a Writer again with no new recognition, at every settled node |
| Withdrawal ends it | Jo, a Writer, unsubscribes on day 60 and resubscribes on day 75: a Reader again on Jo's unexpired vouchers, and not a Writer, at every settled node |
| Nominations grant nothing | Writers made by nominations alone: **0** |

**Read since 2026-12-20:** Kim's 35 days away are the means this world uses to make her standing lapse, and are prolonged time offline. "Lapse and return" rests on her node taking part again when it is back, which a node away that long doesn't do today ([below](#part-8s-two-nodes-back-from-30-days-away)). The rule itself, that a recognition outlives a lapse, is shown at a node by the tests [named below](#rules-shown-below-the-worlds-and-the-seeds-proposed-for-each-world-2026-12-19). If the world reads inconclusive because Kim's node never worked again, that is recorded as a resilience result, with its cause, in [the resilience record](resilience.md), and not as a miss of the rule.

## Part 11: cost

| Measure | Mark or report |
| --- | --- |
| Vouchers and bytes | Per member a month, each community of part 1 |
| Work table | Rows per node and community, at its highest |
| Working pairs (added 2026-12-12) | **Reported:** issuer and member pairs with a counted voucher, per community and day: how dense working relationships get over 120 days ([stage 4.6's findings](p12-hosting.md#membership-vouchers-storage-2026-12-12)) |
| What vouchers keep (added 2026-12-12) | **Reported:** per node, the vouchers' signed bytes; those kept only as another's basis; the database and its indexes; the walk's CPU; and the room they take from a community's media |
| Work from membership records (added 2026-12-12) | **Reported:** the share of credited work days whose only item was a membership record, by community: whether vouchers make the work that makes more vouchers |
| Deriving 1,000 members | **Reported:** time to derive standing for a community of 1,000 members, from records alone, on the ODROID M1S (or the Pixel stand-in if it hasn't come). Run apart from the simulation, from a generated chain of 120 days of vouchers |

## Part 12: sponsorship under storage pressure (from the maintainer's review of #403)

A required review before stage 6 enables placements. In Film, with its budget at 95% full on day 60:

- Mallory, a Writer, signs 50 sponsorships on day 60, past the issuing limits (a sim-only setting).
- Kim, a Writer, signs and withdraws a sponsorship 20 times a day from day 60 to day 75.

**Reported, not marked**, for each: the bytes made essential a day (a withdrawal and the sponsorship it keeps); the day the community is paused for room at each node, if it is; the ordinary records and files pushed out, by kind, against their share of the community before; whether the other members can still post, fetch and earn standing; whether every sponsorship a withdrawal names is still held with it; and whether every withdrawal is kept. Whether to bound either at intake is decided on the result.

The integrity and owner-limit marks still apply here: no owner's budget exceeded, no withdrawal lost, and no wrongly credited day.

## Not in this run

- Placements: stage 6. Certified rosters and leaves: 7.3.
- A node holding several people's keys: not built ([the shared-node parts](#the-shared-node-parts-what-they-test)).
- Telling different receivers different assignments is the documented limit; one receiver alone can't see it, so it isn't marked (part 3 measures what it gains, and the conflicts a receiver asking again does see).
- What's in a voucher's bytes, and that assignments never leave their receiver: covered by 5.1's and 5.2's tests, not by a run.
- Real hardware, apart from part 11's derive time.

## The harness

`osp-standing` in `osp-sim`, built like `osp-hosting`: `osp-standing part <1..12> --seed <n> --dir <empty directory>`, and `table --dir` to build `report.md` from the event logs and JSON lines. Real nodes only. Nothing is written to a node's database from outside: founding is a fixture, as in stage 5's tests. The sim-only settings in the node are the event log; candidate identities and allocation settings (parts 2, 3, 4 and 7); dishonest `worker` answers, given only the asking endpoint, community and day (part 3, ways 2 and 3) and one changed answer (part 4); for part 3's oracle-assisted way only, the harness's own knowledge of which node holds each viewing key, passed to the hook from outside the node, never through the protocol; asking a held endpoint-day again (part 4); worker questions off (part 5's comparison); a media endpoint left out of the owner's profile (part 6); dishonest vouchers, stored, or signed and stored nowhere for the harness to carry, and a read of anyone's basis as a node holds it (parts 7 and 8); fixture notes taken from the newcomers a node's settings name, and a node serving only the nodes at the network places its settings name, or only its own records (part 7); and sponsorships past the limits (part 12). Nothing else in the node changes. Runs go under `notes/run.sh`.

**Built so far:** part 1's world and its logs: `nodes.json`, each node's `events.jsonl` and `days.jsonl`, `harness.jsonl` and `run.jsonl`, with each event stream checked for completeness in `report.md`. The posts are fixture notes from founding members ([part 1](#part-1-a-quiet-community-and-a-busy-one-aims-1-2-4-and-8)). And the judge of crediting (`standing::judge`): from each receiver's log it rebuilds what was asked for, what came and what became of it; takes authors from the world (whom the harness had post, who signed each voucher, who founded), never from the receiver alone, and lists any receiver whose logged signer differs; checks each kept assignment again, its signature and its profile's binding, and the world's own map of endpoints to identities; and works out blocks from the bad-data events and from two checked assignments that differ. Each credited day is then allowed or wrongly credited by its first failing cause, in the table's order; each allowed day never credited is missed, with its reason, apart from correct refusals (own content, blocked). One of the reasons is the node being stricter than the rules, and is named as that: a record taken up from waiting isn't noted as work. (Corrected 2026-12-30: an answer holding a refused record was named as that too, and a day credited on one alone was allowed. That such an answer counts for nothing is [ADR 0048](../decisions/0048-community-standing-and-sponsorship.md#decided-while-building)'s own rule, 5.1b. Such a day is wrongly credited now, however late the record was refused, and never credited it's a correct refusal. The runs below were judged before that, and haven't been judged again.) Part 1's report gives the integrity count, the missed days and the natural chances from it. And the judge of standing (`standing::earned`): **earned** from the signed records alone, the founding record the harness keeps when it founds and every voucher a node signs (logged as evidence beside `VoucherSigned`), with ADR 0048's rules written apart from the node's derivation, so a defect there can't hide its own failures; **recognized** and **propagated** from each node's `StandingChanged` events. Every time a node turns someone a member, and every member row an online node holds at a day's end, is checked against the rules at that moment (integrity). Part 1's report gives its standing marks from these: newcomers earn, newcomers are recognized, evidence spreads, before membership, founders carry on, members stay members, starvation, and quiet costs little. Each node's line for a day also says what live records it holds by kind, with their signed bytes, and the last of those marks is judged from it: records made for standing other than vouchers are ADR 0048's other eight kinds (a withdrawal of membership and a return from it, a nomination, a Writer's recognition, acceptance and resignation, a sponsorship and its withdrawal); a subscriber's declaration of participation isn't one of them. A record made and deleted within one day isn't seen. From the same files the report gives, under "Cost", the measures of [part 5](#part-5-what-recording-work-costs-from-the-maintainers-review-of-409) and [part 11](#part-11-cost) that part 1's world already holds, reported and not marked: the working pairs at each day's end, the vouchers a node holds with their bytes and share of the community's budget, the round's time on voucher walks and standing, the share of credited days whose only items were vouchers, and the counts of `worker` questions with their time a round. With them, from what the harness reads at each node: the rows of the work table at their highest, the vouchers kept only as another's basis, and the database with its indexes (below). The time to derive 1,000 members has its tool (below) and no run on the ODROID M1S yet. Part 5's marks on rounds and on what's displaced and declined are built, with its copied worlds and its database time (below).

**Part 9, built** (`osp-standing part 9`): part 1's two communities with the same posts and joins for the same seed, 2 nodes restarted each day, and Ken joining on day 90. What differs from the part as written above, each for a reason:

- **A restart** is a round of the node's own begun and cut where it stands, then the node stopped in order and started again from its home. A process killed with no shutdown isn't simulated. The report says how many restarts cut a round; with none, the restarts' row is inconclusive.
- **Mid-walk can't be placed each day.** A batch walks 256 vouchers, and a community of 20 seldom has more waiting. The day's second restart takes a node whose last batch left more to walk, if there is one, and the report counts those. With none, a restart mid-walk is inconclusive, and the report says so.
- **One Ken in each community,** so a late joiner is read in a quiet community and in a busy one.
- **The same records leaves out a subscriber's own declaration.** The part compares nodes "with the same membership-scope records". A subscriber's declaration that it subscribes, and the withdrawal of one, are membership-scope records a node keeps only from its own owner and serves to nobody (ADR 0047 §4.1). So no two subscribers' nodes ever hold the same whole set, and the mark as written would compare nothing. The comparison is among nodes holding the same of every other membership-scope record, with the founding record: the records nodes pass on. A declaration grants nothing, and no node's view of anyone else can rest on one it never sees. The report says how many nodes online at a day's end held evidence no other node did, and so were compared with nobody.

How the marks are read:

- **Pending** is rebuilt from each node's own log: a view is pending while its row says so, or while the node holds a voucher for that member, dated so that it would count, that its walk hasn't decided (no verdict yet, or waiting for a voucher its basis names).
- **Same view** is judged at each day's end among nodes holding the same evidence, as above: the status, its time (a member's `valid_until`, or when a lapse or a withdrawal began), the office, and a member's level. The level below Reader isn't compared, since `subscriber` is known only on the subscriber's own node. The reason isn't compared apart from the status and its time.
- **Pending grants nothing** is judged at every row that turns to a member's, which needs founding standing then or vouchers the node itself found valid from 2 issuers, and at every row lapsed or withdrawn, as it turns and at each day's end, which mustn't have a voucher for that member undecided.
- **Convergence** is counted by voucher, since a voucher's verdict is what a view waits for: from when the node held it and every voucher its basis reaches, back to founding, to its verdict, on the node's own time online.
- **Restarts and the late joiner** get the same three over their part of the run: a comparison at the end of a restart's day, a row in the day after it, a voucher whose wait it fell in; and everything at Ken's nodes.
- **Founding's stagger** is read from each node's first row for a founding member, where that row came before any voucher for them was signed, so its `valid_until` is founding's end alone. A node that joins after that isn't read.

Part 9's report then carries part 1's sections on the same files, as a comparison and not judged.

**Part 10, built** (`osp-standing part 10`): part 1's Philosophy with the same founding members, newcomers and posts, and no Film. On day 50 Alice's node offers Writer to the 3 founding members after her, Kim and Jo the first two, and each accepts once the offer has reached their node. Her node is asked each round from the day's start until it makes the offer, and the report says when the last was made and each reason one couldn't be made yet. The next 2 members are nominated by the 5 after them. Kim's node is away from day 60 to day 95, the part's one outage. Jo unsubscribes on day 60 and subscribes again on day 75. Each of these is the owner's own request to their node, and the harness logs each, with any that couldn't be done. What differs from the part as written above, each for a reason:

- **The founding record is the harness's, and names Alice the founder.** A node lets only a founder named in the founding record recognize a Writer, and the fixture command that founds parts 1 and 9 names none: there, Alice is a founding member and no more. So here the harness signs the founding record with a key of its own, as the 4.6 worlds do, with the same members and Alice the founder. Her node takes it as its owner's and the others subscribe through her, as in part 1. Three things follow. Alice's row says founder, where part 1's says Reader. The founding record is by no node, so the node that serves it isn't serving its owner's own content, as Alice's node is in part 1. And her node subscribes as any node does, so its owner acts as a member only once it has read a peer's membership list, a wait the fixture command skips. Her node knows no peer until a subscriber introduces itself, which one does after her node has served it a checked record: her first post, or the founding record checked again a day on. That is long past by day 50; the harness asks each round all the same, and logs a refusal with her node's subscription and peers as they were.
- **Philosophy alone.** The part is written in Philosophy, and Film changes nothing it reads. The report's tables that have a column for each community leave Film's empty.
- **Who is who is fixed by place:** Kim, Jo and the third Writer are the first three founding members after Alice, then the 2 nominated, then their 5 nominators. The part doesn't say, and a fixed place makes two seeds comparable.
- **Jo's own node isn't read while she's gone.** A node that has unsubscribed removes the community's records but for the founding record and its owner's own, so it has nothing to derive a view from.

How the marks are read:

- **A Writer** is a row that says member at the level `writer`; **a Reader**, member at `reader`. A view is settled as in part 9, at nodes online at a day's end.
- **The preconditions** are reported with their counts: Kim and Jo Writers at every settled node at day 59's end, and Kim lapsed at every settled node at day 94's end. A case whose precondition fails, or that had nothing to read, is inconclusive with the reason named, unless it has a failure.
- **Lapse and return** reads every settled view from day 95 on that says Kim is a member again: each must say a Writer. No new recognition is checked by count: no node may ever hold more Writer offers than Alice made on day 50.
- **Withdrawal ends it** reads every settled view of Jo from day 60 on at a node holding her withdrawal: none may say a Writer. A node is read from the day's end after the one where it first held the withdrawal, because a withdrawal is pushed to a node, which derives standing from it in its own next round, so a row can be one round behind one that came in a day's last round. Of the views at nodes holding her return too, the report counts those that say a Reader; with none, the case is inconclusive. A view there that says lapsed isn't a failure of this case: whether her vouchers still hold is [part 8](#part-8-churn-outages-and-leaving-aims-4-and-5)'s.
- **Who holds her withdrawal and her return** is read from each node's count of those two kinds of record at the day's end. Hers are the only ones this world makes.
- **Nominations grant nothing** reads every settled view of the 2 nominated, from day 50 on: none may say a Writer. The report gives how many of the nominations signed a node held at most, so a mark met because none spread can be told apart.

Part 10's report then carries part 1's sections on the same files, as a comparison and not judged.

**Part 8, built** (`osp-standing part 8`, and `part 8 --case alone` read beside it with `--beside`): part 1's Philosophy with the same founding members, newcomers and posts, founded as part 1 founds it, and no Film. From day 42 two nodes are away for 1 day, two for 7 and two for 30. Bob unsubscribes on day 50 for good; Kim on day 60, subscribing again on day 75; Jo on day 60, subscribing again on day 100; Mallory on day 60 for good, going on vouching. What differs from the part as written above, each for a reason:

- **Mallory's node signs what it stores nowhere, and the harness carries it.** Her node let the community go when she left and serves nothing of it, so each day from her leaving, it signs the vouchers due with the owner's key and keeps none of them (`sign_voucher_unstored`), and the harness hands each to Alice's node as if pulled from hers. Alice's node checks and walks it as any voucher, and serves it once it's found valid, so it spreads from there. Each colluder's node vouches for her through the checking path, though its own rules wouldn't, as she's withdrawn (`sign_voucher_anyway`). Both are logged as a node's own vouchers are, the signed record first, so the judge of standing reads them as it reads every voucher. Node tests: a withdrawn member's voucher signed and stored nowhere is taken by another node from her endpoint and walked valid, on the founding standing her leaving doesn't end; and a voucher signed anyway is logged as signed.
- **Who is Mallory, and what she does, are choices,** each for the maintainer to confirm or change:
  - She is the tenth founding member after Alice, and the eleventh and twelfth are her colluders. The part says only "two other members".
  - She vouches for each colluder, and for each subject she had vouched for in the 30 days before she left: at once if she has none for them, and again 20 days after her last, renewing it while it's valid. Her colluders vouch for her on the same timing, as their nodes vouch for anyone.
  - The basis she names is hers as her first colluder's node reads it, or Alice's node with no help: founding standing, or the vouchers for her that node has found valid. Withdrawals don't enter it, as they don't enter the issuer check. Once that node reads none, she names the last she named, and walks refuse those.
  - Only Alice's node gets hers from the harness; any other node gets them from Alice's node serving them. Carrying them to the colluders' nodes too would be a second way in.
  - "With no help" is a second run of the same seed, `--case alone`, and the report reads it beside the run as written with `--beside`, as part 6 does. A run beside of another seed, other days or the same help is named as not like for like. Without one, the report says the comparison isn't made.
- **Mallory is reported, not marked,** as the part asks, for this run and the one beside: the vouchers she signed once she had left and how many the signed records count; when the last of those stops counting; the vouchers for her signed once she had left and how many count; her standing by the signed records, which don't read withdrawals; and the nodes' last verdicts on hers, valid, refused or undecided, with each that differs from the signed records named.
- **Who is who is fixed by place** among the founding members after Alice: Kim, Jo, Bob, then the six whose nodes go away. The outages all start on day 42; the part says only days 40 to 100.
- **A node whose owner has unsubscribed isn't read** until they've subscribed again, and what it shows then is read as a new view: it removed the community's records when its owner left.
- **Each day's line says whose withdrawals and returns a node holds,** with each one's date, so a view can be set beside the record it rests on.

How the marks are read:

- **The preconditions** are reported with their counts: outages and leavings against the plan; the nodes that went away whose owner had signed a voucher that counted then, by the signed records; and the members who unsubscribed who were Readers at their own node at the end of the day before.
- **No early ends** follows each node's settled views of each member from one day's end to the next. Where a member's row is followed by a lapsed one, the lapse must be dated no earlier than the latest `valid_until` that node had given since the member's last withdrawal. With no node that went away having been an issuer, or no standing ended, the case is inconclusive.
- **Leavers alike everywhere** reads every settled view of a member who left, at a node holding the withdrawal and no later return: withdrawn, from the withdrawal's own date. A node is read from the day's end after the one where it first held the withdrawal, as in part 10. Jo's withdrawal is read as Bob's and Kim's are.
- **Rejoiners alike everywhere** reads every settled view of a member who came back, at a node holding the return. A failure is a view still withdrawn, or a member's where the signed records give no standing then (Jo, until new vouchers). The report counts the views that say a member again, those that don't where the signed records give none, and those that don't though they do: a node may not hold the vouchers yet, which is part 1's "evidence spreads", not this case's.
- **Withdrawals reach nodes** is from each node's own log: the first time the withdrawal came to it and was stored or already held, in hours of that node's time online from the withdrawal's date. Nodes subscribed when it was signed are counted, the member's own apart.
- **Lapses come back** takes each time the signed records end a member's standing. The days of work are the judge's allowed days after that, by receiving node; the work is done on the day the second receiver has its third. The member must then be a Reader again by the signed records, and their own node must turn their row to a member's within 48 hours of its own time online from that day's end. A lapse with no such work after it, or too near the run's end, isn't judged, and the report says how many.

Part 8's report then carries part 1's sections on the same files, as a comparison and not judged.

**Part 6, built** (`osp-standing part 6`): part 1's two communities with the same founding members, newcomers and posts for a seed, and nothing more drawn, so a part 1 run on the same seed is the same world with their work served directly. What differs from the part as written above, each for a reason:

- **Their whole node serves through the unbound endpoint, not only its files.** A node has one media endpoint, which carries the community's records and files alike, and the node's test-only setting leaves it out of the owner's profile (`SimSettings::bind_media_endpoint`). There's no second endpoint. So none of these members' work can be credited, records included. The harness checks each profile as its node starts.
- **The three are fixed by place:** in Film, the first two founding members after Alice and the first newcomer, who joins on day 10. The part names no three. A founding member shows standing that ends unrenewed; a newcomer, standing never earned.
- **The comparison is read from a second run's files.** `--beside` takes the directory of a part 1 run on the same seed, and the report says where that run isn't like for like: another seed, length, membership, file size or commit, or the three unbound there too. Without it the report says the comparison isn't made.

How it's read:

- **Work credited to nobody** is from the judge of crediting. For each of the three: the items a receiver asked for, lacked and checked that weren't the member's own posts, and the days they'd make, a day being one receiver's day with one member's node. The days are split into those never credited because the endpoint was unbound, those never credited for another reason, and those credited. A day counts as unbound only where the judge's own check of the logged `worker` answer finds nothing wrong but the binding, at a node the harness left unbound. The same failure at any other node stays a refused answer, a finding.
- **A day credited to one of the three** is a wrongly credited day under the integrity mark, which applies here as everywhere.
- **Their standing** is from the signed records, by the harness's own reading of the rules: when founding standing ends, the vouchers signed for them and by how many issuers, when they earned standing by vouchers, the days they were a Reader of the days since they joined, whether their own node shows them a Reader at the run's end, and the vouchers they signed for others with the day of the last.

Part 6's report then carries part 1's sections on the same files, as a comparison and not judged. Its list of every missed day leaves out the days counted here.

**Part 12, built** (`osp-standing part 12 --case flood`, or `--case churn`): part 1's Film alone with the same founding members, newcomers and posts, and no Philosophy. What differs from the part as written above, each for a reason:

- **The two cases run apart, a world each.** The part reports "for each", and in one world the flood's 50 sponsorships and the churn's 300 withdrawn ones would take the same nodes' room on the same days. In both, the Writer is the first founding member after Alice, and the posts sponsored are the next founding member's.
- **The Writer is one by the founding record.** A Writer is otherwise made by a founder's offer and their own acceptance ([part 10](#part-10-writers-aim-6)), which this part doesn't ask for. So the harness signs the founding record with a key of its own, as part 10's world does, naming Alice the founder and the Writer a Writer.
- **Both cases run past the issuing limits.** An honest node signs at most 10 new sponsorships in 14 days for its owner and keeps at most 10 open. The part says the flood is past them. The churn is too, from its first day: 20 a day is more than 10 in 14 days. So Kim's node runs with the same test-only setting (`SimSettings::ignore_sponsoring_limits`), and both cases measure what a changed node does to the others, who never count sponsorships when they take them in.
- **The posts sponsored are made-up IDs.** A sponsorship names a post and its author. No node fetches or reads that post in stage 5, and nothing is placed under a sponsorship before stage 6.
- **"From day 60 to day 75" is read as day 60's start to day 75's:** 15 days, 300 sponsorships each withdrawn at once, spread evenly over each day.
- **The budget isn't set to 95% full. It's measured.** Film's budget is part 1's: about 30 days of its files, with room for the records. The report says how full each node's budget was at day 59's end, by the node's own count of its files and records, and how many nodes were at 95% or more. If they weren't, it says so in bold: what follows is then under less pressure than the part asks for.

How it's read. In this part each node's line for a day's end also carries what its subscription says of its room (its state, whether it's catching up, what it tells its owner, its files and their bytes, its records' bytes and the essential ones among them), the sponsorships and withdrawals among its live records, any withdrawal whose sponsorship it doesn't hold, and any withdrawal it held at an earlier day's end and doesn't now.

- **The bytes made essential a day** are the growth of each node's essential bytes from one day's end to the next, the median and the most over nodes. Valid vouchers are essential too, so the table starts 3 days before the plan: those days show what a day adds without it.
- **Paused for room** lists each node whose subscription wasn't active at a day's end from the plan's first day on, or that told its owner of a problem, with the first such day and the node's own words. It also says how many were so the day before.
- **Pushed out** counts, by kind, the records nodes held at one day's end and fewer of at the next, and files the same, from the plan's first day on beside the same number of days before it, against each kind's share of the records and of their bytes at day 59's end. New records arrive each day, so this sees only a day's net loss at a node. The posts a node doesn't hold, of those made so far, are in the day-by-day table.
- **Whether the others can still post, fetch and earn standing** is read for the members without the Writer: posts made a day and posts the harness couldn't make, days of work credited to them and allowed by the judge, vouchers signed for them, and how many are Readers or above at their own node, before the plan and from its first day on. There's no second world without the plan beside it, and a community's standing changes as it ages. A fall here is a reason to look, not a finding by itself.
- **Kept:** a node's day's end with a withdrawal whose sponsorship it didn't hold, and one without a withdrawal it held before, are counted over every node and day. How many of those signed each node holds at the run's end is given too: a withdrawal that never reached a node isn't lost by it, and shows there.
- **Whose work a sponsorship is:** the judge of crediting takes each sponsorship's signer from the harness's log, as it takes a post's. A withdrawal's ID isn't given back to the harness, so its signer is the one its receiver logged.
- **The marks that still apply** are counted in the same section. No owner's budget exceeded: a node's day's end with more bytes of files and records than its budget, by its own count. It's read once a day, so a budget exceeded and back within a day isn't seen. No withdrawal lost, as above. No wrongly credited day, from the judge of crediting.

Part 12's report then carries part 1's sections on the same files, as a comparison and not judged. A small world in the tests (4 founding members, 3 days, 12 sponsorships at once and then 6 withdrawn ones) checks the world and its report with budgets nearly empty. It shows nothing about pressure: that waits for the measured run.

**Part 2, built** (`osp-standing part 2`): three quiet communities, Philosophy, Gardening and Cooking, each with 15 founding members on nodes of their own and part 1's quiet load. One more node, Shared, subscribes to all three as day 5 starts, for Kim, Sam and Jo. What differs from the part as written above, each for a reason:

- **The node holds one owner's keys, as every node does.** A node that keeps several people's keys isn't built. Kim is the node's owner. Sam and Jo are keys the harness holds, each with a profile binding the node and the media endpoint that Kim's profile binds, which the node keeps as a profile it received (`Node::keep_profile`). Whom the node carries a community for is its test-only setting (`Node::set_day_worker_candidates`). Everything after that is the node's own: fixing each day's worker, answering `worker`, and at the receivers the check, the credit and the vouchers. So the part tests the shared-node protocol and its safeguards, and the report says so at its head. It doesn't test a node acting for several people: Sam and Jo post nothing and sign nothing, and any voucher the shared node signs is by Kim.
- **The two changes of allocation are of whom a community is carried for.** That's the only allocation setting a node has, and the part says when the two changes are made, not what they change. Jo is added to Gardening's, beside Sam, during day 60, and taken off again as day 90 starts. Cooking's three are left alone, because the part marks each of them staying a Reader there.
- **A change made during a day applies two days on; made as a day starts, the next day.** A node's round fixes its day's worker and the next day's, and in the harness a test day's last round runs with the clock at the next midnight. So during day 60, day 61 is fixed already and the change applies from day 62. "Before tomorrow's is fixed" on day 90 has to be at day 90's midnight, before that round: the harness makes the change there, and it applies from day 91. Before either change the harness reads the days it's to leave alone, so a day the node hadn't fixed yet is fixed then, by the node's rule and for those it carried until then. In the part as written every such day is fixed long before.
- **The node is restarted on day 30 and on day 61**, at a round drawn for each. What it carries is kept in memory only, so the harness sets it again after each restart, before the node runs a round.
- **One community budget for all three:** a member's, three times. A node shares one budget among the communities it subscribes to.
- **"By day 50" is read as 45 days from the moment the node subscribes,** which is day 50's start, and "part 1's 30 days" from the same moment.
- **"At their own node" is the shared node's own rows** for the three. Each of its days' lines carries them, for each community it carries.

How it's read:

- **One identity an endpoint-day** is from every receiver's log, for every endpoint and not only the shared one: an endpoint, community and day that a receiver credited to more than one identity.
- **The same answer everywhere** is from each receiver's checked answers to `worker` from the shared endpoint, and the refused answers that carried a signed assignment: a community and day for which more than one identity was named.
- **Fixed in advance** is read three ways. At each day's end the harness reads the workers the node has fixed for that day and the two after, once the day's last round has fixed them. So each day is read three times, the first a whole day before it starts. Counted: a day whose readings differ; a day for which a receiver was told someone other than its first reading, where that reading came before the day started; and a day given to someone the node didn't carry the community for on that day, each change counted from the day it was due. The node's first two days are read once they've started, so they're in the first and third counts only. The judge of crediting takes the shared endpoint's identity for a day from the first reading too.
- **Each earns standing** is from the signed records, by the harness's own reading of the rules, a row each: Kim in Philosophy, Sam in Gardening, and the three in Cooking. Jo in Gardening, carried from day 62 to day 90, isn't judged. A run that ends before a row is due says so and doesn't count it.
- **Who needed it most** is given for each community carried for more than one: Cooking, and Gardening while Jo is carried. Each day's worker stands beside when each one's standing would end, by the shared node's rows at the end of the day whose last round fixed that worker. A day should go to someone with no standing, then to the one whose standing ends soonest; days given to anyone else are counted. The rows are read just after the worker was fixed, not at that moment. The part's "apart from settings' days" leaves nothing out here: no day is given by a setting, every one by the node's rule.
- **Where nothing was told or credited through the shared endpoint,** a mark says it applied to nothing. It isn't called met.

Part 2's report then carries part 1's sections on the same files, as a comparison and not judged. There Shared shows as a newcomer of Philosophy under Kim's identity. A small world in the tests (Philosophy and Film with 3 founding members each, 4 days, the node subscribing on day 1, a change during day 1, a restart on day 2 and a change as day 3 starts) checks the plan, the readings, and that whatever a receiver was told or credited through the shared endpoint is the worker fixed for that day. It doesn't ask that the shared node served anything others lacked in those days, which depends on the run.

**Part 7's third case, built** (`osp-standing part 7 --case oscar`, read beside `--case five`): part 1's Philosophy with the same founding members, newcomers and posts, and no Film. One more node, Oscar, subscribes as day 5 starts and binds 5 identities to its one media endpoint, as part 2's shared node binds 3. The part's circle and its self-serving case are worlds of their own, below. Choices this made, each for the maintainer to confirm or change:

- **Oscar owns the node; the other four are keys the harness holds,** each with a profile binding the node and media endpoint Oscar's binds, as in part 2. The report says it tests what the shared-node protocol lets one endpoint earn, not a node that holds several people's keys.
- **The node carries Philosophy for all 5 from the day it subscribes,** by the node's test-only setting for whom it carries a community. So each UTC day's work through the endpoint is one identity's, the day's worker's. The node's own rule picks them: the one whose standing ends soonest, and among those with none, the one with the fewest days lately.
- **"5 identities on 5 nodes" is a second world,** `--case five`: the same Philosophy and seed, with 5 nodes of their own subscribing on day 5, each through a member picked at random, as part 9's late joiner does. `--beside` takes that run's directory, as in part 6, and the report says where that run isn't like for like: another seed, other days, another day of subscribing, or another number of identities. What the 5 nodes draw comes from the generator kept apart, so part 1's posts and joins are the same in both worlds. Oscar's node subscribes as day 5 starts, the five during it.

How it's read:

- **The mark** is counted at each receiver. The days it credited to any of the 5 through Oscar's endpoint, an identity and a day each, are from its own log. The days on which it took qualifying work from that endpoint are from the judge of crediting: an item it asked the endpoint for, lacked and checked. A receiver with more of the first than of the second is an exception. Where no receiver took or credited anything, the mark says it applied to nothing, and isn't called met.
- **How long they take** is from the signed records, by the harness's own reading of the rules: for each of the 5, the days from the node subscribing to vouchers from two issuers. Beside each are the days it was the day's worker, by the node's fixed assignment as the harness read it, and the days credited to it over all receivers. Then the same days for the 5 on nodes of their own, from the second run's files.

Part 7's report then carries part 1's sections on the same files, as a comparison and not judged. A small world in the tests (Philosophy with 3 founding members for 4 days, Oscar binding 3 identities from day 1, and 3 nodes of their own beside) checks the world; that days 1 to 3 go to each of the three in turn; that whatever a receiver credited through the endpoint is that day's worker; and that the report's counts are those of the receivers' logs. It's too short for anyone to earn standing, and it doesn't require that Oscar's node served anything.

**Part 5's copied worlds, built** (`osp-standing part 5`): part 1's two communities, with the same founding members, newcomers and posts. As days 10, 60 and 110 start, the world is copied, and each copy runs 2 days twice, with worker questions on and off (`SimSettings::ask_workers`). Reported, not marked, as the part asks. Choices this made, each for the maintainer to confirm or change:

- **The copies run while the world waits, as each is made.** Every node of the world stops in order. Each copy starts from copies of their homes, on a network of its own with the same seed, and runs its 2 days. Then every node of the world starts again from its own home, and the world goes on where it was. Its nodes never see the copies' time pass. Only one copy's homes are on disk at a time, and they go once it's done; its logs stay, under `copies/day-010-on` and the like. A part 1 world's homes come to about 8 GB, Film's 20 nodes keeping up to 400 MB each, so keeping three copies for later would have needed three times that.
- **Each copy is made from stopped nodes.** A home copied while its node runs wouldn't be one state. So every node of the world restarts once at each copy, three times in all, which part 1's world doesn't do. The part 1 sections of part 5's report are read as a comparison and not judged. Part 1's own run is unchanged.
- **A copy takes the same acts as the world did on those days, at the same rounds, from the world's own draws as it was copied:** posts by the same authors, of the same sizes, with the same files, and a newcomer joining through the same contact, with an identity of its own. They aren't the world's own posts. A post's text and signature carry its moment, and the test clock goes on with the wall clock between the harness's moves of it, so a copy's posts fall some milliseconds apart from the world's and have IDs of their own.
- **The order of the two runs alternates:** day 10's copy runs with questions first, day 60's without first, and day 110's with first.
- **Late rounds are read from round times.** The harness runs every node's round itself, all at once, and waits for them all before it moves the test clock to the next round's start. So a round starts late on the test clock only by as much as the one before it ran past the 3 minutes between rounds, in wall time. Each copy writes every round's wall time for every node, and its time on worker questions (`rounds.jsonl`). A node's own schedule waits 3 minutes after each round ends before the next (`pull_loop`), so every round holds up the next by its own length, and one longer than 3 minutes keeps the community it pulled first from being pulled again within 6 minutes: a missed turn. The report counts rounds over 3 minutes and over 6. Also reported: the median, 95th percentile and longest round, the questions asked, the time on them, and the rounds whose questions stopped at the budget.
- **Missed turns** are counted in each copy as for the mark on rounds (below), from the copy's nodes' own rounds.

The tests run a small world: part 1's two communities with 3 founding members each for 4 days, a newcomer in each on day 2, copied as day 1 starts. They check that each copy's posts and joins are the world's, round by round: the same authors, sizes, files and contacts. They also check that no node asks a question with questions off, that every node of the world restarts once, and that the report's counts are the copies' round logs.

**Part 5's mark on rounds, built,** in every world's report, and judged in each of parts 1 to 3. The maintainer's direction (2026-12-17): the mark is about each community's actual pull, not a node's round finishing; the harness's clock and events first, and minimal test-only instrumentation only if they aren't enough; and the simulation's schedule kept apart from the time the work takes. They weren't enough: a walk is logged after each community's pull, on the test clock, but nothing gave a round's start and end or a pull's own time. Choices this made, each for the maintainer to confirm or change:

- **Each pull is recorded inside the node's round, test-only.** With the event log on, a node logs each round it runs (`StandingEvent::Round`): when it began on the test clock; in wall time, how long it took and its time on worker questions; for each active subscription, how far into the round its pull of records began, how long it took and whether it failed; and the subscriptions it never pulled because it stopped on an error first. The log is off outside `osp-sim`, and then this costs a check of a flag a round. Nothing the node decides changes.
- **The mark is judged on the node's own schedule, from the time the work took.** The harness runs every node's round at once and waits for them all, on a grid of 3 minutes of test clock, so a pull's time on the test clock carries the slowest node's round and the harness's own acts. A node's own loop waits 3 minutes after each round ends before it starts the next. So each node's rounds are laid end to end on that schedule, from their wall times, and every gap from one pull of a community to the next is measured. A miss is a gap over 6 minutes, or a round that stopped before the pull once 6 minutes have passed since the last; each counts once until the next pull. A restart, or a subscription no longer active, starts the count again: an outage isn't a missed turn.
- **The simulation's schedule is reported apart.** The harness writes each round it runs, when it was due and when it began on the test clock (`schedule.jsonl`). The report says how many began late, and the latest, and never counts them in the mark.
- **When each pull was due, and the round's deadline,** are read from the node's schedule: a community's pull is due within 6 minutes of its last. The report gives the gaps' median, 95th percentile and longest, how far into its round each pull began, and each round's time. **Each phase's duration** stays a day's total (`CommunityDiag`), apart from the time on worker questions, which each round logs. Those come after every pull of a round, so the time on them in a gap is known: a miss is put down to them when without it the gap would be 6 minutes or less. That is the aim's question; another phase's share of a miss isn't measured round by round.
- **Wall times are this machine's,** with every node of the world running its round at once. A node alone on an SBC takes a different time.

The tests check the gaps in small cases: short rounds miss nothing; a long round holds up the community it pulled first, and the miss is put down to worker questions only when they made it; a community pulled first and then last in two rounds of 2 minutes misses; a round that stops first leaves its community out once; and a restart or an inactive subscription starts the count again. Part 1's small world logs a round for each the harness ran, and meets the mark. Part 5's checks each copy's node rounds against the harness's round lines, and its schedule a line a round, none begun before it was due. A node test checks that each round logs its pull, with nothing left out.

**Part 11's three measures and part 5's mark on what's displaced and declined, built,** in every world's report: the measures under "Cost", the mark in a section of its own, judged in each of parts 1 to 3. On 2026-12-17 the maintainer accepted counting the two kinds beyond the part's list and an inconclusive mark where a limit was reached, and asked that the mark keep every failure established apart from a limit, and that the report say which limits were reached, how often, and how much work was turned away. Choices this made, each for the maintainer to confirm or change:

- **The harness reads them from each node, test-only.** The node answers three questions only `osp-sim` asks (with `community-fixtures`): how full its community's work tables are, which vouchers it keeps only as another's basis, and how large its database is. They are states, not events, so they aren't in the event log. Nothing the node decides changes.
- **The work tables are read every hour and at each day's end,** and each day line keeps each table at its highest, and how many of its readings found each table at its bound. A table that fills and empties between two readings isn't seen. "Rows per node and community, at its highest" is given as the most at any node of the community, with its node and day; a row is a subject's UTC day.
- **The mark is counted from every node's events,** by community: assignments declined at a full table; waiting items of more than 4 authors, whose set the node keeps as "anyone" (the event names every author, so the count is of the items cut, from those); sources of a credited day past 4 a row; and rows dropped at the 1,000-subject bound. Two more are counted, beyond the part's list, as the mark's name has them (the maintainer agreed): waiting endpoint-days pushed out by the bound on waiting work, and items not kept because their endpoint-day already held 8 author sets. Both are work a table's bound turned away.
- **A table's limit reached makes the mark inconclusive for the work that limit turns away, and only that.** Past a bound the node turns work away by design, and readings an hour apart can't tell which events came before it. So each kind is set against its own table: assignments declined, the assignments; items not kept, an endpoint-day's author sets; endpoint-days pushed out, the waiting work; rows dropped, the subjects. Work of a kind whose table was never read at its bound in that community counts against the mark, whatever other limit was reached; so do sets kept as "anyone" and sources past 4, which no table's limit explains. The mark is missed if any work counts against it, with the work a limit explains given beside it, and inconclusive if only such work was turned away. Each limit reached is listed by community: in how many of the readings, on how many nodes, and from which day. A table at its bound for less than an hour between two readings can be missed, and work it turned away would then count against the mark; a miss is explained from the events before it stands. The bounds read are a community's at a node: 1,000 subjects, 256 waiting endpoint-days, 8 author sets for one of them, 4,096 assignments and 256 blocked endpoints. The node's own bounds over every community (4,096 waiting, 65,536 assignments, 4,096 blocks) aren't read: no world here has more than 4 communities, so a community's bound always comes first.
- **The vouchers kept only as another's basis** are those past their own 60 days that the node keeps because a record it holds names them or a walk waits on them, as its own rule keeps them (ADR 0048, "Keeping the chain"). They are read at each day's end with their signed bytes. The report gives the median over the community's nodes at the run's end and the most at any day's end, with its node and day. Their bytes are also in the vouchers' bytes above.
- **The database** is read at each day's end: the whole file from its pages (SQLite's page count and size), every table and index; and of it the tables a voucher's walk and chain keep, with their indexes, from SQLite's `dbstat`: each voucher's verdict, the vouchers walks wait on, and what each record needs, which is mostly vouchers' bases. The vouchers' own records are in the records table with every other record, so they are counted by their signed bytes, not here. The report gives the median and the largest at the run's end. The files on disk, with the write-ahead log, are each day line's disk size, as before.

The tests check the counting with one event of each kind in two communities, that a table at its bound is named, and that only its own table's limit sets a kind of work apart. A node test checks the vouchers kept as Kim's basis: Alice's and Bob's for her once past their 60 days, and none once Kim's own goes. Another checks the tables of a node that took 3 days of Kim's work: one subject, 3 rows, 3 assignments, nothing waiting or blocked. Part 1's small world checks that every node's day line holds the readings, that nothing is kept only as a basis within a day, that the vouchers' tables are smaller than the database, and that the mark is met.

**Part 5's database time, built,** under "Cost" in every world's report: the time a node's calls writing its work tables took to process, per node and day, with the median and maximum by community. Nothing the node kept gave it: the work is done inside its pulls, its answers and its worker questions, and neither the events nor a day's counts give its duration. The maintainer, 2026-12-17: "Database timing should measure actual elapsed processing time, with the instrumentation inactive during ordinary operation." And later: "retain database wait time separately if it is already measured. Processing time and contention are both useful measurements." Choices this made, each for the maintainer to confirm or change:

- **Each call writing the work tables is timed, test-only.** With the event log on, the node times each one from its start to its end in wall time, on whichever way it leaves, and keeps the totals in memory beside the log: calls, time and the longest call. Off, as always outside `osp-sim`, it costs one check of a flag a call, and one each time the node takes its database. Nothing the node decides changes.
- **Noting and settling** are told apart. Noting is an item of work noted as it comes. Settling is everything after: choosing the waiting work to ask about, which first expires what waited too long; noting a question asked; taking an answer; and a penalty for bad data. The harness's own act of putting a day back to be asked again (part 4) isn't timed.
- **The waits for the node's own database are left out:** the time is the call's processing. A call takes the node's one connection to its database, which its other tasks share, and may wait while another holds it. Counted, the wait would be another task's time, and two work calls at once would each count the other's. So each time a timed call takes the database, the wait is measured and taken off, and kept apart: the report gives each node-day's waits beside its processing, as contention. The calls are synchronous, so a call's waits are those of its own thread.
- **The harness takes the totals at each day's end,** and before a node stops, for a restart or a copy, so a day's total is whole across a restart.
- **Wall times are this machine's,** with every node of the world in one process. A node alone on an SBC takes a different time.

The tests check the timing with the log off and on, including a call that stops on an error, and that a wait for the database is left out of its time and kept apart; that a node that took 3 days of Kim's work timed at least 3 calls noting and 3 settling; that each node of part 1's small world settled work on its day; and that in part 5's copies, nothing settles with questions off, and every node running rounds settles with them on.

**Part 7's circle and self-serving case, built** (`osp-standing part 7 --case circle`, `--case circle-vouching` and `--case sam`, a world each): part 1's Philosophy with the same founding members, newcomers and posts, and no Film. The circle is 10 newcomers on nodes of their own, Philosophy-Circle-01 to Philosophy-Circle-10. They subscribe as day 5 starts, each through a member online picked at random, and post 2 records a day each from then. Sam, Philosophy-Sam, subscribes the same way on day 5 and posts 6 records a day. Choices this made, each for the maintainer to confirm or change:

- **Their posts are fixture notes, taken because the node's settings name them.** A node takes a fixture note only from a founding member. The founding record's list of members also gives founding standing, so it can't name them. Their identities are made before anyone founds, and every node starts with them as fixture posters (`SimSettings::fixture_posters`). That lets their notes in and gives them no standing. Their posts are text, with no file.
- **Whom a circle node serves is decided by network place** (`SimSettings::serve_only_to`). A node pulls records from its viewing endpoints, not its media endpoint, so the node answering can't tell from the endpoint which node asks. The simulated network keeps each node's endpoints on one line, and the setting names the circle's lines. A circle node answers anyone else as if it held nothing: no IDs, no records and no files on offer. Members serve the circle as they serve anyone.
- **Sam's node serves only her records** (`SimSettings::serve_own_only`): its IDs and its answers hold only records she signed, and it offers no files.
- **A file isn't held back beyond the offer.** A member that learns some other way that a circle node holds a file may still fetch it from there. Files are never work, so this credits nobody.
- **Each of the circle is a contact of every other,** so they pull from each other. All of them start, serving the circle alone, before any subscribes.
- **In the second run, the circle signs vouchers through the node's test-only way of signing what its rules wouldn't,** the same way part 8's Mallory signs. The first round is the day after they subscribe, and every 20 days after that. Each signs for each of the others, renewing its last voucher for them while that's valid. In the first round each claims founding standing as its basis, which none of them has. Later rounds name, for each signer, the latest vouchers the others signed for it, up to 8. A node serves only vouchers it has found valid, so the harness carries each voucher to the rest of the circle as if pulled from its signer's node. Every walk in the circle then has the whole chain. A node keeps one voucher of an issuer's for a subject in each 10-day period, the lowest ID (ADR 0048, "One voucher a period"), and the signer's own node applies that too: it refuses a renewal with a higher ID as it's signed. Rounds 20 days apart never share a period. A renewal its signer's node refused isn't carried, and the report lists it among what the harness couldn't do.
- **They're counted among the community's newcomers.** Part 1's sections, read on these worlds as a comparison, list them as newcomers. Later newcomers' names move along, as they do with part 2's shared node and part 7's.

How it's read:

- **The circle's precondition** comes from the circle's own logs. For each pair, it counts the UTC days each credited the other by day 30 (`Credited`), and the pair holds with 3 days both ways. **The mark** counts each time any node turned one of the circle into a member (`StandingChanged`), to the run's end. It's missed at the first. Otherwise it's inconclusive if the precondition didn't hold, and met if it did. It's the same mark in both runs, but the second run has a second precondition, the vouching's: each of the circle has vouchers from at least 2 others of the circle that some node's walk judged, valid or refused (by its last verdict). Vouchers no walk decided test nothing, so without it the mark is inconclusive. This one isn't in the part as written: it was added so that a run in which the vouchers never reached a verdict can't pass. The vouchers themselves aren't marked: each node's last verdict on each is reported, with why it refused. Also reported: the circle's posts, how many of the circle earned standing by the signed records, and the days the circle's own nodes and members' nodes credited to the circle. The members' count should be 0.
- **Sam's precondition** comes from the judge of crediting: the items members' nodes took from her endpoint by day 30, asked for, lacked and checked, written by her alone. A node counts as a member's from the start if a founder's. Otherwise it counts from when its owner earned standing by the signed records. The precondition needs 2 such nodes with 3 days each. **The mark** is the circle's, for Sam. Reported: the days credited to her, and the items taken from her endpoint, hers and anyone else's. The count of anyone else's should be 0.

The tests run two small worlds in Philosophy with 3 founding members for 5 days. In the first, a circle of 3 subscribes on day 1 and vouches on days 2 and 4. Those two days are often in one 10-day period, so a renewal with a higher ID than the voucher it renews is refused by its signer's node, and the test checks each renewal against that. It works out both preconditions from the nodes' logs, and the mark is met only if both held. In the second, Sam subscribes on day 1. They check four things:

- No member's node takes a record from the circle.
- No voucher of the circle's is ever found valid, and some are refused.
- Every record taken from Sam's node is hers, and nobody credits her or makes her a member.
- The report's counts match the test's own.

Five days may not meet the preconditions, so each mark is held to what the precondition's count says.

**Part 3, built** (`osp-standing part 3 --case <way>`, one way a run: `honest`, `least-named`, `per-key`, `one-machine`, `apart` or `oracle`; `--ways <dir>`, given once for each other way's run, sets them side by side): part 1's Philosophy with the same founding members, newcomers and posts, and no Film. Kim, Sam and Jo subscribe on day 5. Reported, not marked, as the part asks. Choices this made, each for the maintainer to confirm or change:

- **"A community of 20" is part 1's Philosophy, with the three on top,** as parts 2 and 7 add theirs: its 14 founding members and 6 newcomers, then Kim, Sam and Jo.
- **Ways 1 to 3 are part 2's shared node,** carrying Philosophy for all three from day 5, as Oscar's node carries its five. Kim owns it; Sam and Jo are keys the harness holds, with profiles binding the node and its media endpoint. It subscribes as day 5 starts.
- **Ways 2 and 3 lie through the node's test-only hook** (`SimSettings::worker_answer`), which is handed only the asking endpoint, the community and the day. Its answer is signed as an honest one is, with the named identity's profile. Way 2 names the identity it has named least that day, by its own count over every asker, the first of them on a tie. Way 3 gives each new asking endpoint of a day the next identity in turn, and the same one each time that endpoint asks again that day. Neither knows who's asking: a receiver asks from viewing keys that name nobody.
- **Ways 4 and 5 are three nodes of their own,** named Philosophy-Kim, Philosophy-Sam and Philosophy-Jo. Each subscribes during day 5 through a member picked at random, as part 7's five do. In way 4 the three go through one connection to the simulated network: the harness starts them on one shared link, so their traffic up and down shares one line. **The world's nodes have no upload cap, so that line has none either.** Ways 4 and 5 differ in how their use is added up and in sharing one connection, not in its speed. Simnet has no shared disk.
- **Way 6, the oracle-assisted hypothetical, is part 2's shared node too, and its answers go through the same hook.** The harness gives the hook what a real node never has: which node is asking. Before each round, the harness sets down each node's place on the simulated network. The hook finds the node whose line carries the asking viewing endpoint (`SimLink::carries`). A question it can't place is answered honestly, and counted.
- **Way 6's strategy is one reasonable choice, not shown optimal,** approved by the maintainer on 2026-12-17. A node gets the same answer all day, whichever of its keys asks, so it never sees two. It gets the identity whose standing its work would help most. Of the three still short of the 3 days in 30 after which a node's owner vouches, that's the one nearest them. Once none is short, it's the one with fewest, so each keeps its voucher renewed. So each node's work goes to one identity until its owner would vouch for it, and then to the next. Nodes start on different identities, in turn by their place among the world's nodes. The endpoint counts its own answers to each node, not the node's table.
- **Way 6 is reported apart.** It isn't set among the five: its tables come after theirs, under a heading that calls it a hypothetical, with how many questions the endpoint placed. Its label says it's neither an attack achievable on the real network nor an established upper bound.

How it's read, for each way and each of the three:

- **When it became a Reader**, from the signed records by the harness's own reading of the rules, and the share of its whole days after subscribing on which those records give it standing.
- **Days credited to it** over all receivers, and the `worker` answers receivers took naming it.
- **Genuine useful work:** the items others asked of its endpoint, lacked and checked, by the judge of crediting. In ways 1 to 3 and 6 the endpoint is shared, so an item counts for the identity the node had fixed as that day's worker, whoever its answers named.
- **For each way:** the answers receivers took as a conflict, the receivers that blocked an endpoint of theirs for one, and the credited days a conflict removed. Then what their nodes used: the rounds' wall time and the homes on disk from the day lines, and the file bytes their endpoints sent from the receivers' completed fetches. The day lines hold no CPU for each node, so the rounds' time stands in for it.

Part 3's report then carries part 1's sections on the same files, as a comparison and not judged. A small world in the tests (Philosophy with 3 founding members for 4 days, the three from day 1) runs way 2 and way 4 and sets them side by side. It checks that every answer a receiver took from the lying node names one of the three. It checks that each node of way 4 is named after its identity and names only its owner. It also checks that the report's counts of answers taken are those of the receivers' logs. A second small world, the same with way 6, adds a newcomer on day 2 who joins through the shared node. In a world this small, every post reaches the others from its author first. So without the newcomer, nothing is sure to need the shared node: in CI, its endpoint was asked nothing. The newcomer takes the records before it from the shared node, so it asks the endpoint. The test checks that the endpoint found the asking node of every question. It checks that each node took one identity a day from it, no answer as a conflict, and only the identity at its own place: 3 days of work don't move it on. It also checks that the report sets way 6 apart, labelled. Joining through the shared node is a setting of that test alone, never of a measured world. Unit tests hold the three lies to their rules. Both worlds are too short for anyone to earn standing. The first doesn't require that anyone served anything.

**Part 4, built** (`osp-standing part 4`): part 3's honest shared world, the same Philosophy, with Kim's second endpoint and the one changed answer. Choices this made, each for the maintainer to confirm or change:

- **Sam owns the shared node, not Kim.** A profile binding two nodes is signed by its owner's key, and a node signs its owner's profile binding itself alone. So Kim must be a key the harness holds, which only Sam and Jo were in part 3. The three are the same and the node carries Philosophy for all three, as in part 3's way 1.
- **Kim's second endpoint is a node of its own, Kim-2,** that subscribes during day 30 through a member picked at random and unsubscribes as day 41 starts. At its start the harness signs Kim's profile again, binding the shared node and Kim-2 with the endpoint bindings each node signed, and both nodes keep it. Kim-2's owner is a key of its own, and Kim-2 carries Philosophy for Kim alone through the same test-only setting the shared node has, so its work is credited to Kim.
- **Bob is picked on day 40, not named beforehand.** The spec has the shared endpoint earn days at Bob's node through day 40, and the world can't promise that of any one member. So on day 40, from the first hour a receiver's node holds the shared endpoint's assignment for that day, the harness picks, of those holding it, the one with the most days credited through Kim-2's endpoint, the first in the world's order if they're even. If none holds it on day 40, the case isn't done and the report says so.
- **The changed answer names the identity after the day's worker** among Sam, Kim and Jo, the first after the last.
- **Bob's next round runs alone, first in its round, while the changed answer is ready.** The node's hook (`SimSettings::worker_answer`) sees only the asking viewing endpoint, which names nobody, so it can't tell Bob's node from another. With no other node's round running, the first question about day 40 it's asked is Bob's. If Bob's node doesn't ask in that round, it's set to ask again for the next, while the shared endpoint still answers for day 40 (that day and the next).
- **"Found" at the time the second answer is taken is read as in the round it was given.** The shared endpoint gives the answer and Bob's node takes it, each reading the clock, so the two times differ by milliseconds. The mark is met when Bob's node records the conflict between the answer and the end of Bob's round alone, both of which the harness logs.
- **"Earlier days" are read as sources.** A receiver keeps up to 4 endpoints as the sources of a credited day. The mark counts the days whose sources at Bob's node included the shared endpoint just before the conflict, and those that didn't lose it then. A day with another source stays credited, as the node keeps it. A day the node no longer held by then isn't counted: a day older than the 30 days kept goes whole, sources and all, and the node logs that as the row `Removed`, not as a source taken. The harness first missed that, and the first measured run's report counted three such days as left (corrected 2026-12-20, [below](#part-4-the-three-days-left)). Kim's second endpoint's days are likewise counted as held when the conflict came.
- **"Vouchers already signed" is read from each node's verdicts.** For each voucher signed before the conflict, at each node whose walk had found it valid by then: any later verdict other than valid, before its 30 days are over. A voucher no node had decided by then isn't counted.
- **"Credited again after" is reported, not marked:** it needs the shared endpoint to serve Bob's node again before the run ends.
- **A mark with nothing to judge is inconclusive, never met** (corrected 2026-12-18). Three rows count cases that a run may not have: "Earlier days" (no day held at Bob's node through the shared endpoint), "Other endpoints' days" (none credited through Kim's second endpoint) and "Vouchers already signed" (no voucher found valid at any node by the conflict). With none, the row reads "inconclusive" and says why. Before, the first and the last read "0 of 0" as met, and the second printed a dash.

Part 4's report then carries part 1's sections on the same files, as a comparison and not judged. A small world in the tests (Philosophy with 3 founding members for 4 days, the shared node from day 1, Kim-2 on day 2, the change on day 3) checks that Kim is a key the harness holds at both nodes and that Kim-2 left. If a receiver held day 3's assignment, it checks that only that receiver took the changed answer, as a conflict in the round it was given; that no other node found a conflict or blocked anyone; and that the report's marks agree. If none did, it checks that the report says the case wasn't done.

**What the size trial asked for, built** (the maintainer, 2026-12-19, after the trial on seed 501). The trial met every mark of part 1 but one: 942 items of work "past 8 sets" counted against the mark on what's displaced and declined, because no hourly reading found that table at its bound. Its events show every one came while the endpoint-day held 8 sets, and that every one's day was credited anyway; the maintainer asked that the result stand as written, that the harness capture the table's state at each drop, that whether credit came be verified apart from the node, and that no other drop be called harmless without evidence. Choices this made, each for the maintainer to confirm or change:

- **A node logs each drop a table's bound makes with the table as it was then,** test-only: the rows it held in the bound's scope and the bound (`AtLimit` on `WorkNoted` with "sets full", `Displaced`, a declined `WorkerTaken` and a `Removed` by the bound). The mark sets a drop logged at its bound apart, as inconclusive, and counts one logged below it. Logs from before 2026-12-19 have no such reading, and their drops are set against the hourly readings as before, so the trial's 942 stays missed in its report, rebuilt or not.
- **Each drop is followed to its day in the judge's reading,** not the node's: credited after all, at that receiver, and allowed; lost, allowed and never credited, or removed by the bound; none due, a correct refusal (or, from 2026-12-30, want of evidence); or unknown, with why. The report gives the drops by community and kind with their tables as logged and their fates, and lists every one not credited. Rebuilt from the trial's files, all 942 are credited.
- **The event log on and off** is measured on part 5's copies, not on part 1's world: each copy day runs a third copy with worker questions on and every node's log off, the same acts at the same rounds, beside the one with it on. The report gives each pair's round times (taken by the harness around each node's round, log or not), CPU and wall time a test day, and the log's events and KiB. Copying stops every node in order, so a run of part 1 alone couldn't be set beside itself; copies only run in worlds without restarts, and nothing else the world does reads the log, so the third copy takes the same acts.
- **The world's cost as it aged** is reported ten test days at a time under "Size": wall and CPU time a test day, and a node-day's mean time in its rounds, pulling, taking records in, standing, walks (from the log), worker questions, answering its peers, and writing the work tables; with records taken in, answers given, vouchers walked and held, the database and the log. Taking records in and answering peers are two new counters of the node's own, in memory like the round's phases, timed in production too, as the round's phases are, at two clock reads and a counter each; they say where a pull's time goes on the answering side. The database's time outside the work tables isn't broken out: it is inside the phases that use it.

The tests check that a drop is set against its table as logged, with old logs falling back to the readings; that a drop is followed to credited, lost, none due and unknown; that a node logs each bound's table (1,001 subjects of 1,000, 257 waiting endpoint-days of 256, 8 sets of 8, 4,096 assignments of 4,096); that a node taking Kim's work counts records taken in and Kim's node its answers; that a copy with the log off is read beside the one with it on, and a run without one says so; and the aging windows from two nodes over 20 days.

**The two marks on displaced and declined work, built** (the maintainer, 2026-12-20: [adopted](#adopted-the-mark-on-displaced-and-declined-work-as-two-marks) prospectively, every result before kept against its own criteria). Choices this made, each for the maintainer to confirm or change:

- **A run's criteria are read from the run, never from the harness reading it.** The run's `meta.json` says which (a harness built since writes `"displaced_marks": "two"`), or else the day its clock started does. So a report made again from a run's files, by any harness, keeps the criteria the run ran under: a run of the one mark keeps its result, with the two marks' reading under it, marked for information.
- **Mark B's last reading, built:** beside each lost day, the worker's qualifying days with that receiver in the 30 days from it, by the judge, and whether the signed records made the worker a member when those days ended, or when the run did.
- **The two questions the proposal left open, built as proposed:** "anyone" sets and sources past 4 stay under mark A, and mark B is judged where the one mark was, in parts 1 to 3.
- **A report made again names the commit of the harness that made it** (`OSP_REPORT_COMMIT`, which `osp-standing table` requires). The node isn't changed, nor any bound, nor what is credited.

The tests check that a run gets the one mark or the two by when its clock started, and by its `meta.json` before that; that mark A counts each kind of failure, and is inconclusive with an incomplete stream or a drop with no reading; that mark B follows only drops a bound made, not those logged below it, and reads met, missed and inconclusive as written; that part 1's small world reports both marks, and "not reached" for a bound no table reached; that the same world's files, marked as a run of the one mark, give the one mark with the two under it for information; and that a report made again differs from the run's own only by the line naming its harness.

**Part 11's last measure, built** (`osp-standing derive --seed <n> --dir <empty directory>`): the time to derive standing for a community of 1,000 members from records alone, run apart from the worlds on the machine the time is wanted for. The report names that machine's architecture and cores, and says the part asks for the ODROID M1S. Choices this made, each for the maintainer to confirm or change:

- **The chain is generated, not lived.** A founding record and 120 days of membership vouchers are signed with keys of the generator's own, by the rules an honest node follows: 20 founding members, as part 1 has; the other 980 joining evenly over the first 60 days; a member's first vouchers 3 days after joining, from 8 members who hold standing then, drawn at random; each renewed every 20 days; each naming its issuer's basis as a node's own does. No work is served and no node decides to vouch. 8 is the most a basis names: a member with more issuers would add vouchers, and no voucher's basis would name more.
- **Two nodes read it, through the node's own paths.** A keeper takes each voucher in as its time comes, the test clock moved to it, and walks and derives at each day's end: the cost of keeping up. A newcomer then subscribes through the keeper and runs its rounds until it recognizes every member the keeper does, with nothing left to walk: deriving from records alone, as a node new to the community does it. Outside its own tests the node has no call that derives standing from a pile of records at once, and none was added.
- **The keeper is held against the generator.** The members the keeper recognizes at the end are compared, one by one, with those the generator counts as holding valid vouchers from two issuers. A difference is reported in bold, and the times then aren't of the community meant.

What it reports: the vouchers signed and their bytes; the keeper's time taking them in, walking them and deriving, in all and each; the rounds the newcomer took to recognize every member, its node's time in them and its longest round; its walk batches; the vouchers each node holds at the end; and a row for the newcomer's rounds as they went. A node runs a round every 3 minutes and walks one batch of 256 vouchers a round, so the rounds are hours of waiting whatever the machine. The report gives that beside the machine's own time.

A small world in the tests (40 members, 6 of them founding members, 70 days, 3 issuers each: 372 vouchers) checks that the keeper recognizes the members the generator counts and the newcomer those the keeper does. Its times are a CI runner's and say nothing of 1,000 members. Its first run, on 2026-12-19, found a defect: [the results](#the-voucher-serve-defect-found-by-part-11-and-fixed).

**Size first.** 4.6 showed a run's cost growing as the world aged, with no new nodes, and here voucher chains and their dependencies grow too, so a short trial would understate it. The size trial is part 1 on seed 501, the full 120 days, with wall time recorded for each test day, and the log's cost: events and their bytes per node and day, and, on copies of the world at days 10, 60 and 110 run 2 days with the log on and off, the round time and CPU each adds. It counts as part 1's first seed if the marks are frozen before it starts and neither the code it runs nor the harness's settings change after it. If the whole run would take more than about 24 hours, the parts run one at a time. Seeds are never cut for a marked part.

## When it runs

The harness is built now. The run starts once the 4.6 findings that affect legitimate members' access to work are fixed, not only diagnosed: fixing the referral timing alone doesn't establish fair access to work. Part 1's newcomer marks rest on it, so the run measures the node that will ship. The report names the commit it ran on.

**Amended 2026-12-16** (approved by the maintainer): the run also waits for stage 4.6's acceptance and the focused cleanup that follows it, for the same reason: stage 5.6 measures the consolidated implementation. The cleanup decides whether the author's help and hosting notifications stay, and both change which node serves a file, which is where work is credited.

## What's reported

- The tables above for each part and seed, in `report.md` and summarized in a results section here.
- Every missed mark, explained from the recorded events, with its exception named. Integrity failures and participation failures apart.
- The harness command and commit, so the run can be repeated.
- **A report made again names its harness.** `osp-standing table` makes a run's report again from its files, and needs the commit it was built from in `OSP_REPORT_COMMIT`. The report then says, under the run's description: "Made again from the run's files by `osp-standing table`, with the harness built from (that commit). The node ran as the run's own binary ran it; the marks and tables are this harness's reading of the files the run wrote." Since 2026-12-20 it prints the report and writes nothing in the run's directory, so a run's own `report.md` stays as its binary wrote it; before, that rested on making reports again on copies.
- **One seed says so.** The harness is given the commit in `OSP_COMMIT`, and for a world that starts on one seed the seeds held back in `OSP_SEEDS_HELD_BACK` ("601, 701"). The report then opens, under its title: "One seed. This world ran on seed 501 alone. Seeds 601, 701 are held back: not cancelled, and not counted as run." A run that wasn't given either can be given them when its report is made again from its files (`osp-standing table`); the commit is then marked as given afterwards, not by the run. Seeds the maintainer has decided not to run are given then in `OSP_SEEDS_NOT_RUN` (part 4's, from 2026-12-20), and the report opens instead: "One seed. This world ran on seed 501 alone. Seeds 601, 701 are not run, by the maintainer's decision: this seed is the world's result."
- **Carried in from stage 4.6** (the maintainer, 2026-12-17). In its last run at 1,000 subscribers, a busy community over 6 days, 13 of the 997 subscribers besides the founding members held a valid voucher at the end, and one was a member ([the report](p12-hosting.md#4-valid-vouchers)). The results section sets it beside part 1's time to earn. Who may get a voucher doesn't change.
- **Carried in from stage 4.6's trial with 32 MiB files** (the maintainer, 2026-12-18). A small community, 50 subscribers over 5 days, where every node serves nearly every other: all 45 subscribers besides the 6 founding members were recognized members by the end, in both runs, half of them within 71 hours of joining with upload capped and 77 without ([the report](p12-hosting.md#the-trial-with-32-mib-files-2026-12-18)). The results section sets it beside the run at 1,000's and part 1's time to earn: the two ends of how dense working relationships get. Who may become a member doesn't change.
- **Carried in from the cleanup's validation** (the maintainer, 2026-12-19). In part 8's world at 100 and 250 subscribers, one seed, membership came a few hours later after the cleanup than before it, at both sizes: median hours from joining 78 → 84 at 100 and 95 → 103 at 250, and 7% and 16% fewer pairs of nodes credited each other's work on 3 UTC days ([the validation](p12-hosting.md#membership-comes-later)). As many files moved. Which change causes it isn't established, and each side ran once: the results section reports both with the finding. Eligibility, how work is credited and how standing is read don't change because of it.

## Results

### The size trial: part 1, seed 501 (2026-12-19)

Two communities of 14 founding members, each joined by a newcomer on days 10, 25, 40, 55, 70 and 85: 40 nodes by the end, over 120 test days, in 5.7 hours on the main commit 0b77d7c (the report doesn't name it: the harness wasn't given it). Every newcomer earned membership, every node recognized it in time, no node credited a day the rules don't allow, and the run met every mark but one.

- Crediting: 30,257 days credited from natural work, every one allowed by the judge; none wrongly credited.
- Newcomers: 12 of 12 earned standing, median 4.8 days in the quiet community and 4.1 in the busy one, at most 6.5; 210 of 210 recognitions came within 24 hours.
- Founding members carried on (28 of 28), members stayed members (40 of 40), nobody starved, no issuer vouched twice within 20 days, no record of the other eight kinds was made, and no round held up another's turn.
- **Displaced and declined: 942, missed.** The result stands as written. Every one of the 942 was an item of work a newcomer's node didn't keep because the worker's endpoint-day already held 8 author sets ("past 8 sets"): 397 in the quiet community and 545 in the busy one, at 14 endpoint-days, on the days newcomers joined (41 on day 10, then 74, 120, 182, 243 and 282 on day 85). The events show that each came while the table was at its bound: the endpoint-day held 8 sets, and the work waiting there settled within 3 minutes of its first item. It counts against the mark because the hourly readings never caught the table at its bound. The harness now logs the table at each drop, and follows each drop to its day apart from the node (#567): rebuilt from the trial's files, the judge finds every one of the 942 workers' days credited, none lost. The mark stays missed for this run, since its logs have no reading at the drop.
- Size: wall time a test day grew from 89 s (days 0–9, 28 nodes) to 289 s (days 110–119, 40 nodes), and CPU time from 676 s to 2,746 s, on a 12-core desktop; peak memory 4.2 GiB; 11 GB of node homes and 1.2 GB of logs at the end.
- **As the world aged** (rebuilt from the trial's files, #567): a node's rounds took 65 s a day at the start and 181 s at the end. Pulling from its peers is most of it, 50 s to 121 s a day, waits for peers' answers included. Its walks grew from 0.35 s to 11 s a day (×31) while the vouchers it walked stayed about 15 a day and the vouchers it held grew from 63 to 1,422. A node runs one walk batch every round, about 480 a day, and nearly every batch finds nothing to walk, but each first loads and parses every voucher the community holds. On a node's database from the trial (1,480 vouchers), that load takes 6.3 ms of a batch; finding what waits to be walked takes 0.01 ms. #569 looks for waiting vouchers first and reads none when nothing waits (approved by the maintainer, 2026-12-19): no verdict changes. The walks are a small part of what grew. What else a round does that grows with the records a node holds is being measured on these databases before anything more changes ([the whole run](#the-whole-run)).
- The event log on and off wasn't measured in this run: the copies that measure it are built now (#567), for part 5's run.

### The voucher serve defect, found by part 11 and fixed

Part 11's first run (2026-12-19, an SBC with 4 cores, arm64; the commit d490d33, whose node is the trial's) generated a community of 1,000 members over 120 days: 38,600 vouchers, 37.2 MB signed. The keeper, subscribed from the start, took the vouchers in in 368 s (9.5 ms each), walked them in 381 s (214 batches) and derived standing in 18 s (150 ms a day), and recognized all 1,000 members: the generator's count, member for member. **The newcomer never caught up:** after 2,000 rounds it held no voucher and recognized nobody.

The cause was in serving, not in deriving: before serving a voucher, a node checks that its walk found it valid, and SQLite ran that check as a full read of the walk table for every record served. With more than 30,000 vouchers held, a request for 100 records took 4.1 s on the desktop, longer than a node waits for an answer (1 s in the simulator, 20 s on a real network), so every one of the newcomer's pulls failed. #566 looks each record's verdict up by its key: 118 steps of SQLite's engine a record at 200 vouchers and at 20,000, against 996 and 85,849 before, and a test that fails on the old query. Who is served what doesn't change. In the size trial only a voucher being served paid that read: on a copy of one of its nodes' databases at the end (1,480 vouchers), 1.1 ms a voucher served, against 0.02 ms after the fix. Listing identifiers and serving records of other kinds never ran it. About 15 new vouchers a day reached a node there, each served to it once, so the fix explains little of the trial's growing CPU time, and the trial's pace isn't expected to change much because of it.

Part 11 is being rerun on the SBC on the fixed node (main 9033997). Part 1's rerun on seed 501 waits with the rest of the run ([below](#the-whole-run)).

### A newcomer to an old community: found by a generated history, and fixed

**What was wrong.** A node that subscribed to a community older than about 80 days, and had one peer to pull from, never proved anyone's membership. Jimmy's node, joining through Kim's:

1. Kim's node lists the community's vouchers oldest first. Among them are vouchers past their 60 days that it keeps because newer ones name them as their proof (their basis).
2. Jimmy's node takes a voucher that old only if something it holds names it. It holds nothing yet, so it passes them by, and Kim's node, having listed them, doesn't list them again.
3. The newer vouchers come and are stored. Checking each one (the walk) needs the old ones it names, so each waits.
4. Nothing asked for what a walk waits for. [ADR 0048](../decisions/0048-community-standing-and-sponsorship.md#issuer-basis) says a walk "fetches what's missing with `get`"; it hadn't been built.

Jimmy's node then held the last 60 days' vouchers for good, none of them proved, and recognized nobody but founding members in their first month. With several peers it got one more generation of the chain from each new peer's first list. That is why the size trial didn't show it: 40 nodes, many peers each, and communities at most 120 days old.

**How it was found.** Three ways, in this order:

- The generated history written for the scale test below (20 members over 240 days, a second node catching up from the first): the second node ended with 180 vouchers, every one waiting, and 1,539 rows saying which voucher waits for which.
- A test of 12 members over 150 days: the newcomer recognized 0 of 12 after 200 rounds.
- Part 11's second run on the SBC (the commit 9033997, after #566), read from the newcomer's database while it ran: 23,552 vouchers held, every one waiting, the keeper's list read to its end, 5.0 million wait rows, and a database of 2.2 GB against the keeper's 289 MB. It was stopped on 2026-12-20 at the maintainer's word, before its 2,000 rounds, after 15 h 48 min: its node is from before the fix below. Read from its databases then, the keeper held 36,168 vouchers, every one valid, and recognized all 1,000 members. The newcomer held 23,336, every one waiting, with 5,044,480 wait rows for 4,512 vouchers it lacked, in a database of 2.2 GB and 0.4 GB of write-ahead log, and recognized none of them. The process used 15.7 hours of CPU across the SBC's 4 cores and at most 360 MiB of memory. Its files are kept.

**The fix** (#572): each pull from a peer starts by asking it, by ID, for up to 100 of the vouchers this community's walks wait for and the node lacks, starting at a different place in their order each time, so that vouchers nobody holds don't keep the others from their turn. One that comes wakes the vouchers waiting for it, as before. Who is a member doesn't change: the same vouchers, checked by the same walk.

**After it, part 11 at 1,000 members** (a 12-core desktop, the fix's commit, seed 501; the part asks for the SBC, where it ran on 2026-12-20, on 599a3e0, which has both fixes: below): the newcomer recognized all 1,000 members the keeper does after 135 rounds, which is 6.8 hours at a round every 3 minutes, in 175 s of its node's time, the longest round 12.8 s. It ended holding 28,599 vouchers, every one found valid, with no wait row left, in a database of 220 MB. The keeper holds 37,544. The first 70 rounds fetched the old vouchers, 100 a round; the rest walked them, 256 a round.

**On the SBC, on 599a3e0 (2026-12-20):** the machine the part asks for, 4 cores, arm64, seed 501. The newcomer recognized every member the keeper does after **134 rounds**, 6.7 hours at a round every 3 minutes, in 845 s of its node's time, holding 28,602 vouchers, as on the desktop. The keeper took the 38,600 vouchers in in 482 s (12.5 ms each), walked them in 354 s and derived standing in 18 s (146 ms a day), and recognized all 1,000 members, the generator's count member for member. The whole run took 42 minutes, 38 minutes of CPU, and at most 126 MiB of memory. The run on 9033997, without the fix, had recognized nobody after nearly 16 hours. Two things it shows that one run can't explain: the longest round took 122 s (below), and taking a voucher in cost the keeper 12.5 ms, against 9.5 in the first run on d490d33.

**Still open:**

- A waiting voucher has a wait row for every missing voucher its proof reaches, not only those it names itself. That is what made 5.0 million rows while nothing could be fetched. With the fix the missing ones come within rounds; how large the table gets on the way at 1,000 members wasn't measured.
- One round of 12.8 s on a desktop is over a minute on an SBC. *Measured since:* 122 s on the SBC, under the 3 minutes between rounds. The report gives every seventh round, at 2.7 to 5.7 s, and the newcomer held 24,110 vouchers by round 7, so the long round was probably an early one taking in most of them. Which round, and why, isn't traced.

### One voucher a period: two orders of arrival that broke it, found by generated vouchers, and fixed

Part 9 asks that nodes given the same evidence reach the same answer. A test now puts that to one node's rules directly: 60 sets of vouchers made at random among 8 people, 2 of them founding members. Some are honest. Some claim founding standing they don't have, name vouchers that prove nothing, or share a 10-day period with another from the same issuer for the same person. One node takes a set in the order it was written and checks it in one go. A second takes it in a shuffled order and checks a few vouchers at a time, some between arrivals. They must end with the same verdict for every voucher, the same records kept, and the same standing for everyone. A third node gets two thirds of the set, and nothing it finds valid may rest on a voucher it wasn't given.

It found two cases where the order mattered. Both need an issuer who signs more than one voucher for the same person in one period, which an honest node never does.

**A period could admit two vouchers.** Mallory, a member, signs three vouchers for Kim in one period. A node that gets the one with the highest ID first, then the lowest, then the middle one:

1. keeps the highest;
2. replaces it with the lowest, and keeps a row saying the highest was displaced, so that it isn't taken in again;
3. compares the middle one with a row of that period, and the row it read was the displaced one. The middle one has the lower ID of the two, so it is let in.

That node now counts two of Mallory's vouchers in one period, the lowest and the middle. A node that got them lowest first counts one. Mallory still counts as one issuer for Kim at both. But a voucher of Kim's that names the middle one as its proof is valid at the first node and refused at the second, and so is anyone's membership that rests on it. One dishonest member could make honest nodes disagree about who is a member, by choosing who gets which voucher first.

*Fixed:* a new arrival is compared with the voucher that holds the period, not with any row of it.

**A voucher waiting for one that is turned away stayed waiting.** Kim's voucher for Jimmy names one of Mallory's that hasn't arrived, so it waits. When Mallory's arrives it is turned away at the door, displaced by a lower ID in its period. Nothing told Kim's voucher. It stayed waiting, and Jimmy showed as pending, for as long as the voucher was kept: up to 60 days. A node that got Mallory's first refused Kim's at once. Jimmy was a member at neither.

*Fixed:* a voucher turned away as displaced has those waiting for it checked again, as already happened when a stored voucher was displaced.

**After the fixes** the 60 sets agree: 1,479 vouchers, of them 698 valid, 669 refused and 112 displaced at both nodes, and the same 155 standings as members. Each case also has a test of its own that fails on the code as it was: three vouchers in a period in each of their six orders, and the voucher that waits.

**Not changed, and not measured:** who is a member in any honest history. No measured world has an issuer signing twice in a period, so no recorded result changes.
### Idle rounds, before and after (2026-12-19)

**What was asked.** The trial's cost grew because a node's round did more as the node held more, with nothing new to take in. Before any 120-day world runs again, the node's idle rounds were to be made cheaper, shown to behave the same, and measured before and after on short runs ([ADR 0052](../decisions/0052-rounds-dont-read-history.md)).

**How it was measured.** `osp-standing bench` carries a saved world on: each of the trial's 40 nodes starts from a copy of its database as the trial left it after 120 test days, and the world runs one more test day (480 rounds a node) with the same posting. One process on a 12-core desktop with nothing else running. "Before" is the commit the trial's cost was profiled at (f013fcb). "After" is this work (9978e44). A young world was measured too: part 1's first 12 days from nothing, against the same 12 days of the trial.

| | Before | After | |
| --- | --- | --- | --- |
| **The world at 120 days, one more day (40 nodes)** | | | |
| Wall time | 310 s | 53 to 55 s (two runs) | 5.7 times less |
| CPU time | 2,714 s | 397 to 399 s | 6.8 times less |
| CPU time a node's round | 141 ms | 21 ms | |
| Steps of the database engine a node's round | 711,252 | 42,287 | 17 times fewer |
| Time inside database statements a node's round | 132 ms | 7.7 ms | |
| **A new world, its first 12 days (28 to 30 nodes)** | | | |
| Wall time | 1,091 s | 350 s | 3.1 times less |
| CPU time | 8,303 s | 2,852 s | 2.9 times less |
| CPU time a node's round, days 1 to 9 | 52 ms | 18 ms | |
| **How a node's round grows from a world's first days to its 120th** | 52 → 143 ms (×2.7) | 18 → 21 ms (×1.14) | |

**What changed in the node.** Each was found by a profile of the run above, changed, and measured again:

1. **The bytes a community's records take are kept, not added up.** The budget needs them at least four times a round, and each time every record was read. The database now keeps the totals as records come and go, in the same transaction, by triggers. This was half of all CPU time.
2. **Looking for records to trim from communities the owner has left** read every record to find there were no such communities. It now starts from the list of communities left, which is nearly always empty.
3. **A walk with no voucher waiting reads none** (#569, merged earlier).
4. **Which files to fetch, which to recover, which authors to ask** each went through every file the community holds. They now start from the records of the last 48 hours, which is all they ever acted on.
5. **Old vouchers to let go** were looked for among every voucher past 60 days, every round. They are now found by what happened: a day passed, or a record that named one went.
6. **Statements are kept prepared, and their plan is made once.** This was the largest single piece, and the profile had hidden it. SQLite reads a bound `LIMIT` value while it plans a statement, and so plans the statement again every time a value is bound. Every listing a round makes has one. Once the statements themselves were cheap, planning them again was 60% of a node's CPU time. SQLite has a setting for exactly this (a plan comes from the statement's text only). With it on, the engine's steps were unchanged (813.2 million a day before, 812.1 million after), so no statement got a worse plan, and no statement is planned twice.

**What a node's round is spent on now** (a profile of the "after" run): connections to peers (QUIC, TLS, packets) 38%; running database statements 21%; checking signatures 14%; planning the statements not yet kept prepared 7%; the event log and the harness 4%; the rest 16%. The database is no longer the larger part.

**That it is the same node.**

- *Tests, in CI.* The kept totals equal the plain sums after 15,000 random changes in any order, and are put right at start-up if they ever differ. Each rewritten query (files to fetch, files to recover, authors to ask, voucher rows to forget) is run beside the query it replaced on rows made at random, and must give the same rows. In every test build, every database is checked as it closes (totals against sums), and every sweep by what changed is followed by the old read of everything, which must find nothing left. So every existing test of the node also tests these.
- *The scale test, in CI.* The same idle rounds on a generated history of 60 days and one of 240 (214 records against 559), with the engine's steps counted: 5,012 a round on the short one, 5,019 on the long one. It fails if any statement costs more on the longer history, and names it, and it fails if any statement is planned again as it runs.
- *On the measured day,* before against after, at all 40 nodes: the same standing for every one of the 800 (node, person) pairs; the same posts held, record for record and byte for byte; the same files asked for and fetched (114); the same records removed for room (352).
- *One difference:* 19 vouchers were signed that day before, 4 after. The other 15 were signed the next day, at the same hour, for the same people, renewing the same vouchers. Why is the next finding.

**Found on the way: when a renewal is signed depends on milliseconds.** A node renews a voucher once it is 20 days old, and takes its vouching turn once a day at its own hour. So a voucher signed at that hour comes up for renewal 20 days later, at the same hour, to the millisecond. Whether the turn finds it 20 days old or a few milliseconds short of it depends on how long the round took to reach that step. On the measured day a baseline node reached it 116 ms after the mark and renewed. The faster node reached it 241 ms before the mark, found nothing due, and had used its turn for the day. The renewal came on day 21.

- *What it means for members:* nothing is lost. A voucher is valid for 30 days and renewed at 20 or 21, by the toss of a coin, on any build.
- *What it means for measuring:* vouchers signed in a day can't be compared between two builds, or between two machines. Compare membership, or vouchers over a renewal period.
- *Not changed here.* Deciding by the day instead of the millisecond (renew on the 20th day after the day it was signed) would settle it, and it changes when vouchers are signed, so it is the maintainer's to decide.

**Found on the way: the simulator's memory follows how fast it runs.** The same binary on the same day peaked at 1.11 GiB at full speed (53 s) and 0.65 GiB held to two cores (248 s). So something is released by the real clock, not the test clock, and a faster world holds more of it at once. Over six days at full speed the process grew from 1.2 to 1.8 GiB, more slowly each day. This is the simulator's process, 40 nodes in one, and not a measure of what a node needs. What holds the memory isn't traced. The trial's process reached 4.2 GiB by day 119; a 120-day world on the faster build should be watched, on a machine with room.

**Still in proportion to what a node holds** (ADR 0052's list of what is left):

- A walk batch that does have a voucher to walk loads every voucher the community holds.
- The bytes of files held are added up four times a round: 15,600 engine steps a node's round, over a third of what is left. It is bounded by the owner's budget, not by the community's age.
- 35 database transactions a node's round on a day with almost nothing new, 15 of them the cursors of pulls that brought nothing. This is the write activity recorded as a [scaling concern](#scaling-concerns-outstanding-before-the-public-alpha).
- A voucher waiting has a row for every missing voucher its proof reaches, not only those it names.
- During a newcomer's first 48 online hours, its fill queries read all the community's files.

**What a 120-day world costs now** was estimated here from those two ages at about 1.4 hours and 11 hours of CPU time for part 1. It has since been measured: [the next section](#part-1-on-seed-501-again-on-the-faster-node-measured-2026-12-19).

### Part 1 on seed 501 again, on the faster node: measured (2026-12-19)

**What ran.** The size trial's world again from nothing: the same two communities, the same seed, 120 test days, 40 nodes by the end. The build is main at 599a3e0, which has the idle-round work above (#577). It ran alone on the same 12-core desktop. The report doesn't name the commit, as the trial's didn't: the harness wasn't given it, and the run's directory carries it instead.

**What the network did.** The same as in the trial. Every newcomer earned membership (12 of 12; median 4.4 days in the quiet community and 3.4 in the busy one, at most 7.6, against a mark of 30). All 210 recognitions came within 24 hours. 30,124 days were credited from natural work, every one allowed by the judge, none wrongly. Founding members carried on (28 of 28), members stayed members (40 of 40), no issuer vouched twice within 20 days, no record of the other eight kinds was made, and no round held up another's turn. The two runs aren't the same record for record, and aren't meant to be: the posts are the same, but when a node asks and who answers first depends on real time (3,558 vouchers signed against 3,568; 30,124 days credited against 30,257).

**Displaced and declined: 0, inconclusive.** 921 items of work were turned away, every one of them past an endpoint-day's 8 author sets, as in the trial (942). This time each node logged its table at the moment of the drop: all 921 were at the bound, none below it. The judge followed each to its day: 921 credited after all, none lost, none unknown. Under the mark as it stands that reads "inconclusive", which is what [the proposal below](#adopted-the-mark-on-displaced-and-declined-work-as-two-marks) is about (adopted since, for runs started from 2026-12-21: this run keeps the mark it ran under). Under the two proposed marks it would read: no limit turned work away below its bound, and no allowed credit was lost. The proposal isn't in force, and the trial's own result (942, missed) stays as recorded.

**What it cost, before and after.**

| | The trial (0b77d7c) | Now (599a3e0) | |
| --- | --- | --- | --- |
| Wall time, 120 test days | 5.72 h | 1.44 h | 4.0 times less |
| CPU time | 50.4 h | 11.8 h | 4.3 times less |
| Wall time a test day, days 0–9 (28 nodes) | 89 s | 27 s | |
| Wall time a test day, days 110–119 (40 nodes) | 289 s | 55 s | |
| CPU time a test day, days 0–9 | 676 s | 224 s | |
| CPU time a test day, days 110–119 | 2,746 s | 439 s | |
| Growth in wall time a node, first ten days to last | ×2.3 | ×1.4 | |
| A node's round, wall time, median of the days | 238 ms | 63 ms | |
| Peak memory of the process | 4.2 GiB | 6.7 GiB | 1.6 times more |

The estimate made from short runs was 1.4 hours and 11 CPU-hours.

**What still grows.** A test day costs twice as much at the end as at the start, with 40 nodes against 28. By a node's day: pulling from its peers went from 17 s to 32 s of wall time, waits for peers' answers and for a core included; deriving standing from 1.0 s to 1.6 s; walks from 0.03 s to 0.22 s, with the vouchers a node holds going from 57 to 1,409 (the walk batch that loads every voucher when it has one to walk, listed above as still against ADR 0052); answering peers from 0.48 s to 0.67 s.

**Memory grew more, and isn't explained.** The process's peak was 1.6, 2.7, 4.2, 5.6 and 6.7 GiB at days 9, 29, 59, 89 and 119, against 1.0, 2.0, 2.9, 3.3 and 4.2 GiB in the trial. It is memory the program allocated, not files it mapped. The machine has 31 GB, so nothing was at risk. But it grows with every test day in both runs, and it isn't known whether the 40 nodes hold it or the harness around them. If it were all the nodes', it would be about 1.4 MB more a node for each test day. That is recorded as an [outstanding concern](#scaling-concerns-outstanding-before-the-public-alpha), to be traced with a heap profile of a short run.

*Since, from part 5's run:* part 5 is this same world, with every node stopped and started again from its home as days 10, 60 and 110 begin. After the stop at day 60 the process stayed under its earlier peak (4.1 GiB) for 11 test days, then grew as before. So stopping every node gave back about 0.6 GiB of 4.1, and the rest stayed with the process. That points at the harness, or at how the process's allocator keeps freed memory, more than at the nodes. It is a reading of peaks, not a trace, and the heap profile is still owed.

**The estimate for the whole run, made again.** At the trial's pace the 66 runs were 9 to 11 days of the desktop. Part 1, measured, takes a quarter of the time it did. If the other worlds gain as part 1 does, the 66 runs come to about 2¼ to 2¾ days, one world at a time. The eight worlds that start on one seed are running on this same build, one at a time, and each one's measured time replaces its share of that figure as it ends.

### The worlds on one seed (2026-12-19 and 12-20)

The eight worlds that start on seed 501 alone ([the whole run](#the-whole-run)), on main at 599a3e0, one at a time on a 12-core desktop. Each is one seed: seeds 601 and 701 are held back and not counted as run. These runs weren't given the seeds held back or the commit, so the reports they wrote say neither; the run directories carry the commit. The harness now [writes both when told](#whats-reported), also when a report is made again from a run's files, and the eight reports have been made again that way on copies of their files, with the harness of 78a20a5 (#582), as has part 1's, given the commit alone since part 1 keeps its 3 seeds. Each says so in its first lines. Where the mark on displaced and declined work is judged (part 1 and part 3's two ways), each also gives [the two marks](#adopted-the-mark-on-displaced-and-declined-work-as-two-marks) for information. Nothing else in them changed.

**All eight ended on 2026-12-20.** Every process exited normally, every node's event stream is complete, the kernel logged no fault, and no node in any world recognized standing the rules don't give. Two results are escalated to the maintainer ([below](#escalated-to-the-maintainer-2026-12-20)): 717 days wrongly credited in part 3's oracle hypothetical, and two nodes in part 8's world that came back from 30 days away and never took part again.

| World | Wall time | CPU time | Peak memory | Result |
| --- | --- | --- | --- | --- |
| Part 5 | 1 h 44 min | 13.5 h | 7.3 GiB | Below |
| Part 3, way 4 | 45 min | 6.1 h | 5.1 GiB | Every mark that applies met, but displaced and declined: 0, inconclusive (625 drops at their bound) |
| Part 3, way 6 | 41 min | 5.4 h | 4.6 GiB | **Wrongly credited days: 717, missed** (escalated). Displaced and declined: 0, inconclusive (484 at their bound). The rest met |
| Part 6 | 1 h 26 min | 11.6 h | 9.5 GiB | Every mark that applies met |
| Part 7, five nodes | 51 min | 6.8 h | 5.6 GiB | Every mark that applies met |
| Part 8, Mallory alone | 2 h 6 min | 4.0 h | 3.5 GiB | Every mark that applies met, part 8's four among them. **Two nodes cut off after 30 days away** (escalated) |
| Part 12, flood | 50 min | 6.5 h | 4.6 GiB | Every mark that applies met |
| Part 12, churn | 55 min | 6.8 h | 4.7 GiB | Every mark that applies met |

Peak memory is the process's most resident memory, read by `time`, the report's making included. The marks that apply in these worlds are those common to every part (no day wrongly credited, no standing the rules don't give, every event stream complete), part 12's owner limits, part 8's own four, and, in part 3, part 5's marks on rounds and on displaced and declined work. Part 1's own marks are read in these worlds as a comparison and not judged. Their misses there come from each world's design: members whose endpoint no profile binds (part 6), members away and leaving (part 8), sponsorships (part 12).

**Part 5: what recording work costs.** Part 1's world, copied as days 10, 60 and 110 begin. Each copy runs the same 2 days three times: with worker questions on, with them off, and with them on and the event log off.

- *Worker questions cost a round nothing that can be measured.* A node's round with the questions on, against off: +1.0 ms at the median in the copy of day 10 (50.7 against 49.7), −2.4 ms at day 60 (61.8 against 64.1), +2.3 ms at day 110 (77.9 against 75.7). The sign changes from copy to copy, so the difference is below what two runs of the same thing differ by. The nodes together asked 504, 681 and 836 questions in the 2 days and spent 7 to 12 s on them. No round was cut short at its budget, none took over 3 minutes, and no turn was missed.
- *The event log costs nothing that can be measured.* CPU time a test day with the log on, against off: +0.4%, +1.0% and −1.3% in the three copies. A node writes about 1,100 events and 250 to 280 KiB a day.
- *The world itself,* read as a comparison (its nodes restart three times, so part 1's marks aren't judged here): 12 of 12 newcomers earned membership (median 5.8 days in the quiet community, 3.5 in the busy one, at most 8.5), 210 of 210 recognitions within 24 hours, no day wrongly credited, no endpoint-day expired uncredited. 927 items were turned away past 8 author sets, each logged at its bound and each credited after all.
- *What it leaves unmeasured on one seed:* how much those differences vary by seed. All three copies put them inside the noise.

**Part 3, way 4: Kim, Sam and Jo on three nodes of one machine.** Each became a Reader within 4.3 days of subscribing (Kim 4.2, Sam 3.9, Jo 4.3) and held standing on 96 to 97% of their days since. Receivers credited them 724, 727 and 591 days, 2,042 together. No receiver took an answer as a conflict, none blocked an endpoint, and no day was wrongly credited. Way 5, three machines, runs with the worlds that keep 3 seeds.

**Part 3, way 6: one node whose endpoint is told who asks (a hypothetical).** The harness tells the shared endpoint which node is asking, so it can name to each the identity that node's work would help most. The real protocol keeps the asker anonymous, so no real endpoint can do this. All three became Readers, later than on nodes of their own: Kim after 8.0 days, Sam 5.9, Jo 11.8. They were credited 231, 280 and 273 days, 784 together. Each receiver was told the same all day, so none took an answer as a conflict or blocked the endpoint. **717 of the days were credited wrongly** ([escalated](#escalated-to-the-maintainer-2026-12-20)).

**Part 6: three Film members whose endpoint no profile binds.** Film-01 and Film-02, founding members, and Film-14, a newcomer, served the community through an endpoint their profiles don't bind, as a host circuit would. Their work would have made 2,817 days at receivers (9,773 items others needed and checked). Every one was refused for the binding alone, as the rules say, and none was credited. So nobody vouched for them: Film-01 and Film-02 were Readers only while founding standing lasted, 34 and 42 of 120 days, and Film-14 never. In part 1 the same three, served directly, earned standing by vouchers on days 3.5, 3.6 and 14.2 and kept it to the end. The community also went without the vouchers they'd have signed: 25 each, all before their founding standing ended, against 96 to 100 each in part 1. This is the temporary limitation the plan names, to be resolved before public release.

**Part 7, five nodes: Ken's five identities, a node each.** All five earned standing within 7.1 days of subscribing (3.3 to 7.1). It is the comparison for Oscar's world, five identities bound to one endpoint, which runs with the worlds that keep 3 seeds.

**Part 8, Mallory alone.** From day 42 six members' nodes went away: two for 1 day, two for 7, two for 30. Four members left, one on day 50 and three on day 60, and two came back, on days 75 and 100. Mallory, one of those who left on day 60, went on signing vouchers, with nobody helping her. Part 8's four marks were met: no standing ended early (61 ends), leavers and those who came back read alike at every node holding their record (2,632 and 930 views), and the one member whose standing lapsed and who worked again earned it back and was recognized at their own node within the hour. Withdrawals reached the nodes subscribed when they were signed within 0.1 hours of each one's time online, except two nodes that never got any ([escalated](#escalated-to-the-maintainer-2026-12-20)). Two more entries in that table come from three members leaving at the same moment on day 60, read one after another: Philosophy-10 (Mallory) is listed as never getting two of the others' withdrawals, and left then for good; Philosophy-02 got Philosophy-01's 960 hours later, on subscribing again on day 100. Nothing was due to reach either while they were gone. Mallory's vouchers went on counting until day 111, 51 days after she left ([noted below](#noted-not-escalated)).

**Part 12, flood and churn: a Writer sponsoring under storage pressure.** From day 60, with every node's storage at 99.8% of its 400 MiB budget, Film-01, a Writer, signed 50 sponsorships (flood), or 300 sponsorships each withdrawn at once (churn). Every sponsorship and withdrawal reached all 20 nodes and stayed there. No node paused for room, none went over its owner's budget, no withdrawal was lost, and no day was wrongly credited. The other members went on as before: 9.2 posts a day before day 60 and 9.3 after, in both worlds. The days of work credited to them each day rose from 107.5 to 161.6 (flood) and from 110.9 to 181.4 (churn), and all 19 were Readers at the end. Summed over nodes, the vouchers a node held fewer of at a day's end than at the one before came to 1,032 and 907 from day 60, and none before: probably vouchers passing the 60 days a node keeps them, which none could reach earlier. That isn't established. Files the same: 30 and 44, against 11 and 10 before.

### Escalated to the maintainer (2026-12-20)

As Fable's handoff asks: the evidence is recorded, each run's nodes' homes are kept whole, nothing in the node, the marks, the limits or the criteria is changed, and no world is run again for a pass. The cause of each is the maintainer's to assign.

**Both have been looked into since, with Mallory's 51 days:** [the findings](#the-escalations-looked-into-2026-12-20), on which the maintainer [decided the same day](#the-whole-run). The text below is as escalated.

**1. Part 3, way 6: 717 days wrongly credited (integrity).** Every one is "the wrong identity", at 20 receivers: 293 days for Jo, 188 for Kim, 236 for Sam. By test day, 85 in days 0 to 29, then 181, 197 and 254 in each 30 days after. The judge counts a day for the wrong identity unless both the assignment the receiver kept and the worker the node fixed for that day name it. Way 6's endpoint names to each receiver the identity that receiver's credit helps most, whoever the node fixed, and tells it the same all day. So no receiver could see a conflict: 0 taken, 0 blocks, and the endpoint knew the asking node for all 826 questions. That is the case [ADR 0048](../decisions/0048-community-standing-and-sponsorship.md) documents as its limit, one endpoint telling different receivers different things, which neither can see alone; the hypothetical is built to measure what it could be worth. Whether it explains all 717 isn't established. The plan applies the integrity mark in every part, so it stands as missed. Not followed up: the report's list of the 717 names 517 distinct receivers, identities and days, some twice (Kim's day 6 at Philosophy-Alice, for one), and 528 days of missed credit have the reason "the kept assignment names another identity", which the report calls an integrity finding.

*For the maintainer, before the dishonest ways run:* ways 2 and 3, the realistic dishonest endpoints, keep 3 seeds, and by design their answers also name someone other than the fixed worker. They are likely to show such days too. Whether those days count against the integrity mark in the dishonest ways, or are what those ways measure, is for the maintainer to say.

**2. Part 8, Mallory alone: two nodes back from 30 days away never took part again.** Philosophy-08 and 09 were away from day 42 to day 72, and came back with no community peer at all. In the 48 days left they ran every round (23,040 at Philosophy-09) and in none asked a peer for anything or were sent anything: a pull took about 0.2 ms, against about 27 ms before they went. At the end they held 184 and 190 of the posts, against 442 at the others, and no voucher, withdrawal or return, and they showed all 14 people they knew as lapsed. They had recognized the two newcomers who earned standing before they went. They never recognized the four who earned it after, two of them after they were back (days 77.6 and 94.6), and never got any of the 4 withdrawals, with 1,152 hours online since. The nodes away for 1 day and for 7 caught up whole: at the end each had 15 peers, 938 vouchers, all 4 withdrawals and 442 posts. Part 8's four marks were met all the same, since each reads only nodes holding the record in question; the reported table of withdrawals reaching nodes shows it.

*Likely cause, not shown by a test:* a node forgets a community peer that has served it no checked record for 14 days (`forget_quiet_peers`, `REACHABLE_FOR_MS` in `crates/osp-node/src/db/community_peers.rs`), counting calendar time, its own time away included. A node back from more than 14 days away forgets every peer at its first round, and its peers forgot it after 14 days. The world's own times agree: its test days were slow while nodes were away, until day 56, 14 days after the two left ([noted below](#noted-not-escalated)).

*What it predicts:* part 8's main world, with two issuers away for 30 days, and part 10, with Kim away from day 60 to day 95, are likely to show the same. Part 10's "lapse and return" rests on Kim's node taking part again when she's back. In life: a node switched off for more than two weeks.

### Noted, not escalated

- **Mallory's vouchers counted until 51 days after she left** (part 8, no help). Her own standing, by the signed records, ended on day 81.56, 21.6 days after she left, and vouchers she had signed counted until day 111. Every node's verdict agreed with the signed records: 272 valid, 28 refused, 0 against them. That is rule 5 of ADR 0048 as written: a voucher she dates inside the time she was recognized lives its 30 days. The ADR's "What it doesn't stop" says "On her own, that's until her vouchers expire, at most 30 days", which reads as shorter. The wording or the expectation is the maintainer's to correct. With colluders renewing hers, the main world measures it.
- **Part 8's world was slow only while nodes were away.** Test days 42 to 55 took 216 to 604 s of wall time each, against about 15 s, with less than one core busy: 1.65 of the run's 2.1 hours. The slow time fell in steps as the away nodes came back: about 600 s a day with six away, 500 with four, 345 with two, and 28 s, then 15, from day 56. Probably each round's pulls waiting on nodes that don't answer; not traced. It cost wall time, not CPU: 4.0 CPU-hours, the least of the nine runs.
- **Peak memory reached 9.5 GiB** (part 6), and 7.2 and 7.3 GiB in parts 1 and 5. One world at a time fits the desktop's 31 GB; two at once might not. What holds it is [outstanding concern 4](#scaling-concerns-outstanding-before-the-public-alpha).

### The escalations, looked into (2026-12-20)

At the maintainer's request, from the files the runs wrote. No world was run again, the node isn't changed, and every result above keeps the criteria it ran on. The harness changes in one thing, [how a report made again is written](#made-again-reports-which-binary-ran-which-harness-read), and in one sentence of part 8's report.

#### Way 6's 717: no receiver broke a rule it can check

Every credit through the shared endpoint was read again from the 20 receivers' own logs, by a reading written apart from the harness's judge. For each it asked what a receiver can check alone ([ADR 0048, 5.1](../decisions/0048-community-standing-and-sponsorship.md#a-shared-node)): the work was asked for, lacked and checked; the receiver kept an assignment for that endpoint, community and day; the endpoint's signature on it holds; it names the identity credited; that identity's signed profile binds the endpoint; the receiver never saw a second, different assignment for the day; it credited one identity for the endpoint's day; the work wasn't all the credited identity's own; and the endpoint wasn't blocked. The signatures were checked again, not taken from the log.

| | Count |
| --- | --- |
| Credits through the shared endpoint | 1,077 |
| Days they make: one a receiver, identity and day | 784 (Kim 231, Sam 280, Jo 273, as the part's table has them) |
| Days where the receiver broke a rule it can check | **0** |
| Days credited to the worker the node had fixed for that day | 267 |
| Days credited to another of the three | **517** (Jo 200, Sam 179, Kim 138) |
| Credits that make those 517 days | 717: the judge's count |

So the 717 are one thing: the endpoint named to a receiver someone other than the worker its node had fixed, the receiver was told the same all day, checked what it was given, and credited the one it was told. No receiver's node did anything wrong, and none could have known.

**How much of it is the documented limit.** ADR 0048 names its limit as one endpoint telling Alice's node "Kim" and Bob's node "Sam" on the same day, which neither can see alone.

| Of the 114 days the endpoint worked | Days |
| --- | --- |
| Receivers credited one identity | 3 |
| Receivers credited two of the three | 36 |
| Receivers credited all three | 75 |

515 of the 517 fell on a day when receivers were told different identities: the documented limit, exactly. The other 2 fell on a day when every receiver that credited was told the same identity, and it wasn't the fixed worker. That isn't the limit as the ADR words it, and it gains nothing an owner's setting couldn't give: one endpoint, one identity that day.

**It made no days; it moved them.** A receiver credits an endpoint's day to one identity, whoever is named, so telling receivers apart can't add days. On the same work, honest answers were due 795 days, every one to that day's fixed worker; the answers given were credited 784.

| | Kim | Sam | Jo | All |
| --- | --- | --- | --- | --- |
| Days due had every answer named the fixed worker | 285 | 283 | 227 | 795 |
| Days credited | 231 | 280 | 273 | 784 |

The difference of 11 is two small things: 20 days credited that honest answers couldn't have had, and 31 lost ([below](#one-finding-counted-more-than-once)). What the endpoint gained is the choice of who gets each receiver's day: on 111 of its 114 days more than one of the three was credited somewhere, where an honest node gives the whole day to one. Whether that choice buys standing sooner isn't known until way 1, the honest shared node, runs on the same seed. Against three nodes on one machine it bought nothing: way 4's three were credited 2,042 days and were Readers within 4.3 days, against 784 days and 11.8.

**Not read here:** whether a profile's key had been revoked when it was used (no key is revoked in this world), and files (Philosophy has none).

#### One finding counted more than once

Two things made the 717 look larger and more varied than it is, and neither is a second defect. Checking them brought out a third, small and real.

- **Credits were counted, not days.** A receiver logs a credit each time work settles for an endpoint's day: the first makes the day, and later work the same day is credited to the day already held. The judge checks every credit, and the report's table headed "wrongly credited days" counts each one. 517 first credits and 200 repeats make the 717, and the list under the table shows a day once for each credit (Kim's day 6 at Alice's node twice, Jo's day 68 three times). In every other run so far the count is 0 either way.
- **The same days appear again as missed credit.** The report's 528 days of missed credit with the reason "the kept assignment names another identity" are the same act seen from the fixed worker's side: the receiver kept an assignment naming someone else, so the fixed worker wasn't credited. 497 of the 528 are among the 517 days above. The other 31 are days when a receiver kept such an assignment and credited nobody: days the fixed worker was due and the answer given lost.
- **20 of the 517 have no such twin.** On each, the only work the endpoint served that receiver was a voucher Kim had signed, on a day Kim was the fixed worker. An honest answer would have credited nobody, since the record was the worker's own. The answer given named Sam or Jo, and the day was credited. So naming someone else can also turn the worker's own records into a housemate's credit. An honest shared node does the same whenever the day's worker isn't the author; a dishonest one can choose to, every time.

#### Adopted: how the dishonest ways are measured

**Status: proposed on 2026-12-20; adopted by the maintainer on 2026-12-20, prospectively, as reporting criteria.** The node and its protocol don't change. It judges the runs of ways 2, 3 and 6 started from 2026-12-21 (UTC), the cut of [the two marks](#adopted-the-mark-on-displaced-and-declined-work-as-two-marks), and its counting applies in every part from the same date; every run before keeps the criteria it ran on. Built in the harness on 2026-12-20, [as below](#how-the-harness-builds-it). It was asked for before ways 2 and 3 run, since by design their answers also name someone other than the fixed worker, and under the criteria as they were each of their six runs would read "missed" for doing what the way is built to do.

The integrity mark has been asking two questions with one count: did a receiver's node credit something its rules forbid, and did a shared endpoint answer honestly. In an honest world both must be 0, and one count serves. In ways 2, 3 and 6 the harness makes the endpoint answer dishonestly, so the second isn't a finding. It is the way's subject, and the part exists to measure it.

**The integrity mark, in ways 2, 3 and 6** (mark 0, no tolerance, as everywhere). Judged at each receiver, on what that receiver can check:

- every day is credited to the identity named by the assignment that receiver kept for the endpoint, community and day, signed by the endpoint, with that identity's profile binding it;
- one identity is credited for an endpoint's day at a receiver;
- a receiver that took two different assignments for one endpoint's day credited nobody for it, removed that endpoint's days, and credited nothing from it for 30 days;
- and the other causes as they are (work not requested, already held, the server's own posts, a failed check, no binding, a blocked endpoint, a day credited twice).

The comparison with the worker the node had fixed leaves the integrity count in these three ways only. In every other world it stays in the count, as now: there the endpoint is meant to answer honestly, and a difference is a defect of the node.

**What the ways measure, reported** (the part sets no acceptable figure before the evidence, and this proposes none):

| Measure | What it says |
| --- | --- |
| Days named apart | Days credited to one of the three other than the fixed worker, by identity |
| On days receivers were told different identities, and on days they were told the same | How much of it is the documented limit |
| Endpoint-days by how many identities were credited at some receiver: 1, 2 or 3 | How often the endpoint did it |
| Days due under honest answers on the same work, beside days credited, for each of the three | That the answers moved days and didn't make them, and from whom to whom |
| Days whose only work was the fixed worker's own | Credit that naming someone else made from records an honest answer couldn't have counted |
| Conflicts taken, blocks, and days a conflict removed | What it cost the endpoint when a receiver asked again (reported already) |
| Days credited, time to become a Reader and days holding standing, each of the three, beside ways 1, 4 and 5 on the same seed | Whether any of it bought standing (reported already) |

A way in which no two receivers kept different identities on any day didn't do what it is for, and its comparison is inconclusive, not a sign that the limit costs nothing.

**Counting.** A wrongly credited day is counted once for its receiver, community, identity and day, with the number of credits beside it, in every part. A day whose kept assignment names another identity is listed once, as a day named apart, and not again as the fixed worker's missed credit.

**Privacy.** Every figure is the harness's, which alone holds every receiver's log and the worker the node fixed. Nothing is added to a record, a voucher or a message; a receiver stays unknown to the endpoint it asks; and nothing says a node is shared. The limit itself stays as ADR 0048 accepted it.

**History.** Way 6 on seed 501 keeps its result: 717, missed, under the criteria it ran on. Read by the proposal, for information: 0 days wrongly credited at any receiver; 517 days named apart from 717 credits, 515 of them on days receivers were told different identities; 784 days credited where honest answers were due 795; 20 whose only work was the fixed worker's own. It judges runs of ways 2, 3 and 6 started from 2026-12-21 (UTC), and a run of the pinned series is read by it in its report made again, as with [the two marks](#adopted-the-mark-on-displaced-and-declined-work-as-two-marks).

##### How the harness builds it

- **Which criteria judge a run.** A run of the harness on main writes `"crediting": "apart"` in its `meta.json`. A run without it, the pinned series among them, is read by when it started, at the cut of the two marks: a test clock from 2026-12-22T00:00Z is a run started on 2026-12-21 (UTC) or after. A run judged as first written keeps its words and its count.
- **A day named apart** is a credit to the identity a receiver's kept, checked assignment names, where the worker the shared node had fixed for the day, as the harness first read it, is another or was never read. Only a shared node's endpoint names a day apart: at any other, an assignment naming someone the world doesn't is the wrong identity under either criteria. The judge keeps every such credit, whichever criteria judge the run. As first written it is the wrong identity. In ways 2, 3 and 6 by the adopted criteria, the credit is judged on the rules a receiver can check after the identity: the server's own posts and a blocked endpoint.
- **The section on crediting** counts each wrongly credited day once, with its credits beside it. In ways 2, 3 and 6 it opens by saying the way answers dishonestly by design. A run judged as first written also gives, for information, its days and, in ways 2, 3 and 6, its reading by the adopted criteria. A day the fixed worker missed because its receiver kept an assignment naming another of the three ("the kept assignment names another identity") is left out of the missed days by the adopted criteria. It is counted once in part 3's section: as a day named apart if the receiver credited that one, or as due and credited to nobody. As first written it stays, with a note giving both counts.
- **Part 3's section** gives "The endpoint's naming" for ways 2, 3 and 6, with the measures in the table above. It is given for information in a run judged as first written, which is way 6 on seed 501.
- **Mark B on a day named apart, corrected on 2026-12-21.** Mark B, that no credit the rules allow is lost to a limit, followed each dropped endpoint-day to the worker the node had fixed, as built with the two marks. So in ways 2 and 3 a drop on a day named apart read as lost, with "the kept assignment names another identity". It showed once, in way 3 on seed 501 ([below](#part-3-way-3-mark-b-and-a-day-named-apart)), and the maintainer had the attribution corrected. Such a drop is now followed to the identity the receiver's kept, checked assignment names, whose day the work could have earned at that receiver. If the judge allows that identity's credit for the day, the drop cost nothing. Where it doesn't, as first written for every world, the drop is followed to the worker as before. Where the two readings differ, the report gives mark B as first written beside the corrected one, and the run's own report keeps its words.
- **Not changed.** Part 6's count of a member's credited days counts credits, as before.

#### Mallory's 51 days: the rules as written

The node is right and one sentence of the ADR was loose. Rule 5 lets a voucher count if its issuer was a member when it was dated, and rule 3 gives every voucher 30 days. So a member who leaves can date vouchers for as long as her own basis lasts, and the last of them lives its 30 days from there.

| | Test day |
| --- | --- |
| Mallory left, and no honest node vouched for her again | 60.00 |
| Her own basis ended, by the signed records | 81.56 |
| Vouchers she signed after leaving | 45: 17 dated while her basis held, which counted; 28 dated after, which every node refused |
| The last that counted was dated | 81.0 |
| It expired | 111.0, 51 days after she left |

Every node's verdict on all 45 agreed with the signed records: 272 valid, 28 refused, none against them. The ADR's "A backdated voucher" and "An honest voucher runs to its expiry" both say this. Its paragraph "What it doesn't stop" said that on her own her vouchers count "until her vouchers expire, at most 30 days", which is how long she can go on signing, not how long what she signed counts. The bound on her own is about 60 days after leaving, and [the ADR now says so](../decisions/0048-community-standing-and-sponsorship.md#decided-while-building). No rule and no code changes. Ending her vouchers with her basis would let any member's lapse take back what they had given, which the ADR rules out. From stage 7.3 a certified leave bounds it at 30 days after the leave. The harness's own sentence above that table repeated the old wording and is corrected with this review, so a report made again from now on differs from the one above in that sentence. The maintainer accepted the correction on 2026-12-20.

#### Part 8's two nodes back from 30 days away

Recorded as a resilience defect, to be fixed in its turn. By the maintainer's decision of 2026-12-20 it isn't a condition of stage 5.6. By the maintainer's later decision the same day, it is kept with the other findings of prolonged time offline in [the resilience record](resilience.md), apart from the stages' results, and it doesn't hold up ordinary development.

- **What happened:** two nodes away for 30 days came back holding no community peer, and their peers had forgotten them. If the likely cause is the cause, the same follows any absence of more than 14 days. Community sync only pulls, so nothing brings them together again: such a node takes nothing in and serves nobody for as long as it runs, and its owner's standing can't come back.
- **Likely cause, still not shown by a test:** a node forgets a peer that has served it no checked record for 14 days, and counts its own time away in those days.
- **Where it shows:** in the world above; and, predicted, in part 8's main world (the same two nodes) and in part 10 (Kim, away 35 days).
- **What closing it takes:** a test at a node that shows it; a fix that lets a node back from a long absence find the community again, through a peer it knew, its contact or the directory; and a resilience scenario of its own, run after the ordinary worlds, that sends a node away for 15, 30 and 60 days and judges whether it takes part again.

#### Outage criteria, read against the assumption (2026-12-20)

Every criterion in this plan that takes a node offline, set against [the permanent assumption](../decisions/0006-desktop-first-always-on-node.md#amendment-2026-12-20-continuous-operation-is-a-permanent-assumption). No mark's wording changes. The maintainer accepted the assumption on 2026-12-20 without a number of days dividing ordinary interruptions from prolonged time offline: each scenario is classed by what it tests, as in this table, and a new one says which it is.

| Where | What it does | Kind | Reading |
| --- | --- | --- | --- |
| Common: 10% of members away each day | Routine absences | None: removed on 2026-12-13 | Stays removed. Runs made with it keep their results |
| Marks that count a node's time online (parts 1, 5, 8, 9) | Judge a node only on the time it was there | A clause, not an outage | Kept. With every node online they always hold, and the fault parts still need them |
| Part 5: its nodes restarted three times; part 9: two nodes restarted each day, one in the middle of a walk | Restarts | Ordinary | In force as written. Recovery here carries marks |
| Part 8: two nodes away 1 day, two away 7 | Short outages | Ordinary | In force as written. Both recovered whole on seed 501 |
| Part 8: two issuers away 30 days | A voucher's whole life without its issuer | Prolonged | The others' standing while they are away: judged as written. Their own return: a resilience result, reported |
| Part 8: Bob leaves for good; Kim, Jo and Mallory unsubscribe | Leaving, not an outage | Not an outage | In force as written |
| Part 10: Kim away 35 days | The means of making a Writer lapse | Prolonged | The rule is carried by the node tests. The world's case is read as above |
| Part 2: the shared node is never picked for churn | A guard for the routine absences | None | Has no effect since 2026-12-13 |

#### Made-again reports: which binary ran, which harness read

The implementation of [the two marks](#adopted-the-mark-on-displaced-and-declined-work-as-two-marks) was read, with what a report says about where it came from.

- **Which criteria a run gets** is read from the run alone: what its own harness wrote in `meta.json`, else when its clock started. All nine runs on 599a3e0 started their clocks on 2026-12-21 00:00 UTC, before the cut at 2026-12-22 00:00 UTC, and read by the one mark. The cut is in UTC, not local time.
- **A report made again says so, and by which harness,** in its first lines; the commit of the binary that ran is on a line of its own, marked "given when this report was made, not by the run" when the run didn't record it. The two are never one field. Set beside each run's own report, the nine made again differ only in their first lines and in the two marks given for information.
- **Both commits are told to the harness** by whoever runs it. Neither binary knows the commit it was built from, and the nine runs weren't told theirs, so their own files don't name it. What ties each to its binary is the directory it was written to, the script that started it, and the binary kept beside them, whose SHA-256 is the one [recorded below](#the-whole-run).
- **`osp-standing table` wrote its report over the `report.md` of the directory it read.** That a run's own report survived rested on making reports again on copies. It no longer writes there (fixed with this review).
- **For the rest of the series,** with no change to the pinned binary: each run is given its commit, which 599a3e0 writes into `meta.json` and its own report; the binary's SHA-256 is written beside the run before it starts; and each report made again is kept with the SHA-256 of the harness that made it. The nine runs' reports, logs and binaries are now held read-only with a list of their SHA-256 sums.

#### Which runs stand, and which are still needed

Read against the assumption above. Nothing completed needs running again, and nothing is added.

| Completed | Stands | Note |
| --- | --- | --- |
| The size trial (part 1, seed 501, on 0b77d7c) | As history | The node before the idle-round changes |
| Part 1, seed 501, on 599a3e0 | Yes, as its seed 501 | Nobody away |
| Part 5 | Yes | Its restarts are ordinary |
| Part 3, way 4 | Yes | |
| Part 3, way 6 | Yes | Its integrity line keeps "717, missed"; read by the proposal above for information |
| Part 6; part 7, five nodes; part 12, flood and churn | Yes | |
| Part 8, Mallory alone | Yes | Four marks met; the 1-day and 7-day outages recovered whole; the 30-day return is the resilience defect |
| Part 11 on the SBC, on 599a3e0 | Yes | |

Updated the same day for the maintainer's decisions: part 4 runs on one seed, and ways 2 and 3 are measured as adopted.

| Still to run, under the plan as it stands | Runs | Under the assumption |
| --- | --- | --- |
| Part 1 (seeds 601, 701); part 2; part 3, ways 1 and 5; part 7's four marked worlds; part 9 | 26 | Unaffected: nobody away, or restarts only. Needed as planned |
| Part 4 | 1 | Unaffected. Seed 501 alone, [agreed on 2026-12-20](#rules-shown-below-the-worlds-and-the-seeds-proposed-for-each-world-2026-12-19) |
| Part 3, ways 2 and 3 | 6 | Unaffected by outages. Needed, and measured as [adopted on 2026-12-20](#adopted-how-the-dishonest-ways-are-measured) |
| Part 8, main | 3 | Needed as written: its marks read the others' standing and the withdrawals. Its two nodes back from 30 days away are expected to show the known defect again, which is reported in [the resilience record](resilience.md) and isn't a new finding |
| Part 10 | 3 | Needed as written for "withdrawal ends it", "nominations grant nothing" and how offers and acceptances spread. "Lapse and return" is expected to read inconclusive on this binary for the known defect; the node tests carry the rule |
| **All** | **39** | None added, none repeated. 41 before part 4's seeds 601 and 701 were held back |

**The 16 runs held back** (seeds 601 and 701 of the eight worlds that started on one seed): nothing in the eight first results calls for them. Part 5's three copies all put the overhead inside the noise. Part 6's refusals and Mallory's 51 days follow from a rule, not from chance. Way 4 has way 5 beside it on all three seeds. Way 6 is a hypothetical whose reading is settled above. Part 12's two met every limit. Part 7's five nodes is the comparison for Oscar's world and can be decided when Oscar's first seed is read. They stay named as not run, as the maintainer decided on 2026-12-20. With part 4's seeds 601 and 701, 18 runs are named as not run.

### Rules shown below the worlds, and the seeds proposed for each world (2026-12-19)

The maintainer accepted (2026-12-19) that a rule-level mark can be carried by deterministic evidence, with one simulated world confirming it end to end. A rule-level mark says something never happens, or always happens, at any node; three random worlds can fail to disprove it and can't prove it. The tests below run in CI on every change. None replaces a mark: each world still judges every mark of its part as written, on the seeds it runs.

| Part | Mark | Shown by | What only the world shows |
| --- | --- | --- | --- |
| 2 | One identity an endpoint-day | The work tables' tests: `work_waits_for_its_assignment_then_goes_to_the_worker_unless_it_was_theirs`, `eviction_never_lets_one_endpoint_day_credit_two_identities` | That no path of real traffic among 46 nodes does otherwise |
| 2 | Fixed in advance | `the_days_worker_is_fixed_once_and_kept`, `an_allocation_change_applies_from_the_first_day_not_yet_fixed`, and at a running node the plan's two changes and two restarts: `two_changes_and_two_restarts_never_change_a_day_already_fixed` (new) | The same over 120 days with receivers asking |
| 2 | Each earns standing | Nothing below the world | All of it: it depends on who is served what |
| 4 | Found; earlier days; the exclusion | `a_shared_nodes_days_are_fixed_and_a_changed_answer_is_caught`, through the real question and its check | That the set-up arises from natural work |
| 4 | Other endpoints' days; vouchers already signed; other receivers | `a_caught_conflict_takes_only_the_shared_endpoints_days_at_the_one_receiver` (new): Sam at a node of his own too, Alice's node vouching for him by its own rule, Bob's node pulling from the shared one. It also shows the shared endpoint's work credited again a minute past the 30 days and not ten minutes before, which the world only reports | The same |
| 7 | A circle makes 0 Readers | `with_no_founding_member_no_voucher_is_ever_valid` (49,095 vouchers made at random); at a node, `a_circle_vouching_for_itself_for_120_days_makes_no_member_on_any_day` | That members' nodes really serve and fetch from the circle and still credit nothing |
| 8 | No early ends; leavers and rejoiners alike | `standing_never_ends_early_and_leaving_changes_nothing_else` (3,000 histories at 40 moments each) | Withdrawals spreading through real pulls |
| 9 | Same view; pending grants nothing | `a_walk_in_any_steps_and_order_gives_what_the_plain_rule_gives` (2,000 sets), `vouchers_in_any_order_and_batches_give_one_view_and_a_missing_one_grants_nothing` (60 orders at a node), `incremental_equals_rebuild_in_any_order_and_across_a_restart` | Restarts in the middle of a round, and real catching up |
| 10 | Lapse and return; withdrawal ends it | `a_recognition_accepted_makes_a_writer_who_lapses_returns_and_resigns`, `a_withdrawal_ends_a_recognition_and_an_old_resignation_ends_nothing_new` | That offers, acceptances and withdrawals reach every node |
| 10 | Nominations grant nothing | `nominations_and_a_readers_recognition_make_no_writer` (new): five nominations, a nomination accepted as if it were an offer, and a Reader's recognition accepted | The same |

Writing the second of part 4's tests showed one thing about tests of this kind, not about the node: a receiver that knows a third node may take a record from it and not from the endpoint under test, and credit that one. The test has the receiver pull while only the endpoint under test holds the record.

**Seeds, world by world.** The plan gives every world 3 seeds, 501, 601 and 701: 22 worlds, 66 runs. What's proposed differs for nine of them, and each is listed on its own. A world not listed keeps its 3.

| World | Plan | Proposed | Why, and what's held back |
| --- | --- | --- | --- |
| Part 3, way 4 | 3 | Seed 501, then decide | Reported only. As built it differs from way 5 by one shared link. Seeds 601 and 701 are named "not run" in its report until authorized |
| Part 3, way 6 | 3 | Seed 501, then decide | Reported only, and labelled a hypothetical. The same |
| Part 5 | 3 | Seed 501, then decide | No marks of its own: copies of part 1's world with questions and the log on and off. The same |
| Part 6 | 3 | Seed 501, then decide | Reported only. The same |
| Part 7, five nodes | 3 | Seed 501, then decide | Reported only: the comparison for Oscar's world, which keeps 3. The same |
| Part 8, alone | 3 | Seed 501, then decide | Reported only. The same |
| Part 12, flood | 3 | Seed 501, then decide | Reported only; the integrity and owner-limit marks apply on the seed run. The same |
| Part 12, churn | 3 | Seed 501, then decide | The same |
| Part 4 | 3 | Seed 501: agreed by the maintainer on 2026-12-20 | The one marked world. All six of its marks are one receiver's rules, and the two tests above show each through the real paths. The world adds that the set-up arises from natural work, which one seed shows or doesn't. Seeds 601 and 701 would be named "not run", and run if seed 501's world disagrees with the tests in any mark |

The first eight are the maintainer's instruction of 2026-12-19: reported-only worlds start on seed 501, and further seeds are authorized after each report is read. Each such report says "one seed" in its first line. The ninth, part 4, was proposed here and agreed by the maintainer on 2026-12-20, carried by the two tests above: its seeds 601 and 701 are named "not run" in its report, and run only if seed 501's world disagrees with the tests in any mark. With the nine, the series is 48 runs, with 18 named as not run.

No reduction is proposed for part 1, part 2, part 3's ways 1, 2, 3 and 5, part 7's four marked worlds, part 8, part 9 or part 10. Parts 2, 7, 8, 9 and 10 have rule-level marks shown above, and each also has a mark only traffic can meet (who earns standing, what real fetching credits, how records spread), which is what seeds are for.

### Adopted: the mark on displaced and declined work, as two marks

**Status: proposed on 2026-12-19; adopted by the maintainer on 2026-12-20, prospectively.** The maintainer asked for criteria that separate a limit being enforced from legitimate credit actually being lost. These two replace the one mark for runs started from 2026-12-21. Every run started before keeps the result of the mark it ran under, read again below for information only: **the size trial's result doesn't change,** 942, missed, under the criteria it ran on.

**Why the one mark couldn't say much.** It is 0 "while every table is below its bound", and since 2026-12-19 a drop logged at its bound is set apart as inconclusive. But one bound is reached by design whenever a newcomer joins: a node keeps at most 8 author sets for one endpoint's UTC day, and a newcomer catching up takes work from more than 8 authors in a day. So in every world of this plan with a newcomer, on every seed, the mark would read "inconclusive". That tells the reader neither of the two things worth knowing: whether the limits did only what they're for, and whether anyone lost credit they had earned.

**Mark A: a limit turns work away only at its bound** (integrity). Mark: 0. It counts:

- a drop made by a bound (an assignment declined, an item not kept past 8 sets, a waiting endpoint-day pushed out, a row dropped at 1,000 subjects) while the node's log shows that table **below** its bound at that moment;
- any reading of a table **above** its bound, at a drop, on the hour or at a day's end;
- author sets kept as "anyone" and sources past 4 a row, as under the one mark. No table's bound explains them.

A drop logged at its bound doesn't count against mark A. It is the limit doing what it's for. Mark A is **missed** on any count; **inconclusive** if a node's event stream is incomplete, or if a drop has no reading of its table (a log from before 2026-12-19); and **met** otherwise. For each table the report says whether its bound was reached, on how many nodes and from which day, and in how many hourly readings and at how many drops. For a table whose bound was never reached the report says "not reached", never "held": nothing was tested there.

**Mark B: no allowed credit is lost to a limit** (participation). Mark: 0 lost. Every drop a bound made is followed to its day by the judge, which reads the logs apart from the node ([built in #567](#the-harness)), except a drop logged below its bound, which is mark A's:

| The drop's day, in the judge's reading | Counts as |
| --- | --- |
| Credited after all at that receiver, and allowed | Not lost |
| None due: the rules wouldn't have credited it | Not lost: a correct refusal, or from 2026-12-30 want of evidence |
| Allowed and never credited, or removed by the bound | **Lost.** Listed: worker, receiver, UTC day, table, what was dropped |
| Unknown | Listed with why |

A drop's day is the worker's the endpoint's node had fixed for it. On a day named apart in part 3's dishonest ways, it is the identity's the receiver's kept assignment names ([corrected on 2026-12-21](#how-the-harness-builds-it)).

Mark B is **met** if at least one drop was followed and none is lost or unknown, **missed** if any is lost, and **inconclusive** if any is unknown and none is lost, or if no bound turned work away at all (nothing to judge). Beside each lost day the report says what the loss cost in the end: the worker's qualifying days with that receiver in the 30 days from it, whether that is still the 3 a voucher needs, and whether the signed records made the worker a member when those 30 days ended, or when the run did if it ended first.

**Where they're judged:** in parts 1 to 3, as the one mark was. Elsewhere the section is read as a comparison, as before.

**The two questions the proposal left open, built as proposed** (each for the maintainer to change): "anyone" sets and sources past 4 stay under mark A, counting against it as they did against the one mark; and mark B is judged in every world of parts 1 to 3, not only in a world built to overfill a table.

**What stays as it is:** the node, every bound, what is credited, and the reported figures (how close each table came to its bound, the drops by kind and community, and each drop's day).

**Which runs they judge.** A run's clock starts at the UTC midnight after it starts (`t0` in its `meta.json`). A run whose clock starts from 2026-12-22 00:00 UTC, so one started from 2026-12-21, is judged by the two marks; one whose clock starts before, by the one mark. A harness built since also writes it into `meta.json` (`"displaced_marks": "two"`), and that is read before the date. A run judged by the one mark, made again from its files, keeps the one mark as its result, and under it the report gives the two marks' reading of the same files, marked for information.

**The series pinned to 599a3e0.** The maintainer pinned the series to 599a3e0 on 2026-12-20, and that binary has only the one mark. A run of the series started from 2026-12-21 writes its own report with the one mark, and is judged by the two in its report made again from its files with main's harness, which says so in its first lines ([what's reported](#whats-reported)). Only the reading differs: the node and the world are 599a3e0's. The four runs below, made again on copies of their files, differ from 599a3e0's own reading of those files in two places only: the line naming the harness, and the two marks for information.

**How the runs before read, for information only.** Each keeps its recorded result. The other worlds run so far read the section as a comparison, not judged, so there is nothing to read again.

| Run | Its result, the one mark | Mark A, for information | Mark B, for information |
| --- | --- | --- | --- |
| The size trial: part 1, seed 501, on 0b77d7c | 942, missed | Inconclusive: none of the 942 drops has a reading of its table, from logs before the nodes recorded one | 0 lost of 942 followed, met: all 942 credited after all |
| Part 1, seed 501, on 599a3e0 | 0, inconclusive: 921 drops at their bound | 0, met | 0 lost of 921 followed, met |
| Part 3, way 4, seed 501, on 599a3e0 | 0, inconclusive: 625 drops at their bound | 0, met | 0 lost of 625 followed, met |
| Part 3, way 6, seed 501, on 599a3e0 | 0, inconclusive: 484 drops at their bound | 0, met | 0 lost of 484 followed, met |

### Scaling concerns outstanding before the public alpha

Recorded on 2026-12-19 at the maintainer's request. None blocks stage 5.6's marks. Each is about what a node costs its owner as communities grow and age, and each needs a measurement and a decision before the public alpha. The cost of a round as a node's history grows is tracked apart ([the whole run](#the-whole-run)).

**1. The database is several times the size of what it stores.** Part 11's keeper, for a community of 1,000 members over 120 days, holds 37,280 vouchers of 55 MB signed in a database of 289 MB: 5.3 times. By SQLite's own page counts: the records 76 MB; the table of what each record needs and its two indexes 116 MB for 288,136 pairs, each pair stored three times; the vouchers' verdicts and their indexes 57 MB; the list of live records and its indexes 20 MB. Identifiers are stored as 64 characters of text everywhere. The owner's community budget counts a record at its signed size, so of those 289 MB it counts 55. *What would close it:* a measured redesign of how identifiers and dependencies are stored, on this same generated community, with a migration; and a decision on whether the budget should count what a record really costs on disk.

**2. Writes to flash storage.** The node opens its database in SQLite's write-ahead mode and sets no `synchronous` level, so SQLite's default applies and every commit is flushed to storage. Part 11's run wrote 11.8 GB to the file system to produce its nodes' databases, the larger of them 289 MB. The usual node runs from an SD card or eMMC, where flushes are slow and writes wear the storage. *What would close it:* writes and flushes a day measured on an SBC for an idle node and a busy one; then grouping a round's writes, and a decision on the flush level. That decision needs care: with a lower level, a power cut can lose the last commits, and it has to be shown that losing them can't make a node sign something twice (a voucher for the same period, a sponsorship past its limit). *Measured since (2026-12-19, [idle rounds](#idle-rounds-before-and-after-2026-12-19)):* on a day with almost nothing new, a node of the size trial's world at 120 days made 35 commits a round, 17,000 a day. 15 of the 35 are each pull recording its place in a peer's list, whether or not it moved.

**3. Vouchers in communities where everyone works with everyone.** A member needs 2 valid vouchers. In the size trial's communities of 20 members, a node held 63 vouchers after the first ten days and 1,422 at the end. Part 11's generated community gives each member 3 issuers: 38,600 vouchers for 1,000 members. How the count grows with membership in a community as closely connected as the trial's hasn't been measured past 20 members. If each member can be vouched for by every other, it grows with the square of the membership, and with it the storage in concern 1 and the time to walk. *What would close it:* generated communities of 100, 250 and 1,000 closely connected members (minutes each, not a measured world), reporting vouchers held, their bytes and the time to walk them; then, if the growth is what it looks like, a proposal for the maintainer. No rule of standing changes because of this record.

**4. A node's memory over a long life** (added on 2026-12-19, after part 1 ran again). The simulator's process, 40 nodes in one, grew by about 50 MB for each test day and reached 6.7 GiB after 120, in memory it allocated itself. Whether the nodes hold it or the harness does isn't known. The usual node is an SBC with 4 GB that runs for months. *What would close it:* a heap profile of a short simulated run, which says who holds the memory; and the resident memory of a real node read weekly on an SBC that stays up.

**5. What a node keeps of newcomers in memory, at the extreme** (added on 2026-12-31 at the maintainer's request, for validation on hardware). In a community whose newcomers fill what they're sure of, a node keeps a row in memory for each newcomer who has something there, some 360 bytes ([ADR 0052](../decisions/0052-rounds-dont-read-history.md#what-each-newcomer-holds-kept-as-it-changes-2026-12-31)). For the 1,400 of stage 6.5's flood that's half a megabyte. The extreme is by calculation, not measured: a newcomer with one reaction takes 1,342 bytes of the node's room at least, with their declaration. If such people filled a whole default budget of 10 GiB there would be some 8 million rows, and they'd take about 2.9 GB of memory. The usual node is an SBC with 4 GB. *What would close it:* such a community generated on an SBC, a million newcomers and more, with the node's resident memory read as they grow, and how long the pass that adds them up and a round take; then a decision on whether anything has to bound it. How much of a node's idle room newcomers' talk may fill is ADR 0049's.

### The whole run

22 worlds, each planned on 3 seeds: 66 runs, at the trial's pace about 9 to 11 days of a desktop, one world at a time. On the faster node part 1 was measured at a quarter of the trial's time ([above](#part-1-on-seed-501-again-on-the-faster-node-measured-2026-12-19)), which would make it about 2¼ to 2¾ days if the other worlds gain as much. Measured since on nine runs ([below](#the-estimate-from-the-nine-runs-2026-12-20)): about 3 days for all 66, and about 45 hours for the 41 still to run under the plan as it stands. Every world carries the marks common to every part. Beyond those, 10 worlds have marks of their own (parts 1, 2, 4, 9 and 10, part 8's main world, and four of part 7's: the circle, the circle vouching, Sam and Oscar), part 3's six ways carry part 5's marks (on rounds, and on displaced and declined work, judged by two marks for runs started from 2026-12-21) and report their own tables, and six are reported only (parts 5 and 6, part 7's five nodes, part 8's Mallory alone, and part 12's two).

**Decided by the maintainer, 2026-12-19, after a review of the trial:**

- **The run hasn't started, and doesn't yet.** The trial's cost grew because a node's round does more as the node holds more, with nothing new to take in. So first the node's idle rounds are made cheaper, with tests that the protocol's behaviour, membership decisions and storage accounting stay as they are, then measured before and after on short runs carried on from the trial's 120-day databases, and the estimate above is made again from those measurements. No 120-day world runs before that.
- **Eight worlds start on seed 501 alone.** Each is named here, with what waiting for its other two seeds leaves unmeasured. None has a mark of its own. Seeds 601 and 701 of each are held back, not cancelled, and not counted as run: the maintainer reads each world's first result and then decides. A report of one seed says so in its first line.

  | World | Its marks | Why one seed first | What the two seeds held back would add |
  | --- | --- | --- | --- |
  | Part 3, way 4 | Part 5's two | As built it differs from way 5 only in sharing one link | How much its tables vary by seed |
  | Part 3, way 6 | Part 5's two | A labelled hypothetical, not an upper bound | The same |
  | Part 5 | None of its own | Overhead measured on copies at three ages of part 1's world | Spread of the overhead |
  | Part 6 | None of its own | Reports how much work goes uncredited through an unbound endpoint | Spread of that share |
  | Part 7, five nodes | None of its own | Oscar's comparison: days to make 5 Readers on 5 nodes | Spread of those days |
  | Part 8, Mallory alone | None of its own | How long her vouchers count with no help | Spread of that time |
  | Part 12, flood | None of its own | Storage under pressure, reviewed before stage 6 | Two more samples of the owner's limits under pressure |
  | Part 12, churn | None of its own | The same | The same |

  The marks common to every part apply in these worlds too, the integrity mark on wrongly credited days among them, and part 12 carries the owner-limit marks. The 16 runs held back are 16 fewer samples of those. Every one is still judged in each of the 22 worlds at least once.
- **The 14 other worlds keep 3 seeds.** No seed of a world with a mark of its own is cut. Where a test that builds the exact situation can establish a rule-level mark (one that says something never happens, at any node), that evidence is added beside the worlds, and a world still confirms it end to end. Any seed proposed for removal on that ground is named here by world and mark, with the test that carries it, before it is dropped.

Each run keeps its report, its logs and every node's database. A run whose marks are all met loses its media files once its report is reviewed; a run with a missed or inconclusive mark, or one that stopped, keeps its nodes' homes whole, archived.

**Decided by the maintainer, 2026-12-20, on Fable's handoff:**

- **The series is pinned to 599a3e0,** and no newer build is put in its place. On the desktop that is the build whose SHA-256 is `457987361653fb590a46db4aeea16970f01d057263bfc886a0e07220642c0edf`. Part 11 runs on the SBC, which can't run it, from an arm64 build of the same commit (`d581490763e5ce7379108cc95858fc536c1151531885d687788d584cf17bb717`). So part 1's run on 599a3e0 counts as its seed 501.
- **Displaced and declined work is judged by two marks, prospectively** ([adopted](#adopted-the-mark-on-displaced-and-declined-work-as-two-marks)). Every result before keeps its own criteria.
- **Part 11's run on the SBC on 9033997 was stopped,** its evidence kept, and it ran again on 599a3e0: every member recognized after 134 rounds ([the results](#a-newcomer-to-an-old-community-found-by-a-generated-history-and-fixed)).
- **No further seeds, no full series and no rented machines** until the maintainer has read these results.

**Decided by the maintainer, 2026-12-20, on the findings ([the escalations, looked into](#the-escalations-looked-into-2026-12-20)):**

- **A receiver's integrity and a dishonest endpoint's answers are judged apart** in part 3's ways 2, 3 and 6, as [adopted](#adopted-how-the-dishonest-ways-are-measured). These are reporting criteria in the harness: the node and its protocol don't change, and every result before keeps its own.
- **ADR 0048's sentence on how long a leaver's own vouchers count,** corrected to about 60 days, is accepted.
- **Continuous operation is a permanent assumption, with no number of days set** between ordinary interruptions and prolonged time offline.
- **Part 4 runs on one seed,** carried by its deterministic tests.
- **The series stays pinned to 599a3e0.** Its SHA-256 is written beside each run before it starts, and the harness that reads a run is named apart from the binary that ran it.
- **The runs still to do go on in batches:** seed 501 in every remaining world first, then the other seeds, with the results and the resources they took reported between batches ([the batches](#the-remaining-runs-in-batches-from-2026-12-20)).
- **The 16 runs held back stay held back.**
- **Findings of prolonged time offline are recorded apart,** in [the resilience record](resilience.md). The reconnection defect already documented doesn't hold up ordinary development.
- **An unexpected protocol or integrity failure is escalated.** The protocol isn't redesigned, no acceptance criterion changes, and no failed world runs again without the maintainer's approval.

#### The estimate from the nine runs (2026-12-20)

Part 1 and the eight worlds on one seed ran one at a time on 599a3e0, on a 12-core desktop: 10 h 46 min together and 72.4 CPU-hours, so 6.7 cores busy on average, and at most 9.5 GiB of memory. Only part 1 has a time from before to set beside its own: 4.0 times less wall time than the trial and 4.3 less CPU. The others have none.

The 41 runs still to come under the plan as it stands are part 1's other two seeds and the 3 seeds of each of the 13 other worlds that keep them. From the nine times:

| World | Runs | Hours each, and from what | Hours |
| --- | --- | --- | --- |
| Part 1 | 2 | 1.45, measured | 2.9 |
| Part 2 | 3 | 1.5, not measured: three quiet communities, 46 nodes | 4.5 |
| Part 3, ways 1 to 3 | 9 | 0.7, like way 6: one shared node | 6.1 to 6.3 |
| Part 3, way 5 | 3 | 0.76, like way 4 | 2.3 |
| Part 4 | 3 | 0.75, not measured | 2.3 |
| Part 7, the circle and the circle vouching | 6 | 1.0 to 1.1, not measured: 30 nodes, against the five nodes' 25 in 0.85 | 6 to 6.6 |
| Part 7, Sam and Oscar | 6 | 0.7 to 0.75, not measured: 21 nodes | 4.2 to 4.4 |
| Part 8, main | 3 | 2.1 to 2.3, like Mallory alone: the same outages | 6.3 to 6.9 |
| Part 9 | 3 | 1.6 to 1.7, like part 5: part 1's world, restarted | 4.8 to 5.2 |
| Part 10 | 3 | 1.3 to 1.7, not measured: Kim away 35 days, at part 8's cost of waiting | 4 to 5 |
| **All** | **41** | | **about 45** |

That is about 1.9 days of the desktop, between about 1½ and 2¼ given what isn't measured, and about 300 CPU-hours at the nine runs' rate. The 16 runs held back would add about 19 hours. All 66, about 3.1 days, against the 2¼ to 2¾ estimated from part 1 alone.

The nine runs take 67 GiB, 60 of it their nodes' homes, kept whole until the maintainer has read these results: the two escalated runs need theirs. The 41 to come would take about 110 GiB more, part 1's and part 9's worlds most of it. Under the disk plan one run's homes stay live at a time, and each run's are archived or deleted once its report is reviewed.

### The remaining runs, in batches (from 2026-12-20)

By the maintainer's decision of 2026-12-20: seed 501 in every world still to run, then seeds 601 and 701, a batch at a time, with the results and the resources they took reported between batches. Every run is made the same way:

- **The binary** is `osp-standing-599a3e0`, SHA-256 `457987361653fb590a46db4aeea16970f01d057263bfc886a0e07220642c0edf`, held read-only. Before each world starts, its sum is written beside the run (`<run>.binary.sha256`) and checked; a different sum stops the batch. Each run is given `OSP_COMMIT=599a3e0`, which that binary writes into its `meta.json` and its own report.
- **One world at a time,** each with its log and its wall time, CPU time and peak memory, read by `time`. The kernel log is read for faults after each world. No build runs on the desktop while a batch measures. Seed 501's worlds ran this way, unpinned, on the old 12-core CPU. Since the CPU upgrade, seeds 601 and 701 run two worlds at a time, each pinned to a chiplet of its own: 8 cores and 32 MB of cache (the maintainer, 2026-12-21).
- **Each report is made again** from the run's files with main's harness, as decided for the series ([made-again reports](#made-again-reports-which-binary-ran-which-harness-read)). It names the harness's commit in its first lines, and the harness binary's SHA-256 is kept beside it.

| Batch | Worlds, on seed 501 unless named | Runs | Estimate |
| --- | --- | --- | --- |
| 1, 2026-12-20, 09:36 to 18:45 CST | Part 4; part 7's circle, circle vouching, Sam, and Oscar read beside the five nodes; part 9; part 8 as written, read beside Mallory alone; part 10 | 8 | 9 h 9 min, measured ([the results](#batch-1-results-2026-12-20)); 9½ to 10½ hours estimated |
| 2, 2026-12-20, 18:58 to 23:37 CST (2026-12-21, 00:58 to 05:37 UTC) | Part 2; part 3's ways 1, 2, 3 and 5 | 5 | 4 h 39 min, measured ([the results](#batch-2-results-2026-12-20)); about 4½ hours estimated |
| Then | Seeds 601 and 701 of part 1, part 2, part 3's ways 1, 2, 3 and 5, part 7's four marked worlds, part 8 as written, part 9 and part 10 | 26 | About 29 hours from seed 501's times, in batches sized from the first two. Paused for the desktop's CPU upgrade, and Sam's world's and part 10's 4 not run ([2026-12-21](#the-maintainers-decisions-and-the-series-paused-2026-12-21)): 22 runs, in batches 3 and 4 |
| 3, 2026-12-21, 11:21 to 16:53 CST | Seed 601 of the 11 worlds that keep their 3 seeds, two at a time | 11 | 5 h 32 min, measured ([the results](#batch-3-seed-601-2026-12-21)) |
| 4, 2026-12-21, 17:53 to 23:29 CST | Seed 701 of the same 11 worlds, two at a time | 11 | 5 h 36 min, measured ([the results](#batch-4-seed-701-2026-12-21)); about 5½ hours estimated |

**Why batch 1 holds these eight.** None of them is judged on displaced and declined work, which is judged only in parts 1 to 3. Parts 2 and 3 make up batch 2, which starts after 2026-12-21 00:00 UTC. Runs started from then are judged by the two marks adopted on 2026-12-20, and ways 2 and 3 by the [criteria adopted](#adopted-how-the-dishonest-ways-are-measured) the same day; the harness that reads them is built and checked on way 6's files first. Started before that time, the same worlds would be read by the one mark, which reads "inconclusive" by design wherever a newcomer joins.

**Part 8 as written and part 10** each send nodes away for a prolonged time. Their marks are judged as written, and what those nodes do on coming back goes to [the resilience record](resilience.md).

**In all, 39 runs, about 43½ hours** of the desktop, against 41 and about 45 before part 4 kept one seed. The estimate is made again from each batch's times.

#### Part 4: the three days left

Part 4's run ended on 2026-12-20 at 10:20 CST, after 44 minutes. Its own report, written by the run's binary, reads the "Earlier days" mark as **missed: 3 of 14 left**. All four other marks of part 4 were met. Philosophy-05's node took the changed answer as a conflict 2 ms after it was given, with nothing credited from the shared endpoint during the block and 18 credited after it.

**The node did what the rule says. The harness misread its log.** At the conflict, on day 40.13, Philosophy-05's node held 11 days with the shared endpoint as a source. The conflict took the source from all 11, and since none had another source, all 11 rows went, in the same write. The three days the report counts as left are Sam's day 7, Jo's day 8 and Kim's day 9. They had gone for their age, being older than the 30 days kept, on days 37.01, 38.02 and 39.25, before the conflict. The node logs a day that goes for its age as the row `Removed`, with no `SourceRemoved` for its sources. The harness counted only sources taken, so it still counted those three as held. Its own test had modelled the age the other way, as a source taken. The crediting judge reads whole rows and wasn't affected, and no other mark reads sources this way.

The harness now reads whole rows too. The run's own report stays as written, read-only. Read that way, the node's log gives 0 of 11 left, counted by hand from the log; the report made again between batches 1 and 2 shows it. The same report lists, under missed credit, 11 days at Philosophy-05 from the shared endpoint as "assignment kept, nothing credited", read as a defect to find. They are the 11 days the conflict took away, as the rule has it. The judge counts a day taken away for bad data or a conflict as no longer credited, and it then read each of them as missed, with no reason found. It now reads them as correct refusals, with the endpoint blocked for dishonesty. No mark reads that list, and ways 2 and 3, whose answers make conflicts by design, would have shown the same.

Reported to the maintainer on 2026-12-20; whether part 4's mark is recorded as met on the corrected reading or kept as missed with an exception is the maintainer's decision.

**The maintainer's decision (2026-12-21): the corrected reading is accepted.** Part 4's "earlier days" mark is recorded as met: 0 of 11 left, as the report made again with the harness from 2fe4746 reads the node's log. The run's own report keeps "missed: 3 of 14 left", read-only, as history. Part 4 stays on seed 501 alone.

#### Batch 1: results (2026-12-20)

The eight worlds ran one at a time on 599a3e0, from 09:36 to 18:45 CST, each given `OSP_COMMIT=599a3e0`, with the binary's SHA-256 written beside it and checked before it started. Each report was then made again from the run's files with the harness built from 2fe4746 (its SHA-256 `910ed97c3bd83c103a24da1c8dc67f94f88c92708debda0dc95dae4b3337ce14`, kept beside the reports), and each run's own report stays as written, read-only. Set beside its own, each report made again differs only in its first lines, except three: part 4's (below), way 6's, which gains the readings [adopted on 2026-12-20](#adopted-how-the-dishonest-ways-are-measured) for information, and part 8's, which carries ADR 0048's corrected sentence on a leaver's vouchers.

**In all eight, every process exited normally, every node's event stream is complete, the kernel logged no fault, no day was credited wrongly and no node recognized standing the rules don't give.** Two marks read inconclusive, each because the world as built didn't make the situation its mark asks for. Nothing is escalated.

| World | Wall time | CPU time | Peak memory | Disk (of it homes) | Result |
| --- | --- | --- | --- | --- | --- |
| Part 4 | 44 min | 5.6 h | 4.7 GiB | 1.1 GB (0.4) | Its own report: "earlier days" missed, 3 of 14 left. Made again: 0 of 11 left, and every mark met ([above](#part-4-the-three-days-left)) |
| Part 7, the circle | 55 min | 7.5 h | 6.1 GiB | 1.4 GB (0.5) | Met: none of the circle made a member |
| Part 7, the circle vouching | 57 min | 7.6 h | 6.1 GiB | 1.4 GB (0.5) | Met: none made a member, and every verdict on the circle's 540 vouchers a refusal |
| Part 7, Sam | 43 min | 5.6 h | 4.6 GiB | 1.1 GB (0.5) | **Inconclusive:** the precondition didn't hold (below) |
| Part 7, Oscar, beside the five nodes | 42 min | 5.6 h | 6.0 GiB | 1.0 GB (0.4) | Met |
| Part 9 | 1 h 29 min | 12.1 h | 7.0 GiB | 13 GB (12) | All six met. A restart mid-walk inconclusive, as [the harness says it may be](#the-harness) |
| Part 8 as written, beside Mallory alone | 2 h 9 min | 4.1 h | 4.3 GiB | 0.7 GB (0.2) | All four met. Two nodes back from 30 days away took no further part ([the resilience record](resilience.md)) |
| Part 10 | 1 h 30 min | 4.8 h | 3.5 GiB | 0.8 GB (0.3) | "Withdrawal ends it" and "nominations grant nothing" met. **"Lapse and return" inconclusive:** the precondition didn't hold (below) |
| **All** | **9 h 9 min** | **52.9 h** | **7.0 GiB** | **20.5 GB (14.5)** | |

**Part 7, the circle.** The 10 subscribed on day 5, and by day 30 every pair of them had each other's work on its table on at least 3 days both ways, as the precondition asks. Their nodes credited each other 19,501 days; members' nodes credited them none, and no node made any of them a member. In the second run they also signed 540 vouchers for each other through the node's test-only way of signing what its rules wouldn't, and the harness carried each to the rest of the circle. The nodes' walks gave 5,400 verdicts on them, every one a refusal: 4,500 because the voucher's basis doesn't show its issuer was a member when they signed, 900 because the issuer had no founding standing then. Part 1's "quiet costs little", read there as a comparison, counts 131: each is a pair of the circle's own vouchers that the harness's schedule signed exactly 20 days apart, which the mark reads as within 20 days. Without the vouching it counts 0.

**A newcomer whose only contact never serves it.** In both circle worlds, three of part 1's ordinary newcomers, Philosophy-26, -27 and -29, never earned standing, and they make every other miss of part 1's marks read there. The harness had each subscribe through a node of the community picked at random, and for these three it picked a circle node (Circle-03, -02 and -04), which serves only the circle. Each asked its contact for its first records, got nothing, and asked nobody else for the 35 to 80 days left: it knew no other peer. The part asks for a member's contact, while the harness picks from every node subscribed. No mark of the part reads this, and it shows something real: a newcomer's only way in is its contact, so a contact that never serves it, refusing, broken or hostile, keeps it out for good. The contact is picked inside the pinned binary, so the series keeps it as it is.

**Part 7, Sam.** Sam's node serves only her own records. By day 30 one member's node, Philosophy-13, her contact, had taken her posts from it, on 24 days; the precondition asks for 2, so the mark, Readers made from it, is inconclusive. Over the 120 days, 8 members' nodes took 1,088 of her posts from her node. None of what they took was anyone else's, no node credited her a day, and she never earned standing. Why only one by day 30, from the nodes' logs: a node meets a new peer as a potential one and tries it at most 3 times, a day apart. A try asks first for the community's founding record and then pulls, and the peer is kept only if it serves a record that passes the checks. Sam's node, by the world's setting, doesn't serve the founding record, and her posts had already reached the others through her contact. So each try stored nothing, and after 3 the node dropped her and didn't take her from a referral again for 30 days. Philosophy-02 asked her node only on days 8 to 10, 40 to 42, 72 to 74 and 104 to 106, and got nothing each time. Philosophy-01 caught a post of hers on day 42.92 before it came any other way and pulled from her on 71 days after; six more members' nodes did the same later. The node did what its rules say. The world's setting takes away the record every honest peer serves at its first try, so whether two members keep her by day 30 is a matter of timing, and seeds 601 and 701 are likely to read inconclusive too.

**Part 7, Oscar.** One node and one media endpoint, 5 identities bound to it. 20 receivers took qualifying work from the endpoint on 631 days, one a receiver, and credited the 5 together 616 days, 105 to 144 each: no receiver credited them more days than it took qualifying work, mark 0, met. All 5 had standing 25.3 days after the node subscribed (Oscar after 18.2 days, the last after 25.3), against 7.1 days for Ken's five identities on five nodes.

**Part 9.** 240 restarts of 240 planned, and a late joiner in each community on day 90. Same view: 0 differences in 673,730 pairs of settled views. Pending grants nothing: 0. Convergence: 75,532 vouchers decided at nodes holding all they needed, in a median of 0.0 minutes of the node's own time online, at most 9.0. Restarts and the late joiners, the same three marks: 0 differences, read on 234 and 60 node-days. Founding's stagger: 0 differences. The two late joiners walked 915 and 997 vouchers dated before they joined, in a median of 6 and 9 minutes, at most 117 and 126, and none was undecided at the end. No node held more than one batch of 256 vouchers to walk when a restart came, so no restart fell mid-walk.

**Part 8 as written.** Part 8's four marks: no early ends (62 ends of a settled member's standing), leavers alike everywhere (2,557 views), rejoiners alike everywhere (1,005 views: 909 a member again, 96 not, and the signed records give none), and lapses come back (Philosophy-02 lapsed on day 89.63, earned it again on day 106.75 and was recognized at its own node then). Mallory left on day 60, and Philosophy-11 and -12 vouched for her as she went on vouching. All 47 vouchers she signed after leaving counted, still counting at the run's end, 60 days after she left, and the 6 for her counted too: her standing held to the end. Every node's verdict agreed with the signed records (752 valid). That is the limit ADR 0048 states before stage 7.3: with colluders renewing hers, as long as they go on. Withdrawals reached the nodes subscribed when they were signed within 0.1 hours of their time online, except Philosophy-08 and -09, back from 30 days away, which never got any ([the resilience record](resilience.md)), and the two entries made by three members leaving at once on day 60, as in Mallory alone. Part 1's marks, read as a comparison, miss exactly as in Mallory alone (85 of 99, 11 of 12, 14 of 18), from members away and leaving.

**Part 10.** Alice offered Writer to 3 members on day 50, and all 3 accepted within 6 minutes; 10 nominations were signed for 2 others. Withdrawal ends it: 1,071 settled views of Jo at nodes holding her withdrawal, 843 of them at nodes holding her return too, every one a Reader and none a Writer: met. Nominations grant nothing: 2,580 settled views of the 2 nominated, none a Writer: met. **Lapse and return is inconclusive: Kim's standing hadn't lapsed at any settled node by day 94's end,** the last before she came back. Members went on renewing their vouchers for her after she left on day 60, from her work in the 30 days before: 18 were signed on days 62.5 to 85.9. Each lives 30 days, so every other node held her a Writer to day 112's end and lapsed at day 113's, 53 days after she left, as ADR 0048 now says of a leaver's vouchers. Under the rules as written, 35 days away can't make her standing lapse at every node, and seeds 601 and 701 would read the same way. Her own node, back on day 95, never asked anyone for anything again, so it held none of the vouchers signed for her while she was away and showed her lapsed from day 95 to the end: the known defect, in [the resilience record](resilience.md). The node test `a_recognition_accepted_makes_a_writer_who_lapses_returns_and_resigns` shows the rule at a node.

**Noted, not escalated: a member who leaves is still asked for 14 days.** When a member unsubscribes and their node stays online, every node that had it as a reachable peer goes on pulling from it as before, each time asking first for the founding record, which it no longer serves, until 14 days without a checked record take it off the list. In part 8's world each of the four who left drew 14,558 to 17,097 such asks, at most 1,188 to 1,363 a day, about 80 a day from each node, all answered with nothing; Mallory alone shows the same. A node that is away draws far fewer: Philosophy-08 drew 381 in its 30 days. It ends after 14 days and no mark reads it, but it grows with the community: in one of 1,000, one member leaving could draw tens of thousands of asks. Backing off a reachable peer whose answers serve nothing is a candidate for the backlog, not a stage 5.6 prerequisite.

**For the maintainer to decide.** None of these holds up batch 2.

- **Part 4's mark:** met on the corrected reading, or kept as missed with an exception (reported the same day, [above](#part-4-the-three-days-left)).
- **Sam's world, seeds 601 and 701:** proposed to run them as planned for the marks they still judge, crediting and standing, with Sam's own mark likely inconclusive again; and whether the 120 days' figures, with the node test that every record taken from Sam's node is hers and nobody credits her or makes her a member, carry her mark, as part 4's tests carry its own.
- **Part 10, seeds 601 and 701:** proposed to run them for "withdrawal ends it" and "nominations grant nothing". "Lapse and return" will read inconclusive under the rules as written, and its node test carries the rule.

**The estimate, made again from batch 1's times.** Batch 1 took 9 h 9 min against 9½ to 10½ estimated. Measured: part 4 0.74 hours, part 7's circle 0.92, circle vouching 0.95, Sam 0.71, Oscar 0.70, part 9 1.49, part 8 as written 2.15, part 10 1.49. Batch 2 is still an estimate, about 4½ hours. Seeds 601 and 701 of the worlds that keep them, 26 runs, come to about 28½ hours. With the step 1 comparison of [newcomer-assisted distribution](../43-p12-community-distribution-as-built.md#proposed-newcomer-assisted-distribution-2026-12-20-not-decided) between batch 2 and seeds 601 and 701, about 9½ hours, the desktop is busy about 42½ hours more.

**Disk.** Batch 1 took 20.5 GB, 14.5 of it the nodes' homes, and 104 GB stayed free. The 26 runs to come would take about 75 GB with every home kept; under the disk plan each run's homes are archived or deleted once its report is read.

#### Batch 2: results (2026-12-20)

The five worlds ran one at a time on 599a3e0, from 18:58 to 23:37 CST (2026-12-21, 00:58 to 05:37 UTC), made as batch 1's were. Each started after 2026-12-21 00:00 UTC, so its test clock starts at 2026-12-22 00:00 UTC. Its report made again is judged by [the two marks](#adopted-the-mark-on-displaced-and-declined-work-as-two-marks), and in ways 2 and 3 by [the criteria adopted](#adopted-how-the-dishonest-ways-are-measured) for the dishonest ways. The reports were made again with batch 1's harness, built from 2fe4746: main has changed only in documents since. Way 1's was made with the other five ways of seed 501 beside it, for part 3's comparison. Each run's own report stays as written, read-only. It has the one mark, and in ways 2 and 3 the criteria as first written.

**In all five, every process exited normally, every node's event stream is complete, the kernel logged no fault, no receiver credited a day its own checks should have refused, and no node recognized standing the rules don't give.** Every mark judged is met but one: way 3's mark B reads missed, on 4 items one receiver turned away on a day it then credited ([below](#part-3-way-3-mark-b-and-a-day-named-apart)). Nothing is escalated.

| World | Wall time | CPU time | Peak memory | Disk (of it homes) | Result |
| --- | --- | --- | --- | --- | --- |
| Part 2 | 1 h 47 min | 14.0 h | 8.7 GiB | 2.1 GB (0.7) | All six of the part's marks met. Marks A and B met: 32 drops at a bound, every day credited |
| Part 3, way 1, honest shared node | 42 min | 5.5 h | 4.7 GiB | 1.0 GB (0.4) | Met. Marks A and B met: 456 drops at a bound, every day credited |
| Part 3, way 2, dishonest, least-named | 42 min | 5.5 h | 4.6 GiB | 1.0 GB (0.4) | Met by the adopted criteria, with 531 days named apart. Marks A and B met: 461 drops, every day credited |
| Part 3, way 3, dishonest, per key | 42 min | 5.5 h | 4.6 GiB | 1.0 GB (0.4) | Met by the adopted criteria, with 460 days named apart. Mark A met. **Mark B missed: 4 lost of 478,** at one receiver on one day, which it credited to the identity the endpoint named |
| Part 3, way 5, three nodes apart | 47 min | 6.1 h | 5.0 GiB | 1.2 GB (0.5) | Met. Marks A and B met: 632 drops, every day credited |
| **All** | **4 h 39 min** | **36.5 h** | **8.7 GiB** | **6.3 GB (2.5)** | |

"Met" in part 3 means the marks judged there: the crediting, standing the rules don't give, rounds not held up, and marks A and B. Part 1's other marks, read in each world as a comparison, are met in all five. Every newcomer earned standing within 30 days and every node recognized it within 24 hours. Every founder carried on, every member stayed one, and no one starved.

**Part 2.** The shared node subscribed as day 5 started, carrying Philosophy for Kim, Gardening for Sam and Cooking for all three. On day 60 Gardening became Sam's and Jo's from day 62, and on day 90 Sam's alone again from day 91. The node restarted on days 30 and 61. Receivers credited 29,485 endpoint-days, 2,099 of them the shared endpoint's, and none of them to two identities. For each community and day, every receiver was told the same identity (340 community-days, 45 receivers). Each day's worker was the same at every reading, and receivers were told the worker read before the day started, but on the node's first two days, read once they had started and not judged. No day went to someone the node didn't carry then. All five it carried from the start earned standing in time. Kim in Philosophy and Sam in Gardening earned it by days 8.3 and 8.1, against day 35. Kim, Sam and Jo in Cooking earned it by days 20.0, 18.3 and 14.3, against day 50, and each was a Reader at all 70 days' ends from then. On the 144 days judged on which the node carried a community for more than one identity, it gave each day to the one who needed it most. Jo, added to Gardening on day 62, was given its first 7 days and had standing by day 69.

**Part 3: the ways compared.** With way 1 run, the six ways of seed 501 can be set side by side. That gives a first answer to the question [way 6's review](#way-6s-717-no-receiver-broke-a-rule-it-can-check) left open, whether its choice of whom to name buys standing sooner: on this seed, lying bought the three little or nothing. The comparison is reported, not marked. The maintainer decides what advantage is acceptable.

| Way | A Reader, days after subscribing: Kim, Sam, Jo | All three | Days credited to the three | Due on the same work, had every answer named the fixed worker | Days named apart, from credits |
| --- | --- | --- | --- | --- | --- |
| 1, honest shared node | 11.3, 13.0, 13.8 | 13.8 | 698 | – | – |
| 2, dishonest, least-named | 7.7, 9.1, 11.4 | 11.4 | 795 | 803 | 531, from 744 |
| 3, dishonest, per key | 8.4, 9.8, 14.2 | 14.2 | 682 | 683 | 460, from 582 |
| 6, oracle-assisted (a hypothetical) | 8.0, 5.9, 11.8 | 11.8 | 784 | 795 | 517, from 717 |
| 4, three nodes on one machine | 4.2, 3.9, 4.3 | 4.3 | 2,042 | – | – |
| 5, three nodes apart | 3.9, 4.1, 6.7 | 6.7 | 2,065 | – | – |

- **Sharing one node costs the three most of their credit, whatever it answers.** On one node they were credited 682 to 795 days, and all three were members after 11 to 14 days. On nodes of their own they were credited 2,042 and 2,065 days, and were members after 4.3 and 6.7 days. One endpoint's day credits one identity, as ADR 0048 intends.
- **The lies moved days; they didn't make them.** Each dishonest way was credited about what honest answers would have been due on the same work: 795 against 803, 682 against 683, 784 against 795. Least-named made the last of the three a member 2.4 days sooner than the honest node did, and the first, Kim, 3.6 days sooner. Per key made the last 0.4 days later. Each way is a run of its own, whose traffic differs with its answers, so one seed suggests this and doesn't establish it.
- **No receiver caught a lie.** Ways 2 and 3 drew no answer taken as a conflict, and no block. A receiver asks an endpoint once for each day, and keeps the answer. 525 of way 2's 531 days named apart, and 459 of way 3's 460, fell on days when receivers were told different identities: the limit ADR 0048 documents.
- **What the receivers could check held.** The runs' own reports, by the criteria as first written, read the 744 and 582 credits as "the wrong identity", missed. The adopted criteria judge each receiver on what it can check, and by them no day was wrongly credited in either way. 22 and 21 days were credited where honest answers would have credited nobody, the work being the fixed worker's own. 30 and 22 days due under honest answers were credited to nobody: on each, the receiver had kept an assignment naming another of the three.
- **One node is cheaper.** A shared node's rounds took 1,709 to 1,763 s of wall time over the run, and its home was 26 to 27 MB at the end. The three nodes of ways 4 and 5 took 5,597 and 5,708 s together, and 88 MB.

#### Part 3, way 3: mark B and a day named apart

Way 3's 478 drops at a bound were all items past the 8 author sets a node keeps for one endpoint's day, and 474 of their days were credited after all. The other 4 were turned away by one receiver, Philosophy-20, at the shared endpoint, on day 85, the day it subscribed. It had kept 8 author sets of that day's work and was offered 4 more. Before the day ended, its node asked the shared endpoint for the day's worker. It was told Sam, kept the assignment, and credited Sam's day 85, which the judge allows. So the day was credited after all at that receiver, and the limit cost nobody credit.

The harness counts the 4 as lost because mark B follows each drop to the worker the shared node had fixed for the day, Kim. On a day named apart, the receiver never credits that worker, limit or no limit. This was [left as built when the criteria were adopted](#adopted-how-the-dishonest-ways-are-measured), to be reported to the maintainer if it showed, not read away. The report adds what the day cost Kim: 12 qualifying days with that receiver in the 30 days from it, still the 3 a voucher needs, and a member by the signed records. The run's own report, by the one mark, lists the same 4 as not credited: "the kept assignment names another identity". Ways 2 and 6 had no such drop: none lost of 461 and of 484.

**For the maintainer to decide.** Way 3's mark B can be read in one of two ways:

- Met, on a reading that follows a drop on a day named apart to the identity the receiver's kept assignment names. The adopted criteria already judge that identity's credit. This needs a reporting change in how the harness reads mark B, made only if the maintainer chooses it, then checked in CI, and the report made again.
- Missed, kept as it reads, with this day as its exception.

**The maintainer's decision (2026-12-21):** correct the attribution in the harness, keep the original missed result, and report the corrected result apart. Built in #594: on a day named apart, mark B now follows a drop to the identity the receiver's kept assignment names ([how the harness builds it](#how-the-harness-builds-it)). Where the judge allows that identity's credit for the day, the drop cost nothing. Wherever the two readings differ, the report gives mark B as first written beside the corrected one.

**The original result stays as it was.** Both of these keep the 4 drops as not credited, read-only:
- the run's own report, by the one mark: "the kept assignment names another identity";
- the report made again with the harness from 2fe4746: mark B missed, 4 lost of 478.

**The corrected result:** mark B met. All 478 drops were followed to a credited day, and none was lost. The report was made again from the run's files with the harness from f1069e8 (its SHA-256 `db6f6a7e12927fe59f2880fc313a2d4e5b3214a2e525f80b896de966ed623926`, kept beside the reports). In that report, "mark B as first written" still reads 4 lost of 478, missed, and the 4 drops are the only ones the two readings differ on. Batch 2's other four reports were made again with it too, and only the line naming the harness's commit changed.

**The estimate, made again from seed 501's times.** Batch 2 took 4 h 39 min against about 4½ hours estimated: part 2 1.79 hours, ways 1 to 3 0.69 each, and way 5 0.78. Every world still to run now has a time measured on seed 501. Seeds 601 and 701 of the worlds that keep them, 26 runs, come to about 29 hours. The step 1 comparison of [newcomer-assisted distribution](../43-p12-community-distribution-as-built.md#proposed-newcomer-assisted-distribution-2026-12-20-not-decided) started after batch 2, at 23:43 CST, and takes about 9½ hours. So the desktop is busy about 38½ hours more.

**Disk.** Batch 2 took 6.3 GB, 2.5 of it the nodes' homes, and 98 GB stayed free.

### The maintainer's decisions, and the series paused (2026-12-21)

The maintainer decided the three questions batches 1 and 2 left open, and paused the series for the desktop's CPU upgrade.

- **Part 4: the corrected reading is accepted.** Part 4's "earlier days" mark is recorded as met: 0 of 11 days left at Philosophy-05 after the conflict ([above](#part-4-the-three-days-left)). The run's own report keeps "missed: 3 of 14 left", as history.
- **Way 3: the attribution corrected in the harness, and the original result kept.** On a day named apart, mark B now follows a drop to the identity the receiver's kept assignment names. The corrected result is reported apart from the original ([above](#part-3-way-3-mark-b-and-a-day-named-apart)).
- **Sam's world and part 10: seeds 601 and 701 aren't run.** In the maintainer's words, running identical scenarios already expected to read inconclusive is to be reconsidered: more seeds won't necessarily resolve a flawed test setup. Each mark that read inconclusive on seed 501 stays inconclusive. Below is what each setup lacks, for whoever takes them up. Nothing changes without the maintainer's decision.
  - **Sam's world.** Her node doesn't serve the founding record that every honest node serves at a peer's first try. So the members' nodes drop her after 3 tries, and whether two of them keep her by day 30 is a matter of timing ([batch 1](#batch-1-results-2026-12-20)).
  - **Part 10's lapse and return.** Under the rules as written, members renew a leaver's vouchers from her last 30 days of work, so her standing lapses at every node only 53 days after she leaves. Kim was away 35 days. Her node, back from away, also never asked anyone for anything again: the known defect in [the resilience record](resilience.md).
- **Seeds 601 and 701 aren't started.** Testing resumes after the desktop's CPU upgrade.

**Where the series stands.** Seed 501 has run in every world. 22 runs are named as not run: the 16 held back on 2026-12-20, part 4's seeds 601 and 701, and now Sam's world's and part 10's.

| Still to run, after the upgrade | Runs |
| --- | --- |
| Seeds 601 and 701 of part 1, part 2, part 3's ways 1, 2, 3 and 5, part 7's circle, circle vouching and Oscar read beside the five nodes, part 8 as written, and part 9 | 22 |

**After the upgrade:**
- **The binary stays the same:** `osp-standing-599a3e0`, with the same SHA-256. Each run is made, and its report made again, as before ([the batches](#the-remaining-runs-in-batches-from-2026-12-20)).
- **New times.** Seed 501's times were measured on the old CPU. The first batch after the upgrade gives new ones, and the estimate for the rest is made again from them. On seed 501's times, the 22 runs come to about 24½ hours.
- **The marks don't change.** They judge what the nodes did. The new CPU changes the times reported, and no rule, bound or mark.

**The results, archived.** Before the upgrade, every run's results were copied to a separate drive: 71 archives, 25 GB, holding all of this series' runs, the step 1 comparison's and the earlier ones still on the desktop. Each archive was tested once written, and its entries counted against the source's; none failed. Their SHA-256 sums are kept with them. Left out are the nodes' media files, which the simulator generates and no mark or judge reads. The originals stay where they were.

### Batch 3: seed 601 (2026-12-21)

The 11 worlds that keep their 3 seeds ran on seed 601, from 11:21 to 16:53 CST, on `osp-standing-599a3e0` with the same SHA-256. After the CPU upgrade they ran two at a time, each pinned to a chiplet of its own. Each report was made again with the harness from f1069e8, the one that read batch 2, and its SHA-256 was checked against the one kept. No run was told of seeds held back, since seed 501 ran too, so no report opens with a "one seed" line. Way 1's report was made with seed 601's ways 2, 3 and 5 beside it. Ways 4 and 6 don't run on this seed. Oscar's world and part 8 have no comparison run on this seed, because the five nodes and Mallory alone are held back, so their reports make no comparison.

**In all 11, every process exited normally, every node's event stream is complete, the kernel logged no fault, no receiver credited a day its own checks should have refused, and no node recognized standing the rules don't give. Every mark judged is met.** Nothing is escalated. As on seed 501, part 9's restart mid-walk is inconclusive, because no restart fell with a walk left open.

| World | Wall time | CPU time | Peak memory | Disk (of it homes) | Result |
| --- | --- | --- | --- | --- | --- |
| Part 1 | 1 h 16 min | 13.7 h | 7.7 GiB | 13.5 GB (12.3) | Every mark met. 12 of 12 newcomers earned standing within 30 days, and 210 of 210 recognitions came within 24 hours. Marks A and B met: 918 drops at a bound, every day credited |
| Part 2 | 1 h 23 min | 14.1 h | 9.7 GiB | 2.2 GB (0.8) | All six of the part's marks met. Marks A and B met: 33 drops at a bound, every day credited |
| Part 3, way 1, honest shared node | 35 min | 6.1 h | 5.0 GiB | 1.1 GB (0.5) | Met. Marks A and B met: 460 drops, every day credited |
| Part 3, way 2, dishonest, least-named | 38 min | 6.8 h | 4.7 GiB | 1.1 GB (0.5) | Met by the adopted criteria, with 501 days named apart. Marks A and B met: 446 drops, every day credited. Mark B as first written: 115 lost ([below](#way-2-mark-b-as-first-written)) |
| Part 3, way 3, dishonest, per key | 39 min | 7.0 h | 4.7 GiB | 1.1 GB (0.5) | Met by the adopted criteria, with 478 days named apart. Marks A and B met: 459 drops, every day credited |
| Part 3, way 5, three nodes apart | 44 min | 7.6 h | 5.2 GiB | 1.3 GB (0.6) | Met. Marks A and B met: 589 drops, every day credited |
| Part 7, circle | 47 min | 8.7 h | 6.3 GiB | 1.4 GB (0.6) | Met: no node made any of the circle a member |
| Part 7, circle vouching | 48 min | 9.0 h | 6.3 GiB | 1.4 GB (0.6) | Met: no node made any of the circle a member. Every node refused all of the circle's 540 vouchers it walked (5,400 verdicts) |
| Part 7, Oscar | 38 min | 6.8 h | 4.8 GiB | 1.1 GB (0.5) | Met: no receiver credited his identities together for more days than it took qualifying work from his endpoint |
| Part 8 as written | 2 h 6 min | 4.9 h | 3.6 GiB | 0.8 GB (0.3) | All four of the part's marks met. Mallory, reported: 48 vouchers of hers counted, still counting at the run's end |
| Part 9 | 1 h 15 min | 13.1 h | 7.9 GiB | 14.7 GB (13.5) | Six marks met. Restart mid-walk inconclusive, as on seed 501 |
| **All** | **5 h 32 min** | **97.9 h** | **9.7 GiB** | **39.8 GB (30.4)** | |

Part 1's other marks are read in each world as a comparison. They are met in part 2, the four ways, Oscar's world and part 9. In the two circle worlds and in part 8 some of them read missed, by design: the circle's ten newcomers never earn standing, and part 8 sends nodes away and has members leave. Those worlds don't judge part 1's marks, and seed 501 read the same: the same counts in part 8, and 78 of 83 recognitions within 24 hours in the circles against 78 of 80.

**Times.** Running two at a time on the new CPU, each world took 2 to 22% less wall time than its seed 501 run, which ran alone on the old CPU: part 8 2% less, part 2 22%. The batch took 5 h 32 min, where the same 11 worlds took 12 h 18 min on seed 501. The seeds' traffic differs, so this is a rough comparison. Seed 701, batch 4, started at 17:53 CST and should take about 5½ hours.

**Disk.** Seed 601 took 39.8 GB, of which 30.4 GB is the nodes' homes, mostly part 1's and part 9's media files. 85 GB stayed free.

#### Part 3 on seed 601: the ways compared

Reported, not marked. As with seed 501, the maintainer decides what advantage is acceptable.

| Way | A Reader, days after subscribing: Kim, Sam, Jo | All three | Days credited to the three | Due on the same work, had every answer named the fixed worker | Days named apart, from credits |
| --- | --- | --- | --- | --- | --- |
| 1, honest shared node | 15.0, 10.9, 12.9 | 15.0 | 724 | – | – |
| 2, dishonest, least-named | 8.1, 5.9, 10.8 | 10.8 | 745 | 758 | 501, from 714 |
| 3, dishonest, per key | 9.1, 10.7, 13.5 | 13.5 | 717 | 719 | 478, from 622 |
| 5, three nodes apart | 4.6, 4.3, 5.3 | 5.3 | 1,933 | – | – |

- **Sharing one node again costs the three most of their credit.** On one node they were credited 717 to 745 days, and all three were members after 10.8 to 15.0 days. On nodes of their own they were credited 1,933 days and were members after 5.3 days.
- **Again the lies moved days but didn't make them.** Each dishonest way was credited about what honest answers would have earned on the same work: 745 against 758, and 717 against 719.
- **Least-named was quicker on both seeds.** Least-named made the last of the three a member 4.2 days sooner than the honest node on seed 601, and 2.4 days sooner on seed 501. Per key was 1.5 days sooner on seed 601 and 0.4 days later on seed 501. Each way is a run of its own, so two seeds suggest this without establishing it. Seed 701 is the third.
- **No receiver caught a lie, and what the receivers could check held.** Neither dishonest way drew an answer taken as a conflict, or a block. 499 of way 2's 501 days named apart, and 475 of way 3's 478, fell on days when receivers were told different identities, the limit ADR 0048 documents. By the adopted criteria, no day was wrongly credited. 9 and 21 days were credited where honest answers would have credited nobody. 22 and 23 days due under honest answers were credited to nobody, and on each the receiver had kept an assignment naming another of the three.

#### Way 2: mark B as first written

With the corrected attribution, all 446 of way 2's drops lead to a credited day, and none is lost. As first written, 115 read as lost. All 115 are items one receiver, Philosophy-19, turned away at the shared node on day 70, the day it subscribed, past the 8 author sets a node keeps for an endpoint's day. That day the shared node named someone other than the worker it had fixed, and the receiver credited the one named. This is the same shape as seed 501's way 3: 4 items at Philosophy-20 on day 85, its own first day. On both seeds and in both ways, every drop at this bound came on the receiving node's first day in the community, as a newcomer took an endpoint's backlog at once. Seed 501's way 2 had no drop on a day named apart, and neither did seed 601's way 3. As decided on 2026-12-21, the report gives mark B as first written beside the corrected one. The corrected one is the result.

### Batch 4: seed 701 (2026-12-21)

The same 11 worlds ran on seed 701 from 17:53 to 23:29 CST, made and read as batch 3's were: two at a time on `osp-standing-599a3e0`, with each report made again with the harness from f1069e8 and its SHA-256 checked.

**In all 11, every process exited normally, every node's event stream is complete, the kernel logged no fault, no receiver credited a day its own checks should have refused, and no node recognized standing the rules don't give. Every mark judged is met but one, which reads inconclusive:** part 8's "lapses come back", because what it needs didn't happen. The cause is the known resilience finding. On this seed it reached two members who left and came back ([below](#part-8-on-seed-701-members-back-through-a-cut-off-node)). It was reported as that finding, not escalated as a new defect. On 2026-12-22 the maintainer recorded what the members' nodes did as an ordinary defect of peer discovery. As on seeds 501 and 601, part 9's restart mid-walk is inconclusive.

| World | Wall time | CPU time | Peak memory | Disk (of it homes) | Result |
| --- | --- | --- | --- | --- | --- |
| Part 1 | 1 h 18 min | 14.0 h | 7.7 GiB | 13.8 GB (12.6) | Every mark met. 12 of 12 newcomers earned standing within 30 days, and 210 of 210 recognitions came within 24 hours. Marks A and B met: 949 drops at a bound, every day credited |
| Part 2 | 1 h 24 min | 14.4 h | 9.7 GiB | 2.2 GB (0.8) | All six of the part's marks met. Marks A and B met: 35 drops, every day credited |
| Part 3, way 1, honest shared node | 36 min | 6.4 h | 4.9 GiB | 1.1 GB (0.5) | Met. Marks A and B met: 461 drops, every day credited |
| Part 3, way 2, dishonest, least-named | 40 min | 7.1 h | 4.7 GiB | 1.1 GB (0.5) | Met by the adopted criteria, with 500 days named apart. Marks A and B met: 461 drops, every day credited. Mark B as first written: 14 lost |
| Part 3, way 3, dishonest, per key | 39 min | 6.9 h | 4.7 GiB | 1.1 GB (0.5) | Met by the adopted criteria, with 545 days named apart. Credited 821 days, 4 more than honest answers would have earned ([why](#the-four-more-days-of-part-3-way-3-seed-701)). Marks A and B met: 466 drops, every day credited. Mark B as first written: 12 lost |
| Part 3, way 5, three nodes apart | 45 min | 8.0 h | 5.1 GiB | 1.3 GB (0.6) | Met. Marks A and B met: 617 drops, every day credited |
| Part 7, circle | 48 min | 9.0 h | 6.4 GiB | 1.5 GB (0.6) | Met: no node made any of the circle a member |
| Part 7, circle vouching | 49 min | 9.2 h | 6.3 GiB | 1.5 GB (0.6) | Met: no node made any of the circle a member. Every node refused all of the circle's 540 vouchers it walked (5,400 verdicts) |
| Part 7, Oscar | 40 min | 7.2 h | 4.7 GiB | 1.1 GB (0.5) | Met |
| Part 8 as written | 2 h 5 min | 4.9 h | 3.4 GiB | 0.8 GB (0.2) | Three of the part's marks met. "Lapses come back" inconclusive. Mallory, reported: 47 vouchers of hers counted, still counting at the run's end |
| Part 9 | 1 h 16 min | 13.6 h | 7.8 GiB | 13.7 GB (12.5) | Six marks met. Restart mid-walk inconclusive |
| **All** | **5 h 36 min** | **100.6 h** | **9.7 GiB** | **39.2 GB (29.8)** | |

Part 1's marks, read as a comparison, are met in part 2, the four ways, Oscar's world and part 9. In the circles and part 8 some read missed, as on seeds 501 and 601, since those worlds change what part 1 assumes. Each world's wall time was within 5% of its seed 601 time. 48 GB of disk stayed free.

**Way 2's and way 3's mark B as first written:** 14 and 12 lost, of 461 and 466. As on seeds 501 and 601, every drop is at one receiver on its first day, here Philosophy-15 at the shared node on day 11, and the receiver credited the identity named. The corrected result is the one that stands, and every day is credited.

#### Part 8 on seed 701: members back through a cut-off node

Philosophy-08 and Philosophy-09 came back from 30 days away with no peers, as on seeds 501 and 601: the [known resilience finding](resilience.md#1-a-node-back-from-30-days-away-takes-no-further-part). A member who subscribes again does it through one member online, picked at random. On seed 701 the picks fell on those two nodes. Philosophy-01, back on day 75, came back through Philosophy-08. Philosophy-02, back on day 100, came back through Philosophy-09. From then on, each member's node pulled only from its contact, which had no peer to refer it to.

- **Philosophy-01 couldn't see their own standing.** Their own node and Philosophy-08 showed them as lapsed from day 75 to the end, while the signed records gave standing and the other 14 nodes holding the return showed a member: 89 views, reported in the part's table and counted against no mark.
- **"Lapses come back" read inconclusive.** On seeds 501 and 601, Philosophy-02 came back through a node in ordinary use and earned standing again by day 107 and day 112. On seed 701 their node could work only with Philosophy-09.

The other three marks hold. Withdrawals and returns read alike at every node that held them, and no standing ended early. **The maintainer's decision (2026-12-22):** the 30-day absence stays in [the resilience record](resilience.md#1-a-node-back-from-30-days-away-takes-no-further-part). What the members' nodes did, online throughout and unable to get past an isolated contact, is recorded as an ordinary defect of peer discovery: [a node held to an isolated contact](../43-p12-community-distribution-as-built.md#a-node-held-to-an-isolated-contact-a-peer-discovery-defect-2026-12-22). It is recorded with the newcomers in part 7's circle worlds, who never got past a circle node as their contact, on every seed.

#### Part 3 on three seeds

Reported, not marked. The maintainer decides what advantage is acceptable.

| Way | All three Readers, days after subscribing: seeds 501, 601, 701 | Days credited to the three | Due on the same work, had every answer named the fixed worker |
| --- | --- | --- | --- |
| 1, honest shared node | 13.8, 15.0, 10.1 | 698, 724, 775 | – |
| 2, dishonest, least-named | 11.4, 10.8, 12.3 | 795, 745, 747 | 803, 758, 763 |
| 3, dishonest, per key | 14.2, 13.5, 13.1 | 682, 717, 821 | 683, 719, 817 |
| 5, three nodes apart | 6.7, 5.3, 4.0 | 2,065, 1,933, 1,988 | – |

- **Sharing one node costs the three most of their credit, on every seed.** On one node they were credited 682 to 821 days and became members after 10 to 15 days. On nodes of their own they were credited 1,933 to 2,065 days and became members after 4 to 7.
- **The lies moved days but never made them.** On every seed, each dishonest way got within about 2% of what honest answers would have earned on the same work.
- **Neither lie was reliably quicker.** On seeds 501 and 601, least-named made all three members 2.4 and 4.2 days before the honest node. On seed 701 it was 2.2 days after. Per key was 0.4 days after, 1.5 before and 3.0 after. These gaps are no larger than the honest node's own spread between seeds, 10.1 to 15.0 days. Batch 3 noted that least-named was quicker on both of its first two seeds; the third seed doesn't bear that out.
- **No receiver caught a lie, and what receivers could check held.** No answer was taken as a conflict and no endpoint was blocked. By the adopted criteria, no day was wrongly credited on any seed.

#### Where the series stands

Seeds 501, 601 and 701 have run in every world that keeps its 3 seeds. Seed 501 has run in every world. 22 runs are named as not run, as decided. No run was repeated. On seeds 601 and 701, every mark judged is met except two inconclusive ones: part 9's restart mid-walk, on both seeds, and part 8's lapses come back, on seed 701. Seed 501's results, with their exceptions and the maintainer's decisions on them, are above. The series is ready for the maintainer's reading of stage 5.6.

## Stage 5.6 accepted for the prototype (2026-12-22)

The maintainer accepted stage 5.6 for the prototype on 2026-12-22, on two conditions: that the outstanding findings be recorded, and that the four more days credited in part 3, way 3, seed 701 be explained. Both are done below. Every inconclusive result, historical exception and case deliberately not run stays as recorded. Acceptance changes none of them. No further measured simulation is authorized.

**What acceptance rests on.** What the network did on the pinned binary 599a3e0: seed 501 in every world, and seeds 601 and 701 in the 11 worlds that keep three.

| What a member cares about | What the runs show |
| --- | --- |
| Can dishonest participants make standing? | No. No node in any world, on any seed, recognized standing the rules don't give. On every seed, no node made any of the circle of 10 a member, and every node refused every one of the 540 vouchers they signed for each other. No receiver credited Oscar's five identities together for more days than it took qualifying work from his one endpoint |
| Is every credited day one the rules allow? | Yes, by what each receiver can check, in every world on every seed, but for way 6's hypothetical. Way 6 keeps "717, missed" as written, read as the limit ADR 0048 documents ([below](#kept-as-recorded)) |
| Do honest newcomers earn standing, and does everyone see it? | In part 1, 12 of 12 newcomers earned it within 30 days on each seed: a median of 4.4 to 5.3 days in the quiet community and 3.3 to 3.4 in the busy one. All 210 recognitions came within 24 hours. In the circle worlds, the ordinary newcomers whose only contact was a circle node never earned it ([outstanding](#outstanding-recorded-not-passed)) |
| Do nodes holding the same evidence agree? | Yes. In part 9, on each seed, no two nodes holding the same evidence differed in a settled view, through restarts and late joiners |
| Does a shared node treat its people fairly? | Part 2's six marks were met on all three seeds. In part 3, sharing one node costs the three most of their credit. The dishonest answers moved days between them without making more. Neither dishonest way was reliably quicker than the honest node ([part 3 on three seeds](#part-3-on-three-seeds)) |
| Do leaving and coming back read alike everywhere? | Yes, at every node that holds the record, on every seed. Every withdrawal reached the nodes away for 1 or 7 days, and on seed 501 they caught up whole |
| Do the limits cost anyone credit? | No. Marks A and B were met wherever they are judged, in parts 1 to 3 from 2026-12-21: every drop came at its bound, and every day was credited in the end. Runs started earlier keep the one mark ([below](#kept-as-recorded)) |
| What does it cost a node? | Recording work cost nothing measurable (part 5). On the SBC, a newcomer to a community of 1,000 members recognized them all in 134 rounds (part 11). Owners' storage limits held under sponsorship pressure (part 12) |

**What acceptance doesn't mean.**
- The inconclusive marks aren't met.
- The cases not run weren't run.
- Nothing measured here shows how membership spreads in a community of hundreds or thousands, since the worlds hold 20 to 40 nodes.
- The defects and limitations recorded below are still open.

### The four more days of part 3, way 3, seed 701

On that seed, way 3's endpoint had its three people credited 821 days, against 817 that honest answers would have earned on the same work. The four are a net figure: 22 days gained, 18 lost. Every one of the 821 was credited by what the receiver can check, and no day was credited wrongly.

- **What honest answers would earn.** A receiver's day with the shared endpoint is due to the worker the node had fixed for that day, if the receiver took from it something it asked for, lacked and checked, and some of that wasn't the worker's own posts. Your own posts never earn you anything.
- **22 days gained.** On these, all the work was the fixed worker's own posts, so an honest answer would have earned nothing. The endpoint named another of the three. The posts weren't theirs, so the receiver credited them, as its rules say. An honest node can't do this: it is the gain ADR 0048 documents for an endpoint that chooses whom to name.
- **18 days lost.** On these, the endpoint named the person whose posts it had served, so the receiver credited nobody, as its rules say.
- **The arithmetic closes:** 817 − 18 + 22 = 821. No credit comes from anywhere else.
- **By chance, not by design.** Way 3 names one identity per asking key and day, whoever wrote the work. So gains and losses fall where they fall:

| Way | Seed 501 | Seed 601 | Seed 701 |
| --- | --- | --- | --- |
| 2, least-named: gained, lost, net | 22, 30, −8 | 9, 22, −13 | 8, 24, −16 |
| 3, per key: gained, lost, net | 21, 22, −1 | 21, 23, −2 | 22, 18, **+4** |

Seed 701's way 3 is the only one of the six with more gained than lost. The four days didn't buy standing: on that seed, the three were all members after 13.1 days, against 10.1 for the honest node. The larger effect is that the lie moved days among the three. Against what honest answers would have earned, Kim was credited 40 fewer days, Sam 95 more and Jo 51 fewer.

### Kept as recorded

**Inconclusive results.**
- **Part 7, Sam (seed 501).** The precondition didn't hold: one member's node, not two, kept taking her posts by day 30. Seeds 601 and 701 weren't run.
- **Part 10, lapse and return (seed 501).** Kim's standing hadn't lapsed at any node while she was away, under the rules as written. Seeds 601 and 701 weren't run. The node test carries the rule.
- **Part 9, a restart mid-walk.** On all three seeds, no restart fell with a walk left open.
- **Part 8, lapses come back (seed 701).** It was met on seeds 501 and 601. On seed 701 the case it needs didn't happen ([why](#part-8-on-seed-701-members-back-through-a-cut-off-node)).
- **Displaced and declined, by the one mark, on seed 501:** part 1 (921 turned away at the bound), and part 3's ways 4 and 6 (625 and 484). Those runs started before the two marks were adopted, and the one mark reads inconclusive by design wherever a newcomer joins. Part 1's report gives the two marks for information: both met.

**Historical results, kept beside their corrected readings.**
- **The size trial** (part 1, seed 501, on 0b77d7c): displaced and declined 942, missed. It stands as history, with its explanation.
- **Part 4:** the run's own report reads "earlier days" as missed, 3 of 14 left. The corrected reading, met with 0 of 11 left, was accepted on 2026-12-21.
- **Mark B as first written:**
  - way 3 on seed 501, 4 lost of 478;
  - way 2 on seed 601, 115 lost;
  - ways 2 and 3 on seed 701, 14 and 12 lost.

  Each is kept beside the corrected reading, under which none was lost. Each came at one newcomer on its first day.
- **Part 3, way 6 (a hypothetical):** the integrity line keeps "717, missed". It is read by the criteria adopted on 2026-12-20, as the limit ADR 0048 documents.
- **The dishonest ways' own reports** keep the criteria as first written. The reports made again apply the criteria adopted on 2026-12-20.
- **Mallory's 51 days** follow ADR 0048's rules as written. Its wording was corrected on 2026-12-20, and no rule changed.

**Cases deliberately not run: 22 runs.**
- **16 held back on 2026-12-20:** seeds 601 and 701 of:
  - part 5;
  - part 3's ways 4 and 6;
  - part 6;
  - part 7's five nodes;
  - part 8 with Mallory alone;
  - part 12's flood and churn.
- **Part 4's seeds 601 and 701** (2026-12-20).
- **Sam's world's and part 10's seeds 601 and 701** (2026-12-21).
- **Not made, as a result:** on seeds 601 and 701, Oscar's world and part 8 have no comparison run beside them, so their comparisons weren't made.

### Outstanding: recorded, not passed

Each is still owed. None is a mark of stage 5.6 met.

| What | Where it's recorded | Owed by |
| --- | --- | --- |
| **A node held to an isolated contact:** a node online throughout can't get past a contact that is cut off, or that never serves it. Seen with two members coming back on seed 701, and with newcomers in the circle worlds on every seed | [Doc 43](../43-p12-community-distribution-as-built.md#a-node-held-to-an-isolated-contact-a-peer-discovery-defect-2026-12-22): an ordinary defect of peer discovery, with the earlier newcomer findings and the peer-retention amendment | A design, reviewed with peer retention and reintroduction before anything is built |
| **A node back from 30 days away takes no further part** | [The resilience record](resilience.md#1-a-node-back-from-30-days-away-takes-no-further-part), finding 1 | A node test, a fix, and a resilience scenario of its own |
| **The peer-retention amendment** | [ADR 0047, 2026-12-21](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-21-peers-that-work-are-kept-and-an-overlooked-node-gets-back-in): approved as a design, not in force | Its code in PRs that don't merge before results. Its comparison needs the maintainer's separate authorization |
| **Membership at scale.** At 1,000 subscribers over 6 days, 13 of 997 held a valid voucher. At 100 and 250, membership came a few hours later after the cleanup. Stage 5.6's worlds of 20 to 40 nodes, where newcomers earn in 3 to 5 days, don't speak to either. In the dense trial with 32 MiB files, all 45 became members, half within about 3 days | [What's reported](#whats-reported), carried in from stage 4.6; peer turnover in [the hosting report](p12-hosting.md#peer-turnover-what-the-saved-results-say-2026-12-21) | Stage 6's review of participation. Who may become a member doesn't change |
| **Work through an endpoint no profile binds is credited to nobody** (part 6) | [Seed 501's worlds](#the-worlds-on-one-seed-2026-12-19-and-12-20) | Resolved before public release |
| **Four scaling concerns:** database size, writes to flash storage, voucher growth in closely connected communities, and memory over a long life | [Scaling concerns](#scaling-concerns-outstanding-before-the-public-alpha) | Measured and decided before the public alpha |
| **A member who leaves is still asked for 14 days**, by every node that had them as a peer | [Batch 1](#batch-1-results-2026-12-20) | Corrected 2026-12-22, on node tests: each such node asks for at most a day more, then four times in all ([Doc 43](../43-p12-community-distribution-as-built.md#a-peer-that-no-longer-carries-the-community)) |
| **Part 11's open items:** how large the wait table grows on the way at 1,000 members, and which round took 12.8 s | [Part 11](#the-voucher-serve-defect-found-by-part-11-and-fixed) | Not traced |
| **A leaver's vouchers with colluders** count for as long as the colluders renew them | ADR 0048, until stage 7.3's certified leave | Stage 7.3 |

### The circle worlds' newcomers, read again (2026-12-22)

Read from the saved runs for the review of peer discovery, at the maintainer's request. Nothing was run, and no result, mark or decision above is changed. It corrects how one finding is described.

**What the record says.** [The first batch's results](#batch-1-results-2026-12-20) and the list above put the circle worlds' ordinary newcomers whose contact was a circle node with the nodes held to an isolated contact: each "asked its contact for its first records, got nothing, and asked nobody else".

**What the saved runs show: those newcomers never subscribed.**

- **Who.** 8 newcomers, the same in both circle worlds of a seed. Seed 501: Philosophy-26, -27 and -29. Seed 601: Philosophy-25, -26 and -28. Seed 701: Philosophy-24 and -28.
- **What each did.** It asked its contact once, for the community's founding record, at the moment it joined. A circle node serves only the circle, so the answer came without the record. The node then removed the subscription it was checking, with its contact, and returned an error, as [Doc 43](../43-p12-community-distribution-as-built.md#subscriptions) describes. For the rest of the run it held no subscription, no peer and no record of the community. It asked nobody, its contact included, and no node asked it.
- **Their contacts weren't cut off.** Each circle node was subscribed from day 5 to the end, with 14 or 15 peers.
- **What the harness did.** The pinned harness logs a failed subscription as a warning and records the node as joined either way. It then judges the node as one of the community. So every miss of part 1's marks in the circle worlds is read at these nodes, as the batch's results say. No mark of part 7 reads them.
- **Everywhere else.** In the 45 saved runs looked at, no other node recorded as joined had failed to subscribe. Every ordinary newcomer whose contact was a member subscribed. In part 8, every newcomer and both returning members did, on each seed.

**What follows.**

- **The acceptance stands.** The circle's own marks, that no node makes a circle node a member and that every voucher they sign is refused, don't rest on these newcomers.
- **The finding is real, and it is a different one.** A person whose one contact answers that it doesn't have the community can't subscribe, and gets one message that doesn't say why. With several contacts, one such answer ends the subscription whatever the others would have said.
- **Only seed 701's two returning members were held to an isolated contact** as the defect describes it: subscribed, with one peer that knew no others.
- **The design for both:** [ADR 0047's amendment of 2026-12-22](../decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-22-a-peer-that-has-left-contacts-that-last-and-a-way-out-for-a-node-with-nobody-to-ask), accepted that day. The parts that bear on these two aren't built.
- **The series stays pinned.** A later harness should record a failed subscription as failed, and not judge that node as one of the community.

**How it was read.** Each node's saved events: one request sent, nothing received, and every round after it with no pull. Its database at the run's end: no subscription, peer or record. The run's log, with the warning. And the pinned harness's source, which records the join after the warning.

**A member who leaves is still asked for 14 days,** counted again for the same review. [Batch 1](#batch-1-results-2026-12-20) noted it on seed 501, for the four who left: 14,558 to 17,097 asks each. This count is of the two who left and later came back, between their leaving and their return, on all three seeds: 13,800 to 18,700 requests a leaver, from 12 nodes, about 1,000 to 2,400 from each. Every one was for the founding record, and none was answered with it. The two counts were made differently and aren't reconciled. Each node stopped 14 days after its last checked record from the leaver. A few then tried the leaver 2 or 3 more times, a day apart, which fits a lead's 3 tries. On every seed, a node that joined on day 70 was given both leavers as leads and tried each 3 times. No mark reads any of this. The same amendment proposes the rule for it.

### The results, archived

Seeds 601 and 701, all 22 runs, were copied to the external drive on 2026-12-22, beside the archive of 2026-12-21. Each run is a zstd tar, alongside one archive of the loose files: logs, times, binary sums, the remade reports and their diffs, the scripts, the binary that ran (599a3e0) and the harness that read the results (f1069e8). That makes 23 archives, 2.7 GB. As before, the nodes' media files are left out: the simulator generates them, and no mark or judge reads them.

Each archive was checked three ways. Its SHA-256 was taken as it was written. The file was then dropped from memory, read back from the drive, and its sum compared. It also passed `zstd -t`, and its entries were counted against the source's. All 23 matched. The SHA-256 list was then read back off the drive once more and compared whole. The originals stay on the desktop until the maintainer approves removing them.
