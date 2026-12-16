# P12.3 — Subscriptions, synchronization and hosting

**Status:** Scoped design agreed in maintainer discussion, 2026-11-29. Approved for building 2026-11-29, in the order of [Doc 42](42-p12-build-plan.md); not yet implemented. **Amended 2026-12-10** by [ADR 0047's amendment](decisions/0047-community-subscriptions-and-hosting.md#amendment-2026-12-10-ordinary-distribution-now-preservation-later): scarcity-based retention, staggered retirement and keeping content after its author leaves move to stage 9b's preservation, for files volunteers agreed to keep. In stage 4, ordinary subscribers let go of what was used least lately, and a newcomer's one-time first fill goes to the files fewest peers hold. Parent: [Doc 20 — P12 organic communities](20-p12-organic-communities-working-design.md). Predecessors: [P12.1](21-p12-1-discovery-and-organic-formation.md) and [P12.2](22-p12-2-community-identity-and-founding-agreement.md). Exact algorithms, wire records and measured gates remain to be specified. **Stage 4 as built (2026-12-16):** [Doc 43](43-p12-community-distribution-as-built.md).

**Technical review:** [Doc 34](34-p12-technical-subscriptions-sync-and-hosting.md) records agreed decisions 11–20. Extend existing OSP infrastructure; exact sync/authorization contracts, resource policies and measured gates remain open.

## Objective and dependencies

A voluntary community subscription authorizes a home node to synchronize and contribute within the owner's resource limits, independently of phone activity. Participants collectively retain and serve community content without a required community server or permanent dependence on the author, founders or moderators. Reuse the existing OSP network, signed objects, verified media transfers and privacy boundaries. Membership, authority, hosting commitments and actual availability are distinct.

Existing foundations:

- [ADR 0012](decisions/0012-sharing-prefetched-copies.md) and [Doc 13](13-hosting-roles-and-follower-swarm.md): consent-based follower prefetch/sharing, verified copies and distribution of author upload.
- [ADR 0023](decisions/0023-followers-keep-working-together.md), revised 2026-11-29: partners per swarm, checked work recorded separately by direction and day, first-hand private evidence, newcomer opportunities. The maintainer reports implementation pushed and local long-running testing underway. Do not assert that the test passed or that all ADR 0018 direct-link mechanisms exist. The prior model's failures and revised gates remain relevant. For community work, only the direction received and checked by a prospective voucher issuer supplies that issuer's evidence.
- [ADR 0026](decisions/0026-help-distribute.md): one stored file, independent retention/serving holds. The maintainer reports the storage-holds work committed and pushed on branch `adr-0026-holds`; integrate after review, merge and relevant tests. The full Help Distribute mechanism is not assumed complete. Community hosting is a distinct consent and authorization scope, not automatic public distribution or a new use of the machine identity.
- [ADR 0025](decisions/0025-shared-posts-are-found-and-hosted.md): verified hosting announcements, source checks, rechecks and rotating sources; viewing alone never starts sharing. [ADR 0024](decisions/0024-watching-found-posts-without-your-identity.md): private viewing/cache boundary. [ADR 0019](decisions/0019-taking-posts-and-media-down.md): signed author deletes and tombstones.
- [ADR 0011](decisions/0011-measuring-peers.md) and [ADR 0018](decisions/0018-earned-direct-connections.md): first-hand work, private records, existing earned transport permissions. No community role automatically grants a direct link or discloses an IP address.
- [ADR 0043](decisions/0043-the-media-plane-before-the-alpha.md) and [ADR 0044](decisions/0044-project-relays-for-the-alpha.md): reuse the existing media plane, carrier paths and relay fallbacks subject to existing owner privacy settings; no second transport.
- [sync.rs](../crates/osp-node/src/sync.rs), [config.rs](../crates/osp-node/src/config.rs) and [hosting.rs](../crates/osp-node/src/hosting.rs): bounded sync, retry/backoff, prefetch spread, source discovery, storage and serving limits. Inspect the merged implementation and available interfaces before extending them.

P12.2 supplies verified community identity and founding evidence (full secure activation depends on P12.6). P12.4 defines earned membership, sponsorship and voucher renewal; P12.5 thread placement/admission/replies; P12.6 elections; P12.7 moderation/appeals; P12.8 full UI; P12.9 leadership vacancies, dormancy and recovery; P12.10 integrated gates. Use fixtures for records not yet implemented and label deferred integration tests. Do not relax their verification or privacy requirements for production.

## P12.3A — Community subscriptions

A subscription is an explicit, revocable local commitment to an established community ID, not a tag, follow of a founder, or a public membership announcement. Visiting, opening media, discovering a community or viewing a proposal does not subscribe or authorize hosting.

When the owner subscribes, the node verifies the community's identity and relevant governance evidence, establishes reachable community peer relationships, synchronizes admitted thread metadata and replies, and prefetches/hosts eligible community media within its configured resource budget. The node continues while the phone is disconnected. Subscription authorizes that community's background contribution after clear disclosure of bandwidth, disk use and what participation/hosting reveals to peers; it does not authorize sharing a reading history, publishing attributed reshares, serving private cache, revealing private follows or changing transport consent. Existing general prefetch/hosting settings must not silently enroll a user in a community.

Recognized membership is earned through work under P12.4, not automatically granted by subscribing, receiving objects or allocating disk. Support founding members from P12.2 without requiring a duplicate subscription; record their applicable consent and inherited roles. Define local state transitions, durable settings, explicit pause/unsubscribe, repeat subscribe idempotence and handling of unverified, stale or unavailable founding proof. Public reading remains available separately.

**Gate:** explicit consent starts only the intended community's work; a disconnected phone has no effect on node participation; failed identity validation leaves no active subscription or authority; private viewing never triggers community hosting.

## P12.3B — Peer discovery and community relationships

Use existing authorized discovery and community descriptors/known participants to obtain initial reachable peers. Founders and moderators may supply initial information but do not remain mandatory intermediaries. As the subscriber exchanges records and serves/fetches verified copies, develop independent relationships and several usable sources. No full mesh or global peer list required. Source information is bounded, scoped and fresh; a referral is not evidence of work or permission to connect directly.

Adapt ADR 0023's swarm-scoped partner-first design to community IDs. Prefer previously successful partners, keep newcomer opportunities and alternate sources, rotate where appropriate, and avoid isolating small partner clusters or overloading the same machines. Begin from the ADR's tested parameters rather than imposing new fixed values without measurement. If a partner is busy, absent or lacks a copy, other eligible sources can supply it. Keep first-hand directional work and days on the verifying node; do not publish partner graphs, work receipts or per-transfer histories. Do not credit serving work the issuer did itself as work done for the issuer.

Peer admission, referral and endpoint disclosure must preserve existing transport and identity rules. Define scoped authentication, bounded peer tables, retry/expiry, stale endpoint handling, reachability and newcomer access without disclosing the complete private membership/administrative roster. No shared tag or directory listing alone confers membership or earned transport trust.

**Gate:** a subscriber can progress from limited initial contacts to independent partners; unfamiliar peers receive real work opportunities; unavailable founders or preferred partners are not sole bottlenecks; no cross-community partner queries or unauthorized identity/address disclosure.

## P12.3C — Role-based synchronization scopes

These are logical record permissions on the same OSP network, not separate networks or a mandatory hierarchy. Roles are cumulative per P12.2. Define permissions per record type, not just per transport connection.

| Scope | Participants | Typical data |
| --- | --- | --- |
| Administration | Founders | Administrative deliberations, rule proposals, escalated appeals |
| Moderation | Moderators and founders | Reports, flags, moderation actions and appeals |
| Membership | Readers and higher | Membership evidence, roles and applicable electoral verification records |
| Content | Subscribers and higher | Admitted threads, replies, updates and eligible hosting information |
| Discovery | Wider OSP network | Public descriptors and eligible discoverable content |

Provide narrowly scoped bootstrap and qualification exchanges for prospective members, without granting the membership scope wholesale. Finalized governance state and necessary proof must be available to those who need to independently verify identity, eligibility and decisions; do not conceal required proof solely in administration. Public/private electoral ledger visibility and ballot unlinkability remain P12.6 decisions. Private deliberations, reports and appeals remain restricted even when the same node serves wider scopes. [Doc 27](27-p12-7-moderation-discipline-and-appeals.md) specifies record-level moderation visibility: independently verifiable member-triggered hide proof, applicable enforcement/reversal evidence and affected participant access without publishing reporter identities or raw investigations. Exact proof and scope authorization remain technical gates.

Synchronize signed records incrementally from limited peers using bounded pages, versions/cursors, deduplication, authenticated requests, dependency verification and catch-up. Notifications can trigger work but are not trusted state. Define ordering, conflicts, revocations, replay bounds, stale authorization, and the difference between missing records and proven deletion. Do not accept a newer timestamp alone as authority. Reject or hold unverified records until prerequisites arrive; independent verification and eventual agreement on the same authorized evidence are goals, not claims of implemented consensus. Scope-specific write authority, read access and permission to relay are separate. Role changes and withdrawal must end unauthorized future access; records already legitimately received cannot be made unknown.

Apply per-peer/per-community limits plus node-wide bounds, fairly schedule catch-up and ordinary sync, use retry jitter and avoid redundant downloads from simultaneous peers. No requirement for all subscribers to synchronize directly with every other subscriber.

**Gate:** records converge when replicas receive the same authorized evidence; late, duplicate, out-of-order, forged, stale and conflicting records are handled without authority escalation; restricted records do not leak via wider peers, indexes, serving endpoints or membership bootstrap.

## P12.3D — Distributed hosting and replica retention

The author publishes an ordinary signed post; P12.5 supplies its authorized community placement and independently verified publishing eligibility (see [Doc 24](24-p12-4-layered-standing-and-sponsorship.md)). Moderator nodes prioritize maintaining thread records and mirroring eligible content, but their approval or mirroring is not a prerequisite for propagation. Members and subscribers fetch verified copies and become useful sources. Once available, any eligible participating node can serve within its scope; distribution is not a permanent author/moderator/member hierarchy. Author ownership, authorized admission and actual availability are distinct.

**Agreed storage responsibilities:**

| Role | Responsibility |
| --- | --- |
| Subscriber, Reader, Writer | Host a portion of community content within available resources |
| Moderator | Maintain community thread and moderation records, plus a portion of media |
| Founder | Maintain essential governance records and inherit moderator responsibilities |

Use distributed partial replication. Small communities may naturally retain nearly all content across participants; large communities need not require each participant to store all media. Do not tie eligibility to an expensive storage server. Essential records must be retained sufficiently for independent verification and recovery, with bounded policies for historical proof, moderation privacy and stale records. No promise that every file will always remain available. [Doc 29](29-p12-9-community-division-dormancy-and-recovery.md) prioritizes founding identity, certified governance history and necessary historical membership proof as support declines, within voluntary storage/resource limits; no mandatory archival service or continued hosting after withdrawal.

Reuse content-addressed storage, manifest/chunk verification, source selection, existing media transport and checks. A host offers only actually retained verified content within the authorized serving scope. A piece check is evidence of availability, not proof of an entire reliable copy. Use recent successful checks and download outcomes to estimate available replicas; do not let raw unverified claims decide retention. Source advertisements must be bounded, expire/recheck, and not expose private cache or machine-to-person links. No assumption that a local replica count is a global truth.

**Scarcity-based retention applies to community content only.** Prefer retaining content with fewer known available replicas, including older, less popular and newly admitted content; when storage is constrained preferentially release adequately replicated content. A node can fetch and hold a scarce copy if it has capacity. Do not change existing ordinary follow, reshare, own-post or private-cache policies. Define the scarcity estimator, treatment of unknown/stale availability, independent hosts, sampling bounds, tie breaking, desired redundancy, scheduling and resource cost before measured tests. Popularity and recency must not displace scarce media simply because it is old or unpopular.

**Replica retirement safeguard:** use randomized staggered retirement with a fresh availability check before voluntarily releasing community replicas wherever practical. Reevaluate scarcity after the delay; cancel discretionary retirement if the remaining availability is insufficient or uncertain under the defined policy. Bound coordination/check traffic and test simultaneous pressure, stale advertisements and dishonest sources. This mitigates correlated loss, not a guarantee of minimum copies. Hard disk limits, author deletion and the owner's right to stop hosting/unsubscribe take precedence; do not impose forced retention or blocking departure. Specify safe behavior under urgent space pressure separately.

**Gate:** scarce content is preferentially retained/repaired; widespread content does not crowd it out; author/founder outages leave available copies serviceable; retirement staggering reduces correlated losses; false or stale claims do not improperly displace real copies. Measure both data availability and actual source reachability.

## P12.3E — Resource allocation and storage

**Agreed:** one owner-defined overall community storage budget; automatic allocation by default across subscribed communities. Offer optional per-community limits or priorities as advanced settings. Do not require manual redistribution for every subscription, and do not impose an arbitrary community-count cap. Allocate according to replication needs and ensure one large or busy community cannot monopolize available community resources. Respect the overall budget and disk capacity, fair opportunities for small/low-demand communities, and separate role-specific essential-record responsibilities. Define what counts against the budget (media, metadata and proof), reservation accounting, shared holds, limit changes and behavior when no capacity remains; do not exceed hard limits to satisfy a role. Report inability to meet required maintenance rather than claiming healthy availability.

Use ADR 0026's multiple-hold approach: store the same verified media bytes once, independently track own-post, hosting-reshare, followed-prefetch, private-cache, and community-specific commitments. A video held by three communities and also reshared occupies physical storage once. Charge holds under defined logical quotas without double-counting physical bytes; a separate physical disk bound still applies. Removing one community hold never removes another valid hold or changes its serving permissions. Deletion/tombstone handling is authoritative for the affected post/placement, not an indiscriminate deletion of shared bytes still legitimately required by an unrelated post. An endpoint must not serve a blob merely because bytes are on disk; access follows valid holds, post references, scope and endpoint authorization. Preserve existing own-content protection and unrelated quota semantics.

Use existing node-wide upload, transfer concurrency, CPU and other limits. Coordinate with ordinary sync, serving and media work; avoid multiplying independent community queues until overall resources are exhausted. Scheduling should be automatic, fair and bounded under many subscriptions, retries or new posts. Specify budgets and measurement marks rather than hardcode illustrative allocations.

**Gate:** quotas/physical disk bounds hold; same bytes remain single-copy across holds; releasing a hold preserves other commitments; one busy community cannot starve others or ordinary OSP work; advanced overrides are respected and do not bypass global bounds.

## P12.3F — Unsubscribing, offline operation and recovery

| Situation | Behavior |
| --- | --- |
| Temporary outage | Keep existing commitments subject to ordinary limits; catch up from last verified state when reachable |
| Storage pressure | Prefer retiring sufficiently replicated community holds with the stagger/check safeguard |
| Extended inactivity | Standing fades or expires per P12.4, not because the phone is offline |
| Deliberate unsubscribe | Stop community-specific background sync/discovery and work, withdraw hosting and relinquish community roles/authority |

On explicit withdrawal, stop local community authority and new community hosting, notify relevant authorized peers of withdrawal through a bounded signed mechanism where reachable, and release the community-specific holds. Do not wait for a peer acknowledgement to honor an owner's decision. Remote replicas learn through withdrawal/expiry/catch-up; specify effective time, stale authorization and how withdrawal interacts with frozen election snapshots under P12.6. No retroactive rewriting of a valid past vote or finalized decision. Do not expose withdrawal as a global public announcement unless required and agreed. Other subscriptions, own posts, hosting commitments, ordinary relationships and OSP standing remain unaffected. Existing admitted posts are not automatically deleted; author deletes still take effect under ADR 0019.

Founders and moderators can leave without permission. An actual founder vacancy triggers automatic replacement election under Doc 26. [Doc 29](29-p12-9-community-division-dormancy-and-recovery.md) permits temporary vacancies in the odd authorized seat count (minimum three), limited governance when collective authority is insufficient, and recovery if ordinary replacement is inadequate. Do not manufacture authority; available content can still be served under valid permissions. Exact quorum, vacancy and recovery protocol remain open.

If a former participant returns voluntarily, retain and reuse legitimately earned local evidence that has not expired under the applicable work/standing rules. Do not reset all reputation merely because they left, extend expiry, or automatically reinstate previous membership or administrative role. Resubscribe, verify current state and requalify under P12.4; promotion and election requirements still apply. Distinguish ordinary downtime from deliberate withdrawal. Recovery is incremental and idempotent across restart, lost endpoints, long absences and missed records; respect changes, signed deletes, revocation and current scope permissions before acting.

**Gate:** phone/network outage and restart recover without duplicate work or forced withdrawal; explicit leave promptly ends local participation and only the intended holds; peer state catches up; unexpired evidence remains usable without automatic role restoration; invalid leadership roster triggers the recovery path without blocking content distribution unnecessarily.

## P12.3G — Simulation and validation

Extend existing swarm simulation and real-node lab rather than build an unrelated test environment. Include multiple communities, overlapping membership, multiple roles, uneven demand, realistic media, stale/hostile peers and offline nodes. Use current verified baselines and compare ordinary OSP performance before and after.

| Scenario | Required outcome |
| --- | --- |
| New subscriber joins; phone disconnects | Verified sync and useful hosting continue at home |
| Author or founders offline | Content with available authorized replicas remains reachable |
| Growth from 20 to 5,000 subscribers | Bounded sync/peer tables/traffic, not a full mesh |
| Node joins 20 communities | Automatic fair allocation within overall budget |
| Storage pressure; old unpopular and new scarce content | Scarcity priority over recency/popularity (amended 2026-12-10: for kept files in stage 9b; stage 4 turns over by recent use) |
| Multiple nodes retire copies simultaneously | Fresh checks and staggered retirement mitigate correlated loss; measure remaining availability |
| Same media under several communities and unrelated holds | One physical copy; independent quotas/serving commitments |
| Unsubscribe under normal and urgent pressure | Immediate local withdrawal, independent holds preserved, eventual peer update |
| Return before/after evidence expires | Only unexpired eligible evidence reusable; no automatic role restoration |
| Founder departure leaves invalid roster | Recovery trigger; actual P12.9 integration tested later |
| Unauthorized scope request or stale role | Restricted records and private evidence protected |
| Author delete or stale index | Signed deletion/tombstone protection; unrelated legitimate holds intact |
| False host, failed piece check or stale availability | No unverified claim controls retention; source rechecks and fallback work |
| Busy peers, partner concentration or small low-demand community | Newcomer work opportunities and bounded fairness |
| Restart and delayed/out-of-order records | Verified catch-up, no duplicate or unauthorized state |
| Ordinary OSP regression and privacy | Existing feeds, follows, cache, storage, carrier and media behavior preserved |

Before each measured run, establish scenario, seeds, topology, workload, baseline and numerical pass/fail marks. Measure author/founder upload as population grows, peer/source concentration, availability and replication distribution, loss/repair during churn/retirement, qualifying work opportunities, sync/recovery time, CPU, RAM, disk, network bytes and interactive/media responsiveness. Account for actual serving limits and privacy settings. Use fixtures for later admission, membership, governance and recovery dependencies and rerun against real implementations before declaring integration complete. Do not require independent external testers or claim unrun tests passed.

## Definition of done

A–G specified, implemented and tested: voluntary subscriptions, independent peer relationships, authorized incremental sync, verified distributed partial replication, scarcity-first community retention with staggered retirement, automatic budgeted allocation and independent holds, leave/rejoin and recovery. No global coordinator or mandatory project-operated community service. Reuse verified existing code and do not silently revise accepted privacy/transport ADRs. Document remaining dependencies (especially ADR 0023 validation, ADR 0026 holds integration, P12.4–P12.9 record-specific tests) and complete cross-step gates in P12.10. Next scoped design: P12.4 — layered standing and sponsorship.
