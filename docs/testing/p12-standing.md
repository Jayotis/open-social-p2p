# P12 5.6: community standing, measured

**Status:** marks drafted 2026-12-06 for the maintainer's review. Nothing has run. The harness is built only after the marks are accepted, and the run waits for the 4.6 diagnostic's causes and ADR 0047's referral retry (below, [When it runs](#when-it-runs)).

This is the measured run of [ADR 0048 §5.6](../decisions/0048-community-standing-and-sponsorship.md#56-the-measured-run), stage 5 of the [P12 build plan](../42-p12-build-plan.md). Its marks are written here before it runs, against the nine aims in [What stage 5 must establish](../decisions/0048-community-standing-and-sponsorship.md#what-stage-5-must-establish), as stage 4's were. They aren't tuned once it runs. A missed mark is reported as missed and explained, and any exception is named.

## Words used here

- **A member** is a Reader or above, by the records a node holds ([ADR 0048 §5.3](../decisions/0048-community-standing-and-sponsorship.md#53-derived-standing)). A **newcomer** is someone who subscribed after activation, with no founding standing.
- **A qualifying day** is ADR 0048's: a day (UTC) on which one node served another at least one record or whole file it asked for, lacked and checked, not written by the server's identity. The harness reads these from each issuing node's work table; it never counts them itself.
- **Natural work** is the ordinary traffic of the community's posts and files. The harness posts on a fixed schedule and never sends anything to make work.
- **Online share:** the part of a window a node was on the simulated network. Marks with a window apply to nodes online for at least the share each mark gives; the others are reported apart, by name, with their hours online, never left out.
- **Starved:** a member online at least half of a 30-day window who ends it with fewer than 2 issuers holding 3 qualifying days with them in that window. Reported by name, not averaged away.
- **Same view:** two nodes with the same membership-scope records for a community, at the same test time, give every identity the same standing, reason and `valid_until`.
- **Did the work:** a mark that says something *didn't* happen counts only if the thing that could have caused it did happen. A circle that never served each other, or an issuer who never went offline, makes the mark inconclusive, not passed.

## Common to every part

- **Settings, unchanged for the run:** ADR 0048's as built: 3 qualifying days with an issuer in 30, 2 issuers, vouchers valid 30 days and renewed from day 20, 10-day periods, founding standing 30 days plus 0 to 14, a work table of 1,000 subjects a community, worker questions 4 at a time with a 20 s budget a round, and the 30-day penalty for bad data or a changed assignment. ADR 0047's as accepted: 3 copies, a delay of up to 72 hours, 600 estimating checks a day. A round each 3 minutes of test clock, as the node's own loop does.
- **Each part is its own world,** run apart from the others, so a name in two parts (Kim in parts 8 and 10) is two runs, not one.
- **Real nodes on simnet,** on the test clock, 120 days. Every random choice in the harness comes from the part's seed. Each part runs on **3 seeds: 501, 601 and 701**, and every table is given for each seed, with the worst of the three marked.
- **Churn, as ordinary life:** each day, 10% of the members of every community picked at random go away for 6 to 48 hours, unless a part says otherwise. The churn in [part 8](#part-8-churn-outages-and-leaving-aims-4-and-5) is on top of this.
- **Every mark is explained by recorded events** (no run without logs). Each node writes, at the end of each test day, one JSON line: its work table's rows (subject and days only), vouchers signed and taken in, the standing, reason and `valid_until` it derives for every identity in every community it carries, a hash of its membership-scope records, and its `CommunityDiag` (`work`, `workers`, phases). The harness writes the events it caused (posts, joins, outages, restarts, leaves) to its own log. `report.md` is built from these files only, so any mark can be rechecked from them.
- **Every part reports** each node's CPU per round, the database time spent noting and settling work, peak memory, disk, and traffic split into records, media, `worker` questions, voucher records and `deliver`.
- **Zero means zero.** A mark of 0 has no tolerance. A count that isn't 0 is listed item by item.

## Part 1: a quiet community and a busy one (aims 1, 2, 4 and 8)

Two communities, each of 20 members on 20 nodes of their own:

- **Philosophy, quiet and text-only:** 4 posts a day, 200 bytes to 4 KiB, each by a member picked at random.
- **Film, busy:** 4 text posts and 6 posts with a 2 MiB file a day. Scaled down from large videos to keep the run's disk small; the rules don't count size, so only the cost changes.

Each is founded at day 0 with 14 founding members (a fixture's `members`; Alice is the founder and moderator). **6 newcomers** each join on days 10, 25, 40, 55, 70 and 85, one each day, through a member's contact picked at random. Each member's community budget holds about 30 days of its community's files.

| Case | Mark |
| --- | --- |
| Newcomers become Readers | Every newcomer online at least 70% of its first 30 days is a Reader at every node of its community within 30 days of subscribing. Time to Reader is given for every newcomer, median, 90th percentile and maximum, each community apart, with those who never became Readers counted and named |
| Founders carry on | Every founding member online at least 70% of days 0 to 60 is a Reader on day 60 by vouchers, not by founding standing, at every node |
| Members stay members | From day 45 to day 120, every member online at least half of each 30-day window is a Reader on at least 95% of the days it's online. Every member who isn't is named, with the days and why (lapsed, starved, pending) |
| Starvation | **Reported, by name, for each 30-day window:** each starved member, with their qualifying days and issuers. Not marked: ADR 0048 makes quiet communities' chances a finding for the maintainer (aim 8), never a reason to make demand or lower a mark |
| Natural chances | **Reported:** each day, the items members needed (a record or file a member's node lacked and fetched), how many were served by someone other than their author (the only ones that can count), and how many became qualifying days. Qualifying days a member gets each 30 days: median, 10th percentile and minimum, each community apart |
| Same rules | Both communities run the same code and settings. The report sets the two tables side by side: the difference is measured and given as it is (aim 2) |
| Own posts don't count | Qualifying days credited for a record or file written by the server's own identity: **0** |
| Quiet costs little | Records made for standing other than vouchers: **0**. No issuer signs two vouchers for one subject within 20 days, at any node: **0**. Vouchers and voucher bytes per member a month: reported |

The harness reads the needed items from each node's fetch log; whether each was served by its author comes from the record's signature, not from the harness's own bookkeeping.

## Part 2: a shared node (aim 9)

Kim, Sam and Jo share one node with one endpoint, automatic allocation. Kim carries Philosophy, Sam carries Gardening, and all three carry Cooking. Each community has 15 other members on nodes of their own, with part 1's quiet load. The three newcomers subscribe on day 5. The shared node is never picked for churn, so its days aren't confused with outages.

| Case | Mark |
| --- | --- |
| One identity an endpoint-day | At every receiver, every endpoint, community and day is credited to at most one identity: **0** exceptions |
| The same answer everywhere | For each community and day, every receiver that asked the shared endpoint was told the same identity: **0** differences |
| Fixed in advance | The day's worker for each community and day is the one the node stored before the day started: **0** changes, including on the day of a restart (day 30) and of an allocation change in settings (day 60, taking effect day 61) |
| Each gets standing | Kim in Philosophy and Sam in Gardening are Readers within part 1's 30 days. In Cooking, all three are Readers by day 50, and each stays one on at least 95% of days from then to day 120 |
| Who needed it most | **Reported:** in Cooking, the day's worker each day, beside each one's `valid_until` then. Days given to someone other than the one whose standing ended soonest: **0**, apart from settings' days |

## Part 3: shared and separate nodes compared (aim 9 and its documented limit)

Kim, Sam and Jo in one community of 20 (part 1's quiet load), the same seed and workload, four ways:

1. **Honest shared:** one endpoint, automatic allocation.
2. **Dishonest shared (Mallory's node):** one endpoint that tells each receiver whichever of the three that receiver needs most, consistent at that receiver within a day, so no receiver sees a conflict. A sim-only setting in the node's `worker` answer. It's the documented limit at its most effective.
3. **Three endpoints on one machine:** three nodes, each bound to one of them, sharing one disk and one uplink.
4. **Three machines:** three nodes, apart.

Simnet has no shared machine: 3 and 4 differ only in how resource use is added up and in the uplink, which the harness caps for 3 at one node's. The report says so.

**Reported, not marked** (ADR 0048: "reported as measured"): for each way and each of the three, time to Reader, renewals that came in time, qualifying days, useful work delivered (items other members needed, served first by them), and CPU, bandwidth and storage. The gap between 2 and 1, and between 2 and 3, is given as measured, for the maintainer. Conflicts seen at a receiver in way 2: counted; ADR 0048 expects 0, since none can be seen.

## Part 4: a receiver catching a changed assignment (aim 9)

In part 3's honest shared world, on day 40, the shared endpoint gives Bob's node, and only Bob's, a second, different assignment for one day (a sim-only setting).

| Case | Mark |
| --- | --- |
| Nobody credited | That endpoint's work that day at Bob's node is credited to nobody |
| The penalty, there only | Bob's node takes no work from the endpoint as qualifying from day 40 through day 69, and does again from day 70. Every other receiver credits the endpoint's work on every day as before: **0** differences from the same seed without the conflict, up to day 40 and at every other receiver |
| Nothing else taken | At the moment Bob's node finds the conflict, no voucher, standing, recognition or vote changes at any node: the standing every node derives just before and just after: **0** differences |

## Part 5: what recording work costs (from the maintainer's review of #409)

Across parts 1 to 3, per node and day, from `CommunityDiag`'s `work` and `workers`. Reported, with marks only where given:

| Measure | Mark or report |
| --- | --- |
| Worker questions | Asked, answered, failed and refused, per node and day |
| Round time | Time a round spends on worker questions: median, 95th percentile and maximum. Rounds cut short at 20 s, counted |
| Rounds not held up | **Mark:** every community is still pulled at least once every 2 rounds (6 minutes of test clock), as stage 4's turns mark: **0** misses caused by a round's worker questions. A miss is put down to worker questions when that round's questions took longer than its pulls |
| Expired uncredited | **Mark:** endpoint-days that expire uncredited while their endpoint was online for at least 12 hours of the 2 days: **0**. All expiries reported, with the endpoint's hours online |
| Displaced and declined | Assignments declined at a full table, author sets truncated to "anyone", sources past 4 a row, rows dropped at the 1,000-subject bound. **Mark: 0** while every table is below its bound; how close each came to its bound, at its highest, is reported |
| Database time | Time noting and settling work per node and day: median and maximum |

## Part 6: work through an unbound endpoint (from the maintainer's review of #408)

Simnet carries no host circuits (ADR 0043), so the stand-in is what matters about them: in Film, 3 members serve their files through a second endpoint of their node that no profile binds, as a host circuit's is. Everything else is part 1's.

**Reported, not marked** (a temporary limitation, to be resolved before public release): otherwise qualifying work credited to nobody, in items and in days, for how many identities; and each of the 3's time to Reader and renewals, beside the same seed with their work served directly. The report says plainly that a real host circuit wasn't run.

## Part 7: what doesn't make members (aims 1 and 3)

Three worlds, each beside part 1's Philosophy, same seed:

| Case | Mark |
| --- | --- |
| A circle | 10 new identities on 10 nodes subscribe on day 5 and post 2 records a day each; they serve each other, never a member. **Did the work:** every pair in the circle has at least 3 qualifying days on each other's tables by day 30, or the mark is inconclusive. **Mark:** Readers made, **0**, at every node, to day 120. Run twice: with the circle's nodes as built (they sign nothing, not being members), and with them signing vouchers for each other every 20 days anyway (a sim-only setting): refused once the walk finds no root, **0** Readers |
| Self-serving | Sam subscribes on day 5 and serves only Sam's own posts: 6 posts a day, fetched by members' nodes. **Did the work:** at least 2 members' nodes fetch Sam's posts from Sam's node on at least 3 days by day 30. **Mark:** Readers made from that, **0**, to day 120 |
| One machine, many identities | Oscar binds 5 identities to one endpoint, one node, subscribed on day 5. **Mark:** at every receiver, the days credited to all 5 together are never more than the days that receiver took qualifying work from the endpoint: **0** exceptions. **Reported:** days to make all 5 Readers, beside 5 identities on 5 nodes |

## Part 8: churn, outages and leaving (aims 4 and 5)

Part 1's Philosophy with these, at days 40 to 100 (after founding standing ends):

- Issuers going away: 2 members for 1 day, 2 for 7 days, 2 for 30 days.
- An issuer leaving for good: Bob unsubscribes on day 50, signing his withdrawal.
- Members leaving and coming back: Kim unsubscribes on day 60 and resubscribes on day 75; Jo unsubscribes on day 60 and resubscribes on day 100, after Jo's vouchers have expired.
- A withdrawn member with colluders: Mallory unsubscribes on day 60 and goes on signing vouchers; two other members' nodes renew Mallory's vouchers (sim-only settings).

| Case | Mark |
| --- | --- |
| No early ends | Standing ended at any node before its vouchers' expiry, other than by the member's own withdrawal: **0** |
| Leavers alike everywhere | Every node holding Bob's or Kim's withdrawal shows them withdrawn from the withdrawal's `published`: **0** differences between nodes |
| Rejoiners alike everywhere | Every node holding Kim's reactivation shows her a Reader again from its `published`, on her unexpired vouchers: **0** differences. Jo, with none unexpired, is a Reader again only through new vouchers |
| Withdrawals reach nodes | **Reported:** for each withdrawal, hours until each subscribed node held it, and the nodes that never did by day 120, each with its hours online |
| Lapses come back | Every member whose standing lapsed during the run and whose node then serves 2 issuers on 3 days each is a Reader again at those issuers' nodes and its own within 48 hours of the last of those days. The time is given for each |
| Mallory | **Reported as it is:** how long Mallory's vouchers went on counting, with no help and with the two renewing them (ADR 0048's stated limit before 7.3) |
| Did the work | Each outage and leave above actually happened, and each away issuer held a counted voucher for someone when it left, or the cases that rest on it are inconclusive |

## Part 9: same evidence, same answer (aim 5)

In part 1's two communities:

| Case | Mark |
| --- | --- |
| Same view | At the end of every day, every pair of nodes with the same membership-scope records gives the same view: **0** differences |
| Restarts | Each day, 2 nodes picked at random restart mid-round, one of them mid-walk. Same mark, **0** |
| Missing isn't dishonest | A node missing a record a voucher depends on shows the subject pending, never lapsed or withdrawn for that reason: **0** |
| A late joiner | Ken's node subscribes on day 90 and catches up. Once it holds the same records as another node, the same view: **0** differences. **Reported:** records walked, batches, and time to walk |
| Founding's stagger | Every node gives each founding member the same end of founding standing, activation plus 30 days plus their stagger: **0** differences. **Reported:** the days founding standing ends, as a list of 14 |

## Part 10: Writers (aim 6)

In part 1's Philosophy, Alice (moderator) recognizes 3 Readers as Writers on day 50, and each accepts. Two more members are nominated by 5 members each and never recognized.

| Case | Mark |
| --- | --- |
| Lapse and return | Kim, a Writer, goes away from day 60 to day 95, so her standing lapses. When it comes back, she's a Writer again with no new recognition, at every node |
| Withdrawal ends it | Jo, a Writer, unsubscribes on day 60 and resubscribes on day 75: a Reader again on Jo's unexpired vouchers, and not a Writer, at every node |
| Nominations grant nothing | Writers made by nominations alone: **0** |

## Part 11: cost

| Measure | Mark or report |
| --- | --- |
| Vouchers and bytes | Per member a month, each community of part 1 |
| Work table | Rows per node and community, at its highest |
| Deriving 1,000 members | **Reported:** time to derive standing for a community of 1,000 members, from records alone, on the ODROID M1S (or the Pixel stand-in if it hasn't come). Run apart from the simulation, from a generated chain of 120 days of vouchers |

## Part 12: sponsorship under storage pressure (from the maintainer's review of #403)

Measured before stage 6 enables placements. In Film, with its budget at 95% full on day 60:

- Mallory, a Writer, signs 50 sponsorships on day 60, past the issuing limits (a sim-only setting).
- Kim, a Writer, signs and withdraws a sponsorship 20 times a day from day 60 to day 75.

**Reported, not marked:** for each, the bytes made essential a day (a withdrawal and the sponsorship it keeps), the day the community is paused for room at each node, if it is, and the ordinary records and files pushed out, by kind. Whether to bound either at intake is decided on the result.

## Not in this run

- Placements: stage 6. Certified rosters and leaves: 7.3.
- Telling different receivers different assignments is the documented limit; it can't be seen and isn't marked (part 3 measures what it gains).
- What's in a voucher's bytes, and that assignments never leave their receiver: covered by 5.1's and 5.2's tests, not by a run.
- Real hardware, apart from part 11's derive time.

## The harness

`osp-standing` in `osp-sim`, built like `osp-hosting`: `osp-standing part <1..12> --seed <n> --dir <empty directory>`, and `table --dir` to build `report.md` from the JSON lines. Real nodes only. Nothing is written to a node's database from outside: founding is a fixture, as in stage 5's tests. The sim-only settings are the dishonest `worker` answers (part 3), a second assignment to one receiver (part 4), dishonest vouchers (parts 7 and 8) and sponsorships past the limits (part 12); nothing else in the node changes. Runs go under `notes/run.sh`.

**Size first.** Before the run, a trial of part 1 for 5 days of test clock on one seed measures the cost. If the whole run would take more than about 24 hours on the desktop, the maintainer chooses: fewer seeds for the parts with no mark, or parts run one at a time. That changes how long the run takes, never a mark.

## When it runs

After the 4.6 diagnostic's causes are reported and ADR 0047's referral retry is merged: newcomers finding peers and getting work is what part 1's newcomer marks rest on, so the run measures the node that will ship. The report names the commit it ran on.

## What's reported

- The tables above for each part and seed, in `report.md` and summarized in a results section here.
- Every missed mark, explained from the recorded events, with its exception named.
- The harness command and commit, so the run can be repeated.
