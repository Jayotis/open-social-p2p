# P12 build plan: Front Page communities

**Status:** Approved by the maintainer 2026-11-29, with all six proposed changes accepted and the rare paths after the core. It turns the agreed product scope ([Docs 20–30](20-p12-organic-communities-working-design.md)) and technical direction ([Docs 31–41](20-p12-organic-communities-working-design.md#11-next-stage--technical-architecture-review-before-development), decisions 1–90) into an order of work. It doesn't reopen those decisions. Where checking the code suggested a change, the change is listed under [Proposed changes](#proposed-changes); the maintainer accepted each. Nothing in P12 is built yet. **Amended 2026-12-10 (accepted the same day):** stage 4 becomes ordinary distribution, and long-term preservation moves to a new stage 9b after founding ([ADR 0047's amendment](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-10-ordinary-distribution-now-preservation-later)). **Stage 4 as built (2026-12-16):** [Doc 43](43-p12-community-distribution-as-built.md).

## What approving this plan meant

1. [ADR 0041](decisions/0041-public-communities-and-stewards.md), as revised on 2026-11-29, is accepted as the umbrella decision for communities.
2. Work follows the stages below, and each stage ends at its exit check.
3. Each proposed change is accepted or refused on its own.
4. The rare-path features listed under [After the core](#after-the-core) wait until after the public release.

The maintainer's note on liveness (2026-11-29): a node exists to work while its owner is away, at work, asleep or on holiday, so it's always on, working in the background for its standing. Stage 7 still measures how quorum behaves when nodes fail.

Made a permanent assumption on 2026-12-20 ([ADR 0006](decisions/0006-desktop-first-always-on-node.md#amendment-2026-12-20-continuous-operation-is-a-permanent-assumption)): home nodes are network infrastructure that stays online continuously. Every stage below designs for that, and its measured run keeps every node online from the time it joins. Recovery from power failures, network interruptions and restarts stays in each stage's tests. Nodes offline for weeks are tested apart, as resilience, and what such a test finds doesn't decide whether a stage is complete. Where a stage below names nodes offline (the author, the moderators, the administrators), that is a fault introduced on purpose in a scenario of its own.

## How each stage runs

- **A spec first.** Each stage opens with a short ADR giving the exact records and fields, database tables, node requests, limits and the tests that will show it works. It lists the few choices the stage needs, each with a leaning, and the maintainer accepts it before code starts. Specs are written just before their stage, not all now, because what an earlier stage builds changes what a later one needs.
- **One piece of work per PR.** Each PR is small enough to review and test on its own, and comes with unit tests and, for anything that crosses the network, a test with real nodes on the simulated network (`simnet.rs`). Ordinary OSP tests keep passing throughout.
- **One measured run per stage.** Its marks are written in `docs/testing/p12-<stage>.md` before it runs. If a mark is missed, the miss is recorded, and any changed mark is a new version with its reason. The mark is never quietly loosened. An exploratory run to find sensible starting values is allowed first and labeled as such.
- **App screens with their stage.** The Front Page tab stays behind a switch in Advanced until the core is done, so nothing unfinished looks finished ([ADR 0031](decisions/0031-app-shell-home-universe-you.md)'s 2026-11-29 revision).
- **Gaps go to the maintainer.** A missing architectural decision found while building is brought to the maintainer, not settled in code.

## What exists to build on

Checked on main at 6428fba and on the open branches, 2026-11-29.

| Mechanism | Where | State |
| --- | --- | --- |
| Signed objects: exact bytes signed and stored, ID = BLAKE3 of the payload bytes, certified signing keys | `osp-proto/src/object.rs`, ADRs 0004, 0010 | Built |
| Payload types (`Person`, `Note`, `Announce`, `Vouch`, `Like`, …), a tagged enum where new record types go | `osp-proto/src/types.rs` | Built; adding types is fine before a public release |
| Follower sync: per-follow outbox cursors, 10 pages a sync, 500 new objects a day, bounded waiting objects (1,000, 20 min) | `osp-node/src/sync.rs` | Built; one author per cursor, not multi-author |
| Storage holds (one stored file, several reasons to keep it) | branch `adr-0026-holds` | Written, not yet compiled or tested |
| Partners per swarm: checked work by direction and day (`partner_days`) | PR #345, ADR 0023 | Third gate run in progress |
| Private viewing endpoint: fresh relay-only key, never tied to the public ID | `osp-node/src/viewing.rs`, ADR 0024 | Built |
| Creator-run replies, read privately | `threads.rs`, `replies.rs`, ADR 0028 | Built; community replies stay separate |
| Graph grouping (Louvain), background regrouping | `cluster.rs`, `world.rs` | Built for the Universe; reusable as a baseline |
| Simulated network with real QUIC; harness and tools (`osp-world`, `osp-crowd`, `osp-month`) | `simnet.rs`, `osp-sim` | Built |
| Clock: `db::now_ms()` plus six direct `SystemTime::now` callers | `osp-node` | One small change makes time injectable |
| App shell Home · Universe · You; node requests (`ClientRequest`, about 170 kinds); Activity and events | `app/lib/shell.dart`, `osp-proto/src/rpc.rs`, `events.rs`, `activity.rs` | Built |
| Project rules, reports, blocks and hide list | ADR 0042 | Built; community moderation sits beside it, not in place of it |
| Earned direct links | ADR 0018 | Not built; P12 doesn't assume it |
| Anonymous proofs, consensus, canonical JSON | none | No dependency in the tree |

## Proposed changes

All six accepted by the maintainer, 2026-11-29.

1. **Drop the canonical JSON library (Doc 32, decision 2).** OSP never serializes an object a second time. Every record is kept and sent as the exact bytes its author signed, and its ID is the hash of those bytes. When Alice proposes a founding agreement, Bob and Kim approve that record's ID, so nobody has to produce the same bytes independently. Nodes do have to compute the same value independently for sets: the electorate, a closed ballot ledger, a roster. For those, hash the sorted 32-byte IDs behind a domain prefix. That gives the same guarantee with no new dependency and no second encoding to get wrong.
2. **Test-only communities are kept out of release builds by the compiler.** A `community-fixtures` cargo feature lets tests and development nodes start a community without a founding election. Stages 4–6 can then be built before elections exist. Release builds are compiled without the feature, and CI checks that they are. Doc 16 already allows labeled fixtures; this makes "never in production" hold mechanically.
3. **Test the two big dependencies before building on them.** Semaphore V4 (anonymous proofs) and Malachite (consensus) each get a short trial, with go/no-go marks set below. If either fails, the alternatives come back to the maintainer before any election or certification code is written.
4. **Use the private viewing endpoint to submit anonymous records.** Ballots, confidence-register entries and member report proofs go out from a fresh relay-only key (ADR 0024). Decision 42 already asks for no identity-bearing envelope, and that endpoint already exists.
5. **Keep the test matrix bounded.** Doc 41's populations (5 to 10,000), hostile shares (1–50%) and outage levels (10–95%) are a menu for choosing scenarios. The outage levels are faults for scenarios built to test them, never the ordinary state of a simulated community (2026-12-20). Run as a full cross product, they would come to about 150 long runs. Each stage picks the few scenarios that test what it built; the final lifecycle run picks a spread across the menu.
6. **Build the core before the public release and the rare paths after it.** The rare paths are listed under [After the core](#after-the-core). They matter years into a community's life, and nothing in the core depends on them. Their specs stay as agreed in Docs 27 and 29.

## Order of work

Stages 4–6 run on test-only communities (change 2) until stage 9 founds real ones. After stage 9, integrated tests use real founding only.

```mermaid
graph TD
  S0[0 Prerequisites: partners, holds, design record] --> S4
  S1a[1a Trial: Semaphore] --> S10
  S1b[1b Trial: consensus] --> S7
  S2[2 Community records and sync] --> S3
  S2 --> S4
  S3[3 Tags and emerging groups] --> S9
  S4[4 Subscriptions and hosting] --> S5
  S5[5 Standing and sponsorship] --> S6
  S5 --> S7
  S6[6 Threads and nested replies] --> S10
  S7[7 Governance history and certification] --> S8
  S8[8 Elections] --> S9
  S8 --> S10
  S9[9 Founding] --> S10
  S9 --> S9b[9b Preservation]
  S6 --> S9b
  S9b --> S12
  S10[10 Moderation and appeals] --> S11
  S11[11 Confidence, rules, vacancies] --> S12
  S12[12 Lifecycle, core part] --> S13
  S13[13 Integrated acceptance]
```

| Stage | Builds | Spec | PRs (rough) |
| --- | --- | --- | --- |
| 0 | ADR 0023 and 0026 step 1 merged; design record merged | none | 3 |
| 1 | Semaphore and consensus trials, reports | trial marks below | 2–3 |
| 2 | Community records, IDs, store, sync, test clock, fixtures | ADR 0045 | 5 |
| 3 | `@-` tags, evidence, emerging groups, Discover list | ADR 0046 | 5 |
| 4 | Subscriptions, community partners, holds, distribution and turnover, budget | ADR 0047 | 7 |
| 5 | Community work, membership vouchers, roles, Writer, sponsorship | ADR 0048 | 7 |
| 6 | Placements, receipts, nested replies, deletion, closure, Front Page views | ADR 0049 | 7 |
| 7 | Governance revisions, named approvals, consensus, rosters | ADR 0050 | 6 |
| 8 | Election definitions, ballots, ballot ledger, validation ledger, results | ADR 0051 | 8–10 |
| 9 | Descriptors and matching, proposals, founding electorate and election, activation | ADR 0052 | 6 |
| 9b | Departures, preservation storage, hosting requests and commitments, checks of keepers, succession, saving a file on purpose | a new ADR | 5–7 |
| 10 | Membership proofs (Semaphore wrapper), actions, reports and threshold hides, removal, restrictions, appeals | ADR 0053 | 7 |
| 11 | Confidence registers, rule changes and review, vacancies, annual review | ADR 0054 | 5 |
| 12 | Lifecycle indicators, history retention, forks and related communities, limited governance | ADR 0055 | 4 |
| 13 | Behavioral populations, lifecycle run, lab and phones | test plan | 5 |

About 80–90 PRs for the core. The last 30 days merged 72 PRs, so the core is on the order of five to seven weeks at that pace, plus long measured runs and any redesign if a trial fails. It's a rough count, not a date.

ADR numbers are as expected today and shift if other decisions land first.

## Stage 0 — finish what P12 builds on

- **0.1** ADR 0023 gate: judge the running third run, write up all three runs, merge #345, check main's CI.
- **0.2** ADR 0026 step 1, storage holds: compile, test, PR, merge. P12 needs holds only, not the rest of Help Distribute.
- **0.3** Merge #337, #338 and this plan once approved. Point the status lines of Docs 20–41 at this plan, and write their wording as plain decisions.

The roadmap's rule stands: P11's backlog comes before P12. This plan doesn't reorder it.

**Exit:** partners and holds on main, CI green, design record merged.

## Stage 1 — trials (Docs 33, 37)

Trial code lives on a branch that is never merged, outside the workspace, so the main build isn't slowed. Only the report is merged: `docs/testing/p12-trial-semaphore.md` and `docs/testing/p12-trial-consensus.md`. Arm64 timings are taken on the Pixel 3 XL through `adb` and labeled as a stand-in until the SBC arrives in December.

**1a Semaphore V4** (`semaphore-rs`, pinned revision). Measure proof time, verify time and peak memory at group depths 10, 16 and 20 on x86_64 and arm64. Record the size of the proving files and how they load with no network. Count dependencies and check their licenses against AGPL-3.0, check RustSec advisories, and check the minimum Rust version (the workspace pins 1.91). Feed it malformed proofs and inputs.

- **Go:** verify ≤ 50 ms on x86_64; prove ≤ 30 s and ≤ 1 GiB peak at depth 16 on arm64; no downloads at run time; licenses compatible; no open advisories; malformed input returns errors, never panics or hangs.
- **Otherwise:** bring the options to the maintainer. RFC 9474 blind signatures need distributed issuers. Linkable ring signatures over Ristretto build on `curve25519-dalek`, already in the tree, but their proofs grow with group size, so they only suit small communities.
- **Result, 2026-11-30** ([report](testing/p12-trial-semaphore.md)): as published it fetches its zkeys at run time, panics on malformed input and has two advisories; adapted on OSP's side it meets every speed and memory mark about 100 times over. The maintainer chose OSP's own wrapper (stage 10.0), for member reports and confidence registers only. Ballots don't use it (stage 8).

**1b Malachite** (consensus core crates only, pinned). Check that it builds within the toolchain, its dependencies and licenses, and whether it fits OSP: a revision number as the height, a proposal's object ID as the value, a different roster at each height, OSP's signing keys, durable voting state, and timers driven by the test clock. Run 4 and 20 in-process validators through a decision, a crash and restart, and a 60/40 split where neither side should decide.

- **Go:** builds with no networking stack of its own; per-height rosters work; all three runs behave as described.
- **Otherwise:** the alternative is OSP's own implementation of the published Tendermint algorithm, with tests modeled on its proofs. That's a larger job, so it goes to the maintainer first.
- **Result, 2026-11-30** ([report](testing/p12-trial-consensus.md)): all three Go conditions met in 30 runs. **Go**, given by the maintainer the same day. Stage 7's spec takes the report's five items: `ProposalAndParts` mode, catch-up of decided revisions through community sync, a durable write-ahead log, no target time, and certificate checks.

**Exit:** both reports, and the maintainer's decision on each.

## Stage 2 — community records and sync (Docs 32, 34; ADR 0045)

- **2.1 Test clock.** `db::now_ms()` and the six direct callers read one clock that tests and `osp-sim` can drive. Production behavior doesn't change. This comes first because every later stage has expiries and deadlines to test in accelerated time.
- **2.2 Record types.** A community record family in `osp-proto`. Each record names its community ID and scope (discovery, content, membership, moderation, administration). The community ID is the object ID of its founding record. A thread ID is `BLAKE3("osp-thread-v0" ‖ community ID ‖ post ID)`. There's a helper for set commitments (change 1) and a size limit per kind.
- **2.3 Community store.** SQLite tables for records by community, scope and kind, and one checking path: signature, then the kind's own rules, then its prerequisites. A record whose prerequisites haven't arrived waits in a bounded pending table and is retried. Derived views are rebuilt from checked records only, and give the same result after a restart.
- **2.4 Sync, `osp/community/0`.** Cursors per peer, per community and per scope, over the supplier's own record sequence. Pages are bounded. Missing records are found by comparing IDs (have/want). Each scope has a check for who may read, write and relay it: discovery and content are open now, the rest closed until their stages. Signed deletes and moderation records are sent first.
- **2.5 Test-only communities.** The `community-fixtures` feature and an `osp community fixture` development command, with a CI check on the release build.

**Exit:** a record from Alice reaches Kim through Bob, out of order, duplicated and across a restart, and all three derive the same view. A release build refuses to make a community.

**Decided in the spec:** one payload type with inner kinds, or one per kind (leaning: one, so the community code is the only code that reads them); read, write and relay rights per kind; pending-table limits (leaning: start at sync.rs's 1,000 records and 20 minutes).

**Spec, 2026-11-30:** [ADR 0045](decisions/0045-community-records-and-sync.md), accepted with every leaning: one `Community` payload with inner kinds, rights per kind (discovery, content and certified governance open to read, the rest closed until their stages), pending limits of 1,000 a node, 200 a community and 20 minutes, one test clock per process, and sync on the media endpoint.

## Stage 3 — `@-` tags and emerging groups (Docs 21, 31; ADR 0046)

- **3.1 Tags.** A parser for `@-` tags, with the grammar fixed in the spec, and an index of post IDs kept up to date as posts arrive and are deleted, blocked, hidden or evicted. Posts that were only opened are never indexed.
- **3.2 Evidence.** Reshare edges per tag, a cap per pair per day, 14-day half-life weights, a count of distinct days, and a 30-day window. Each tag's graph is marked to recompute when its evidence changes.
- **3.2b Kept evidence** (ADR 0046 §3.2a, added 2026-12-01). A node keeps one record per counted act, whatever brought the reshare, with the signed reshare and original copied in when their ordinary copies leave. It's apart from ordinary found content, guarded by the existing delete, revocation and withdrawal protections, and shared out fairly under a per-identity cap and overall limits in acts and bytes. Built after the node requests (3.5a) and before the run.
- **3.3 Candidate groups.** Bounded seed expansion that lets one person be in several groups, compared against `cluster.rs`'s Louvain as a baseline. Candidates are kept with stable local handles and recomputed in the background the way `world.rs` regroups. A group is suggested only after three days of recurring interaction and three potential founders.
- **3.4 Measured run.** Real nodes on the simulated network: two groups sharing `@-gold`, one person in both, a burst of spam, one prolific author, strangers listed together in one directory, churn, and the directory path of kept evidence (ADR 0046's table). Discovery cost is measured at 5,000 people with `osp-crowd`. Report: `docs/testing/p12-discovery.md`.
- **3.5 App.** A node request for suggestions (3.5a, built before the run); Discover lists emerging groups labeled as local observations. Interested, Later and No are saved on the node.

**Exit:** the rows of Doc 21's table that don't need real communities. Matching and proposals come in stage 9.

**Decided in the spec:** the tag grammar. The leaning is NFC normalization and Unicode lowercase (this adds the small `unicode-normalization` crate), letters, digits and marks with single inner hyphens, at most 64 characters and 16 tags a post; Doc 31 left these limits open. Also the seed-expansion parameters, explored first and fixed before the measured run.

**Spec, 2026-12-01:** [ADR 0046](decisions/0046-community-tags-and-emerging-groups.md), accepted with every leaning: NFC and lowercase keys with `icu_normalizer` and `icu_properties`, already in the tree, so no new crate; acts dated by the reshare's signed date; the starting seed-expansion numbers, fixed before the measured run; Later for 7 days and No until taken back; a pass every 10 minutes of at most 2 seconds.

## Stage 4 — subscriptions and community hosting (Docs 23, 34; ADR 0047)

- **4.1 Subscriptions.** Explicit and revocable, with pause and unsubscribe; subscribing twice does nothing new. Includes the community's descriptor check (a test-only proof until stage 9) and the signed participation declaration (decision 35).
- **4.2 Community partners.** First contacts come from the descriptor and known participants. After that, partners come first, per community ID, reusing ADR 0023's tables with the community as the swarm, with places kept for newcomers. Peer tables are bounded.
- **4.3 Community holds.** A community hold kind on ADR 0026's holds. A file is served only under a hold that allows it, and deleting one hold leaves the others in place.
- **4.4 Distribution and turnover** (as amended 2026-12-10 and by ADR 0047's later amendments; built first as scarcity first, which moved out of stage 4). [Doc 43](43-p12-community-distribution-as-built.md) describes it as built.
  - **The author's node always keeps her own files.**
  - **New posts spread to every subscriber** as their records arrive. A node that comes to hold a new post's file tells a few of its peers, once. A node that heard of no holder asks a peer it just pulled. Authors with new posts take turns, so one author can't crowd out the rest.
  - **Sources.** A node asks the holders it knows of first and the author's node last. It finds her node from her profile, which peers pass on with her posts. Asking for a file is the download itself, from a viewing endpoint.
  - **Asks that fail.** A source that keeps saying no for a file is asked less often, a file nobody sends waits longer each time, and files turned down wait behind the rest. So an author who posts and pulls the cable can't make the nodes thrash. A busy node is only busy.
  - **A new subscriber** asks its peers once which older files they hold, in bounded steps, and fills its free room with those few peers hold (unknown isn't scarce). Then it stops. Nobody surveys the whole catalogue on a timer.
  - **Room.** Records come before copies. When room is needed, a node lets go first of what was used least lately, as the wanted file's checked bytes arrive. Files its owner opened keep their place, up to half the room for media. Real disk pressure, the owner's limits, author deletes and unsubscribing let copies go as before.
  - **Superseded since 2026-12-10.** *The poster's upload limited per file:* real nodes have no per-file limit since 2026-12-13, and the setting stays for tests. *A busy author's node naming holders,* from subscribers' hosting notifications, as the way holders are found: holders announce to each other since 2026-12-13. The notifications are still on, and whether they stay is decided when 4.6 closes.
- **4.5 One budget.** One community storage budget, shared out automatically, with optional limits per community. It runs on the node's existing scheduler and limits; no community gets its own workers.
- **4.6 Measured run.** 20 to 1,000 subscribers, 20 communities on one node, new posts spreading by demand, storage turning over, and the author and founders temporarily offline. Also a newcomer's first fill in a large catalogue, a file held only outside Kim's peers while its author is offline, how well the bounded introductions connect the community, failed asks against the old survey's questions, and transfers split into viewing demand, automatic prefetch and distribution, with what keeps each copy. Report: `docs/testing/p12-hosting.md`, which keeps the results of the scarcity design tried first. Amended 2026-12-16: the last run at 1,000 subscribers is on the architecture as built, with every node's upload capped. Acceptance follows its results. Parts 2, 4, 6 and 9 are judged by the node tests where those show a mark; the full multi-community catch-up world, the 60-post burst and the 20,000-file catalogue are deferred, each mark kept as not shown ([the dispositions](testing/p12-hosting.md#the-maintainers-dispositions-2026-12-16)). **Accepted by the maintainer on 2026-12-18,** with six named exceptions and a list of what is still owed; every missed, deferred and inconclusive mark stays as written ([the acceptance](testing/p12-hosting.md#stage-46-accepted-2026-12-18)).
- **4.7 App.** The subscribe sheet says plainly what the node will contribute. The community budget sits under You → Home node. Requirements against what's built: [Doc 44](44-p12-4-7-app-requirements.md), accepted 2026-12-16. Built after 4.6's acceptance and the cleanup that follows it, against the interfaces that remain. **Accepted for the prototype by the maintainer on 2026-12-23,** with the device checks still to make and the conditions that wait for later stages listed in [the acceptance](44-p12-4-7-app-requirements.md#stage-47-accepted-for-the-prototype-2026-12-23).

**Exit:** the rows of Doc 23's table that don't need standing, governance or preservation (amended 2026-12-10: authors and founders leaving, and keeping old content, move to stage 9b).

**Decided in the spec:** the default budget (leaning: derived from the node profile's storage limit); the starting number of copies to aim for, explored first; partner places (leaning: ADR 0023's tested one in three). Amended 2026-12-10: the per-file upload limit and what "lately" means for demand, set by 4.6's runs. **As it came out (2026-12-16):** the budget is 10 GiB unless the owner sets it. Stage 4 aims for no number of copies. One of a round's three places goes to a partner. There's no per-file upload limit. A post's files are new for 7 days, and a copy counts as used when it's sent whole to another node or its owner opens it.

## Stage 5 — standing and sponsorship (Docs 24, 35; ADR 0048)

- **5.1 Community work.** First-hand, checked work recorded per community and by direction: missing records, media, restoring something unavailable. Only work that was requested, needed and verified counts; nothing for volume or uptime.
- **5.2 Membership vouchers.** The issuer is a recognized member and saw work on at least three days in 30. One counted voucher per issuer, subject and community. Valid 30 days, renewed around day 20, with a reference to proof that the issuer qualified at the time of issuing.
- **5.3 Derived standing.** Visitor, Subscriber, Reader, Writer, Moderator and Founder, with inherited roles counted once. Lapse, withdrawal and suspension are told apart. The result is the same whatever order the records arrived in, and it's updated incrementally.
- **5.4 Writer.** Recognized by one moderator, with nominations and suggested candidates. Writer status comes back automatically after a lapse (decision 28).
- **5.5 Sponsorship.** A record tied to one exact post, author and community.
- **5.6 Measured run.** New identities vouching for each other in a circle, a quiet text-only community, issuers coming and going, and 120 accelerated days of renewal. Report: `docs/testing/p12-standing.md`. **Accepted for the prototype by the maintainer on 2026-12-22.** Its outstanding findings are recorded, and every inconclusive result, historical exception and case deliberately not run stays as written ([the acceptance](testing/p12-standing.md#stage-56-accepted-for-the-prototype-2026-12-22)). One finding is an ordinary defect of peer discovery: [a node held to an isolated contact](43-p12-community-distribution-as-built.md#a-node-held-to-an-isolated-contact-a-peer-discovery-defect-2026-12-22).
- **5.7 App.** Membership status in plain words, with no score or progress bar. Writer nominations appear in Activity. Built on 2026-12-24, [checked on two phones](testing/p12-5-7-device-checklist.md#results) by 2026-12-28, [corrected](45-p12-5-7-membership-interface.md#corrected-after-the-device-check-2027-01-01) where that showed a fault, and merged on the maintainer's word of 2027-01-01: [Doc 45](45-p12-5-7-membership-interface.md), with [how stage 5's exit stands](45-p12-5-7-membership-interface.md#stage-5s-exit).

**Exit:** the rows of Doc 24's table that don't need elections.

**Decided in the spec:** what counts as one qualifying day of work; how a founding participant's evidence becomes ordinary vouchers at activation (leaning: it converts on the day the community activates, with the normal 30-day expiry, so nobody is grandfathered).

## Stage 6 — threads and nested replies (Docs 25, 36; ADR 0049)

- **6.1 Placements.** The author signs the placement. It's eligible through Writer status or a sponsorship, checked against the community's state at publication. Two established members sign receipts automatically (decision 33). **To resolve first** (the maintainer, 2026-12-25), corrected on 2026-12-26: [a first post could wait a day](43-p12-community-distribution-as-built.md#a-first-post-could-wait-a-day-where-nothing-was-published-yet-2026-12-25-corrected-2026-12-26) in a community where nothing was published yet, and a receipt has to come within 24 hours. What is left of it, more than 8 subscribers through one node in a day, is described there. **Built** (2026-12-26, #633), reviewed twice and accepted for the prototype the same day: [what it does, where it departs from the record, when a placement is signed, and what the review corrected](decisions/0049-community-threads-and-replies.md#61-placements-and-receipts-2026-12-26). Placements stay out of the app until 6.3 builds their deletion.
- **6.2 Replies.** A community reply record names community, thread, parent, author and text, within its limits. Parent and child links are indexed; replies waiting for a missing parent are bounded; cycles and links across threads are refused; deleted parents leave placeholders. **Built** (2026-12-27, #634), reviewed, and accepted for the prototype the same day: [what it does, the two decisions the review accepted, what its tests and the review corrected, and what it leaves](decisions/0049-community-threads-and-replies.md#62-replies-2026-12-27). Replies stay out of the app until 6.3 and 6.6.
- **6.3 Deletion and state.** A root delete applies across all placements, and a reply's author can delete their own reply. Authors can withdraw and reinstate a placement. Threads can be closed and reopened, by inherited moderator authority for now; stage 10 adds the full rules. **Built** (2026-12-27, #635), reviewed, and accepted for the prototype the same day: [what it does, how nodes agree whatever order the records come in, what a late node keeps of a deletion it has checked, the four decisions the maintainer accepted, what the review corrected, and what it leaves](decisions/0049-community-threads-and-replies.md#63-deletion-withdrawal-and-closing-2026-12-27).
- **6.4 Sync and reading.** Discussion priorities, recent threads first when joining, older history on demand. Visitors read through the private viewing endpoint, without showing their identity. **Built** (2026-12-27, #636), reviewed, accepted for the prototype and closed the same day, with every implementation choice in its corrections accepted: [what it does, what a visitor's node checks and doesn't (decided: no second store for checking membership), the two findings the review corrected, where it departs from the record, and what it leaves](decisions/0049-community-threads-and-replies.md#64-reading-2026-12-27).
- **6.5 Measured run.** Thousands of replies, deep and wide hostile trees, the author and all moderators offline, deletes that arrive late. Report: `docs/testing/p12-threads.md`, [what was to be shown for each of ADR 0049's eight aims, and how](testing/p12-threads.md), accepted by the maintainer on 2026-12-27. **Run in full** on 2027-01-01 and 02, after an exploratory round and three starts that each stopped for something since corrected: [the results](testing/p12-threads.md#the-round-on-build-ed0217c-all-eleven-worlds-2027-01-01-and-02). Every integrity mark was met in all eleven worlds. Delivery marks were missed in eight of them, nearly all for [one reason](testing/p12-threads.md#each-miss-and-its-cause): what somebody writes leaves her node only through nodes that list it. At 250 subscribers 79 of 251 nodes couldn't be heard by everyone at the end. **Accepted** by the maintainer on 2027-01-02, with those misses as recorded and without a control at 250. One measurement isn't run, a node on a single-board computer: it's in the backlog with the other questions of cost and speed.
- **6.6 App.** The Joined view (New waits for stage 9); the community page (Discussions, About, Rules). The composer gains community destinations with an outcome for each. Sponsorship requests and their review. Nested threads that collapse and expand, and links that land on the right reply. A visitor is told, where he reads, what his node checked and what it didn't ([carried from 6.4](decisions/0049-community-threads-and-replies.md#66-the-app)). Its requirements: [Doc 46](46-p12-6-6-app-requirements.md), accepted on 2027-01-01. **Authorized** the same day (the maintainer), beside 6.5's formal round: reading, replying and posting first, then links and requests for a sponsor. **Built** (2027-01-01, #668 to #672): [what it does and where it reads the requirements](46-p12-6-6-app-requirements.md#as-built), and [the check on two phones](testing/p12-6-6-device-checklist.md). Replies and sponsors in Activity, *Follow* and *Suggest as a Writer* [came with 5.7](46-p12-6-6-app-requirements.md#what-came-with-stage-57-2027-01-01), the same day (#675), and with them 6.6 is finished.

**Closed by the maintainer on 2027-01-02.**

**Exit:** Doc 25's table. [How it stands](46-p12-6-6-app-requirements.md#stage-6s-exit), and [the stage's closing review](46-p12-6-6-app-requirements.md#stage-6s-closing-review).

**Decided in the spec:** community replies are text only to start (leaning: 4,000 bytes, as in ADR 0028); oldest-first sibling order by default; the receipt rules.

**Carried forward from stage 6's foundations** (the maintainer, 2026-12-25): [discovery isn't read from a node built before discussion](43-p12-community-distribution-as-built.md#discovery-isnt-read-from-a-node-built-before-discussion-2026-12-25-to-resolve-before-the-discovery-scope-gains-records). It harms nothing while the discovery scope is empty, and must be resolved before any stage puts a kind of record there. And for 6.2's tombstones: [a delete a node passed by, whose record it later takes from a peer that hasn't heard of the delete](decisions/0049-community-threads-and-replies.md#for-change-10-a-delete-passed-by-and-its-record-from-another-peer). A list's unsigned entry alone must never keep legitimate content out.

**[ADR 0049](decisions/0049-community-threads-and-replies.md), accepted 2026-12-16,** is that spec. It puts foundations (6.0a to 6.0i) ahead of 6.1, amends decision 35 (a new subscriber replies with emoji at once, and with text once one member's node has vouched for theirs), and hands one thing on to stage 12.2.

## Consolidation after stage 6 (decided 2026-12-27)

**Decided by the maintainer, 2026-12-27:** another consolidation round comes after 6.6 and before stage 7. It covers four things, the fourth added on 2026-12-30:

- **Production code cleanup.**
- **Test binary consolidation.**
- **CI performance.** The target is normal CI under 15 minutes, with 10 minutes as a stretch goal.
- **AI maintainability.** The project's code is written and kept up by AI agents, each starting with no memory of the last one's work. How easily such an agent finds what a change touches, makes it safely and sees that it holds is an aim of its own, beside the other three.

**Behavioural coverage is preserved.** Tests are moved and merged, and what they share is built once. No test is dropped or cut down to save time.

**Where it starts from,** read on 2026-12-27 (main at fc7cc56):

- **Normal CI,** the checks every pull request runs, takes about 25 minutes. The longest are the Rust tests, in 4 parts of 16 to 21 minutes each, and the standing worlds, in 3 parts of 15 to 25 minutes. Lint and the release build's check take under 2 minutes each.
- **The workspace builds 171 test programs,** 133 of them in `osp-node` and 21 in `osp-sim`. Each of `osp-node`'s integration tests is a program of its own, linked against the whole node.

**Recorded for the round (the maintainer, 2026-12-29):** a commit that changes only documentation, pushed to a pull request that also carries code, repeats the full CI workload. CI decides what to run from the whole pull request against main, not from the last push. A one-paragraph correction to the exploratory report (#647) ran every Rust test part and every standing world again, about 40 minutes of runners. A pull request of documentation alone skips them. Until the round takes it up, such a correction waits for the next push its pull request needs anyway. **Also recorded (2026-12-29):** the hostile small world now runs its world once more with little room, two test days, which adds about a minute and a half to that test program ([the plan's reduced-room check](testing/p12-threads.md#world-c-with-less-room)).

**Not decided here:** what is cleaned up, how the tests are grouped, how CI is split, and what AI maintainability comes to in practice and how it's measured. Those go into a plan, which several agents work out together (Claude Code's Ultracode; the maintainer, 2026-12-30). The maintainer reviews it before any of it is built, as [the consolidation after stage 4.6](43-p12-community-distribution-as-built.md#consolidation-decisions) did. Nothing of the round is started, and it doesn't change stage 6.5 or 6.6.

## Stage 7 — governance history and certification (Docs 32, 33; ADR 0050)

Needs trial 1b's go.

- **7.1 Revisions.** Proposal records and named approvals: each approver signs the proposal's ID. Each revision links back to the previous one, all the way to the founding record. A derived view gives the current rules, rosters and seats. Compatible changes can go into one revision. There's no last-writer-wins.
- **7.2 Consensus.** One instance per community and revision height, run only when there's a change to make, with a fixed roster at each height. Votes travel directly between the roster members' nodes, on a request protocol of their own, and never enter community sync. Certified revisions and their certificates travel by community sync. Voting state survives a restart. Timeouts run on the test clock. (Corrected 2026-12-22 to agree with [ADR 0050](decisions/0050-governance-revisions-and-certification.md#72-consensus), accepted 2026-12-04, which is this stage's spec: a pull every 3 minutes is too slow for votes. This plan, written 2026-11-29, had said votes travel over community sync and direct requests.)
  - **A prerequisite, recorded 2026-12-22 (the maintainer):** a recognized member must be able to take part in governance without having published anything. [ADR 0050](decisions/0050-governance-revisions-and-certification.md) takes a roster member's endpoint from their profile, "fetched like any profile". Today a node passes on a person's profile only if that person has a live post in the community, and lets go of the profiles of people with none (`answer_profiles`, `is_community_author` and `prune_community_authors` in `crates/osp-node`). So a node that doesn't already hold the profile of a member who never posted has no way to get it, and can't send that member a vote. It is settled before consensus is built: either profiles are served for roster members too, or a roster entry carries the endpoint. **Still open for ordinary members** (the maintainer, 2026-12-24). For officeholders it's answered: holding a public office will be consent to have one's profile passed on in the community while it's held, said before it's accepted ([ADR 0047's amendment](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-24-holding-a-public-office-is-consent-to-have-ones-profile-passed-on-there)). Being a member or a Writer, nominating and vouching aren't, so that can't be the answer for the rest of the roster.
- **7.3 Rosters.** Roster changes are certified ahead of need, from membership evidence, and batched. A member leaves the roster when their membership expires or they withdraw. A node being unreachable doesn't count as leaving. Its measured run must also show that a roster anchor lets older voucher chains go, so a community's membership history stops growing without bound (added 2026-12-12, after [stage 4.6's voucher findings](testing/p12-hosting.md#membership-vouchers-storage-2026-12-12)).
- **7.4 First use.** Promoting a moderator: two-thirds of the founders approve, then the change is certified. Before the candidate accepts, they're told that the office includes having their profile passed on to the community's nodes for as long as they hold it (the maintainer, 2026-12-24). Nodes then pass it on, and a moderator who never posted has a name in what they do. It ends with the office.
- **7.5 Measured run.** Rosters of 3, 7, 20 and 100; a 60/40 split; crash and restart; churn. Report: `docs/testing/p12-certification.md`.

**Exit:** under the stated fault assumption, no two conflicting revisions are ever certified, and certification resumes after the split heals.

**Decided in the spec:** the library (from trial 1b), the smallest roster, timeouts, and which key signs consensus votes (leaning: the member's certified signing key on their own node).

## Stage 8 — elections (Docs 26, 37; ADR 0051)

The maintainer's design, corrected 2026-11-30 (Doc 26, "Correction"): anonymous ballots on a ballot ledger, then validation under members' own names on a second ledger. Ballots carry no membership proof, so this stage doesn't depend on trial 1a.

- **8.1 Election definitions.** A certified record fixing the electorate (the member list at a snapshot), choices, deadlines, thresholds and policy. Elections the protocol requires get a deterministic ID, so the same trigger can't start two.
- **8.2 Ballots.** A confidential ID the voter's node makes, and a choice, sent through the private viewing endpoint (change 4). The node keeps the ID to itself. Receipts and deduplication of identical copies.
- **8.3 The ballot ledger.** A reconciliation period, then a ledger commitment over the ballots sorted by ID, certified. More ballots than eligible voters makes the election invalid.
- **8.4 The validation ledger.** Each voter's node checks its own entry on the certified ballot ledger and, with the member's consent, signs "ballot ledger #… shows my vote correctly" under their OSP identity. One counted validation per member; it names the ledger, never the entry. These are collected and certified as a second ledger. A member whose vote is missing or wrong doesn't validate and can raise a dispute.
- **8.5 The result.** The dynamic-validation arithmetic is a pure function with exhaustive boundary tests: unvalidated entries count against the winner; if the validations prove less than the decision's threshold but still a simple majority, the result falls back to a simple-majority win. Then the result certificate: certified, rejected, inconclusive or invalid.
- **8.6 Founder election and vacancy replacement,** started by the protocol when needed. A candidate is told the same as in 7.4 before accepting.
- **8.7 Measured run.** Electorates of 5, 100 and 1,000. Fraud: stuffed ballots, altered entries, false validations, more ballots than voters. A 60/40 split. Report: `docs/testing/p12-elections.md`.
- **8.8 App.** The ballot screen; checking your own ballot, with consent to automatic validation; results after closing and never a live tally; the Governance section.

**Exit:** the core rows of Doc 26's table.

**Decided in the spec:** default voting, reconciliation and validation periods for each kind of election; turnout and abstention rules for each kind of decision, brought with simulation results rather than invented; how ballots work when there are several candidates; how a ballot ID carrying two different choices is counted (leaning: as one unvalidatable entry, counted against the winner).

## Stage 9 — founding (Docs 21 E, 22; ADR 0052)

- **9.1 Descriptors and matching.** Public community descriptors, built from founding records and current rules, replace the test-only ones. Suggestions match against them before suggesting a new community (Doc 21 D).
  - **A community's doors** (decided 2026-12-16, [ADR 0047](decisions/0047-community-subscriptions-and-hosting.md#decided-a-popular-door-goes-to-stage-9)). A descriptor names several current contact endpoints of the administrators' nodes. Those nodes may take more introductions than an ordinary subscriber's 8 a day, configurably, with resources to match. They pass newcomers on with no authority over subscriptions, standing or membership.
- **9.2 Tentative proposals.** Consent first, with outreach only through existing relationships. Proposals are versioned, expire and are deduplicated.
- **9.3 Founding electorate.** Qualification from evidence that predates the community: OSP vouches, first-hand partner work, and at least three days of tag participation in 30. The electorate snapshot is agreed, and the founding electorate is also the first certification roster.
- **9.4 Founding election and activation.** Founder candidates, told the same as in 7.4 before they accept, an odd roster, approval of the agreement, then activation as one atomic step. That creates the initial membership, rosters and rules template v1, whose text is kept in the repository and committed by hash.
- **9.5 Integrated run, no test-only communities.** Discovery → proposal → founding → subscription → standing → thread → election. Report: `docs/testing/p12-founding.md`. From here on, integrated tests use real founding only.
- **9.6 App.** Emerging group → volunteer → consent → founding ballot → established. The Front Page's New view comes here, from stage 6.6.

**Exit:** Doc 22's table, and a community founded with real mechanisms on simulated nodes and lab nodes A, B and C.

**Decided in the spec:** the outreach channel for proposals, the exact founding qualification evidence, and the wording of rules template v1 (the maintainer writes it or approves a draft).

## Stage 9b — community preservation (added 2026-12-10; a new ADR)

Keeping a community's content after its authors have gone, moved out of stage 4 ([ADR 0047's amendment](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-10-ordinary-distribution-now-preservation-later)). It needs real administrators, so it follows founding. It needs posts with media and their receipts, so it follows stage 6.

- **9b.1 Departures.** A departing author tells the administrators whether she is leaving or deleting. A signed delete is honoured; leaving starts preservation of what stays published.
- **9b.2 Preservation storage.** A volunteer's own limit for files it agreed to keep, apart from the community budget, never turned over by demand. Administrators' nodes keep some.
- **9b.3 Hosting requests and commitments.** Administrators find files needing keepers and ask volunteers. A volunteer downloads, checks and confirms each file, and keeps it until it's released. Which files are kept, and by which nodes, is a published community record every subscriber syncs, so finding a keeper asks no administrator. Its rules: a keeper's consent, authenticated commitments, expiry, withdrawal, endpoint changes, conflicting records and deletes. Accepting earns no standing (ADR 0048 unchanged), and administrators can't make members by assigning work.
- **9b.4 Checking keepers.** Stage 4's copy counting, piece checks and checked releases (ADR 0047 §4.4 as first built, and the scarcity variants of [ADR 0051](decisions/0051-scarcity-investigate-copy-release.md), numbered before the elections' ADR), used by administrators and volunteers for committed files only. Amended 2026-12-16, recording the maintainer's decision of 2026-12-10: stage 9b isn't committed to reusing that code. Its spec decides how keepers are checked, on its own merits.
- **9b.5 Authors who vanish.** How a disappearance is noticed, what's recovered, and how much protection files get before anyone leaves.
- **9b.6 Succession.** What the administrators know is kept by all of them; a vacancy waits for stage 8's replacement election while commitments go on.
- **9b.7 Measured run.** An author leaving with notice and without it; every administrator offline (ordinary distribution unaffected); an administrator leaving; too few volunteers; volunteers that drop what they agreed to keep; an administrator steering commitments to its own nodes. Report: `docs/testing/p12-preservation.md`.
- **9b.8 App.** Offering preservation storage, and what it's used for, in plain words.
- **9b.9 Saving a file on purpose** (assigned here by the maintainer, 2027-01-02). Kim keeps a community's photo or video on her own node, for herself. It stays until she lets it go or its author deletes it, and the bound on opened files doesn't touch it. [ADR 0047](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-12-a-bound-on-the-files-the-owner-opened) had left it to stage 6, whose requirements never took it up. It isn't what a volunteer agrees to keep for the community (9b.2).

**Exit:** Doc 23's rows on authors and founders leaving, false hosts and stale availability, and many nodes letting copies go at once, for committed files.

**Decided in the spec:** the protection against an author vanishing, the preservation storage default, how keepers are chosen, how many keepers a file needs, what room a file saved on purpose takes and what it ranks above, and the keepers list's rules (consent to publication, withdrawals and endpoint changes, stale and conflicting entries, deletes overriding preservation).

## Stage 10 — moderation and appeals (Docs 27, 38; ADR 0053)

Needs trial 1a's go (given 2026-11-30, through OSP's own wrapper).

- **10.0 Membership proofs.** An `osp-semaphore` crate wrapping Semaphore V4 as trial 1a describes: pinned zkeys shipped with OSP and checked by hash, never fetched; errors instead of panics, with proof points checked before verifying. A node-held proving identity for each community, its commitment registered by a record signed with the member's OSP identity, and a certified group root for each membership snapshot. Stage 11's registers reuse it.
- **10.1 Formal actions.** Signed actions that name the rule and its version; collective approvals must match exactly; a derived view applies them in a fixed order of precedence.
- **10.2 Reports and hides.** Reports are private to moderators. An anonymous threshold proof from members hides a contribution for 24 hours; one moderator can hide for 72 hours; the combined cap counts from the first hide. Dismissal. Hides expire even when every moderator is offline.
- **10.3 Removal and restrictions.** Two moderators to remove permanently. Two moderators for restrictions up to 7 days; two-thirds of moderators for up to 30 days or to revoke Writer status. All scoped to the community, and all with expiry.
- **10.4 Appeals.** A deterministic panel; two of three decide. Escalation to impartial founders: two-thirds, at least two. A decision on appeal replaces the original action.
- **10.5 Moderator accountability.** Administrative removal by two-thirds of founders; the member confidence route comes in stage 11.
- **10.6 Measured run.** False and coordinated reports, all moderators offline, appeals in small communities where roles overlap. Report: `docs/testing/p12-moderation.md`.
- **10.7 App.** Reporting; the management queue in Activity; reasons and placeholders; appeal screens.

**Decided in the spec:** the report threshold formula (it should reproduce Doc 27's table); panel response windows.

## Stage 11 — confidence, rules and vacancies (Docs 26 F–H, 37 decisions 49–50; ADR 0054)

- **11.1 Confidence registers.** Anonymous registers for each founder, moderator and rule version, with withdrawal. Reaching the threshold, max(2, ⌈10% of members⌉), starts a retention election.
- **11.2 Rules.** Two-thirds of founders propose, two-thirds of moderators accept, then the revision is certified. Rule versions are kept, and each rule can be reviewed on its own.
- **11.3 Annual review and vacancies.** The yearly cycle; a vacancy starts a replacement election; authority is suspended while standing has lapsed.
- **11.4 Measured run and app.**

**Decided in the spec:** when the annual cycle starts (leaning: the founding anniversary); how register entries are refreshed when the snapshot changes.

## Stage 12 — lifecycle, core part (Docs 29, 40; ADR 0055)

- **12.1 Lifecycle indicators.** Active, quiet, limited governance and possibly dormant, as local observations with honest freshness.
- **12.2 History retention.** Essential history is kept first, inside the budget. A member who leaves can choose to keep it. Handed on from [ADR 0049](decisions/0049-community-threads-and-replies.md#stated-limits): before any public release, a node that let a delete's tombstone go for room must not take the deleted text back from a peer that's out of date. That holds for a deleted post as for a reply's text, and for a node that was paused for room, which forgets every tombstone (stage 6.3; the maintainer, 2026-12-27).
- **12.3 Forks and specialization.** Both are ordinary founding: tests, plus an optional lineage field. Related communities are found locally.
- **12.4 Limited governance, judged action by action.**

## Stage 13 — integrated acceptance (Docs 30, 41)

- **13.1 Behavioral populations.** Seeded populations in `osp-sim`, with years of accelerated time on the test clock.
- **13.2 Lifecycle run (decision 90).** It starts with no communities and uses only real mechanisms. Hostile shares of 5%, 20% and 33%; outages of 25% and 75%; a 60/40 split; real nodes at 20, 100 and 1,000 people, modeled at 10,000.
- **13.3 Lab and phones.** Nodes A, B and C, relay1, and the SBC once it's here, in endurance runs with the app closed. Journeys and accessibility on the Pixels and the iPhone.
- **13.4 Wrap-up.** Docs and ADRs match the code. The Front Page tab is turned on.
- **Carried from stage 4.6** (the maintainer, 2026-12-16): multi-community responsiveness and ordinary feed performance are requirements before the alpha. Part 2's marks "ordinary work isn't behind" and "response times", with 20 communities catching up at once, are met and measured here at the latest, unless an earlier stage's run shows them ([the dispositions](testing/p12-hosting.md#the-maintainers-dispositions-2026-12-16)).

**Exit:** P12's core is done, and P13 follows.

## After the core

Specified in Docs 27 and 29 and scheduled after the public release (change 6, accepted):

- Changing the number of founder seats, including shrinking through natural vacancies (decision 74).
- Recovery candidates from Writers, then Readers, when moderators are too few (decision 76).
- Planned dormancy with custodians and a certified checkpoint (decision 10).
- Reviving a dormant community from historical membership, and a successor under a new ID (decisions 79–80).
- Permanent exclusion by membership election, and its appeal (decisions 59–60).
- Membership as the final appeal when there are too few impartial founders (decision 57). Until it's built, such an appeal waits.

## Risks

- **Governance needs more than two-thirds of members' nodes reachable at the same time.** A member whose node is off counts against the quorum until their roster entry is removed, which can take up to their voucher's 30 days. Always-on home nodes make this workable, but stage 7 measures it. Doc 32's smaller certification committee is the fallback.
- **Election and certification work grows with the electorate.** Each node handles a few signed messages per member per event: consensus votes, ballots, validations. Doc 41 asks for this to be measured separately; stages 7 and 8 do.
- **A failed consensus trial stops stage 7** (and so 8 onward) until the maintainer picks an alternative. Trial 1a passed through OSP's own wrapper, which stage 10.0 builds. The stages before 7 don't depend on the trials.
- **Old content between stage 4 and stage 9b** (amended 2026-12-10). Once every subscriber's room has turned over, an old file may be on its author's node only, and goes if she leaves. Until stage 9 founds real communities this touches only test communities, and stage 9b comes before the public release.
- **Build weight and disk.** The cryptography crates are heavy to compile. Trials build outside the workspace, builds go one crate at a time, and disk space is checked first.
- **Lab size.** Three home nodes plus relay1. Most multi-node runs use simulated nodes. The SBC arrives in December, and arm64 timings until then are stand-ins.
