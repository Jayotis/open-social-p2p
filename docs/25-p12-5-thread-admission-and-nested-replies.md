# P12.5 — Thread admission and nested replies

**Status:** Scoped design agreed in maintainer discussion, 2026-11-29. Approved for building 2026-11-29, in the order of [Doc 42](42-p12-build-plan.md); not yet implemented. Parent: [Doc 20](20-p12-organic-communities-working-design.md). Dependencies: [P12.2 identity](22-p12-2-community-identity-and-founding-agreement.md), [P12.3 subscriptions/sync/hosting](23-p12-3-subscriptions-synchronization-and-hosting.md), [P12.4 standing/sponsorship](24-p12-4-layered-standing-and-sponsorship.md). P12.6 supplies electoral proof, P12.7 moderation and appeals, P12.8 the full app, P12.9 recovery and P12.10 integrated gates.

**Technical dependencies:** [Doc 34](34-p12-technical-subscriptions-sync-and-hosting.md) records community-scoped multi-author synchronization and authorization; [Doc 35](35-p12-technical-standing-and-sponsorship.md) records earned standing and exact-post sponsorship. Historical publication eligibility remains a protocol gate.

**Technical review:** [Doc 36](36-p12-technical-thread-admission-and-replies.md) records decisions 31–40, including deterministic one-thread-per-post/community identity, publication receipt candidate, signed subscriber declarations and reversible placement withdrawal preserving independent replies. Exact proof and moderation rules remain open.

## Objective and boundaries

Allow communities to operate independent, distributed discussions around author-owned posts. No per-thread collective moderator preapproval, mandatory moderator mirroring before publication, designated thread server or dependency on the root author's ongoing availability. Eligible threads and replies propagate through participating nodes. Moderation is reactive, scoped to the community and separate from authorship and earned reputation.

Reuse signed content and media verification from [types.rs](../crates/osp-proto/src/types.rs), signed deletes/tombstones from [ADR 0019](decisions/0019-taking-posts-and-media-down.md), private viewing from [ADR 0024](decisions/0024-watching-found-posts-without-your-identity.md), and bounded signed-record sync/media hosting from P12.3. [ADR 0028](decisions/0028-replies-let-in-by-the-creator.md) ordinary replies are signed Notes, text only, at most 4,000 bytes, root-only, creator-controlled and kept apart from the normal outbox/feed/search. Community replies require a distinct context and distribution path; do not silently make ordinary replies publicly replicable, alter their creator policies, or treat ordinary replies as community contributions. Existing Note.in_reply_to alone cannot identify a community placement or nested thread. Exact wire encoding and backward compatibility need design.

## P12.5A — Thread identity and community placement

An original OSP post remains author-owned. An author-authorized community placement references that existing signed post; each placement establishes an independent discussion within its permanent community ID. The same post/media can be placed in several communities without copying media bytes or requiring the author to republish it. Use separate P12.3 storage holds for each legitimate commitment. Each placement has its own thread identity, replies, moderation state and eligibility evidence. A community-interest tag alone does not establish placement, since communities can share tags and names.

The author must have valid publishing authorization separately in every community. Previously published ordinary posts can be explicitly placed later; formation or use of a tag never automatically enrolls old posts. A reply in Community A belongs to that placement and must not appear as a reply in Community B or in the original ordinary thread merely because the root post is the same. Removing one placement does not remove another or the original post. Leaving a community does not invalidate historical contributions. A signed original-post deletion removes the root content from all known placements but not independently owned replies (P12.5F).

Define stable canonical thread/placement identity, idempotency, duplicate placement handling, author authorization, cross-posting and visibility; no shared signing key. Do not infer authority to place another person's post from permission to reshare it.

**Gate:** independently verify placement and original author; one signed post can have multiple independent discussions and media holds; repeated delivery does not duplicate a thread; same-tag communities stay distinct.

## P12.5B — Publishing eligibility and sponsorship verification

| Role at publication | Starter permission |
| --- | --- |
| Visitor | None |
| Subscriber or Reader | Specific Writer sponsorship or moderator authorization |
| Writer | Own earned publishing privileges |
| Moderator or Founder | Inherited Writer privileges |

Working signed placement fields: community ID, original signed post ID, author identity, publication date, applicable sponsorship/authorization reference and author signature. Bind sponsorship to the particular author, post and community; define commitment ordering so author and sponsor signatures are not circular. A sponsor delegates only the specific contribution, does not become its author, and is accountable under P12.4/P12.7. No reuse in another community or for another contribution; specify duplicate delivery, expiry, edits and revocation before publication. Verify signature/key validity, exact placement, author/sponsor standing, applicable restrictions and authorization against the relevant historical community state. Eligible records propagate without collecting moderator signatures or waiting for their nodes to host them.

**Agreed:** eligibility is assessed at publication, not continuously throughout a thread's lifetime. Subsequent ordinary standing loss, withdrawal or outages of author/sponsor do not invalidate previously valid contributions. Integrity failures (forgery, compromised keys, invalid-at-publication evidence), author deletion and later moderation remain distinct. A claimed timestamp alone must not let a suspended participant backdate new contributions. Define verifiable publication-time evidence, acceptable time/reference bounds, late delivery, historical policy/role proofs, conflicts and bounded fetching of missing evidence. Incomplete proof means awaiting verification, not an automatic accusation or authorization. Historical eligibility is a technical gate, not a solved protocol.

**Gate:** eligible Writers and sponsored newcomers publish without moderator quorum; unauthorized, wrong-scope, forged or replayed contributions fail; valid historical threads remain when standing changes; backdated unauthorized placements cannot be accepted merely on their own timestamp.

## P12.5C — Reply eligibility and distributed discussion space

| Role | Reply | Start thread |
| --- | --- | --- |
| Visitor | No; public private viewing only | No |
| Subscriber | Yes | Sponsorship or moderator authorization |
| Reader | Yes | Sponsorship or moderator authorization |
| Writer and above | Yes | Own or inherited privileges |

Subscribers can build social relationships through replies while earning technical standing. Apply reasonable bounded rate/size/queue limits and applicable disciplinary restrictions; do not introduce per-reply sponsorship or collective approval. Define proof of an active subscription suitable for independently verifying reply eligibility without a public global subscription list; a cheap new identity is not evidence of earned membership. Test spam and flood risk at the subscriber boundary. P12.5B historical eligibility principles apply to replies. Ordinary ADR 0028 reply policies remain unchanged.

The community, not the starter, governs its discussion. The starter cannot remove another author's contribution just for disagreeing. Personal block/mute remains a local filter; community moderation requires authorized actions. Each author retains their own signed contribution. Replies may continue when the root author's node is offline.

**Agreed architectural direction, explicitly requiring deeper technical design:** the discussion space is a collection of independently signed records operated and replicated by subscribers and members, with moderators prioritizing discussion maintenance and founders inheriting those responsibilities. No central thread server, no mandatory moderator hop for publication. A replier stores its signed reply and sends it to reachable eligible peers, which can verify and make it available to others. Offline nodes catch up later. Prioritize retaining complete thread/reply records over associated media where resources permit; text is generally cheaper than media, but history is not unbounded. Do not assume every node has a full discussion or promise permanent availability without actual retained reachable replicas. Visitors read public discussions through private-viewing-compatible endpoints without presenting their public identity or initiating a subscription; existing infrastructure can observe transport metadata as described in ADR 0024. Never expose personal reading history or private cache through participation.

Before implementation, specify replication topology, responsibility and failover, discovery and reachability of discussion replicas, scope authentication, bounded record reconciliation, historical completeness and repair, resource limits and private viewing. No specific gossip/consensus/storage algorithm or availability guarantee is adopted here. Revisit during detailed technical planning after P12 design is complete.

**Gate:** a subscriber can reply without Writer status; eligible discussions continue with author or moderators offline provided replicas and evidence are reachable; personal blocks do not remove community records; ordinary replies and private viewing remain isolated.

## P12.5D — Nested replies and thread structure

Use a nested conversation rather than only a flat chronological list. Every signed community reply identifies the permanent community ID, thread/placement ID, immediate parent contribution, author, content and publication date. The thread identifies its root. Each reply has independent identity, authorship and moderation. A reply to a reply is valid in this community context, unlike ordinary ADR 0028 replies. Verify parent and root belong to the same thread/community; reject cycles, inconsistent references and malformed/unauthorized content. Define canonical ordering of siblings and deterministic rendering given the same verified records; exact display ranking not selected.

Replies can arrive before parents. Hold bounded unresolved references and fetch missing parents or valid tombstones; distinguish missing/unavailable evidence from a deleted parent, never invent content. When a parent reply is deleted, remove its content/media as applicable and retain a minimal structural placeholder, such as "[Deleted]", so independently owned descendants remain. A hidden or removed parent requires a scoped representation consistent with moderation policy; do not disclose hidden content via a placeholder.

No arbitrary conversational nesting limit agreed. Bound traversal, indexing, recursion/stack, pagination, orphan work and requests; limit visual indentation and allow deeper branches to open separately. Set practical text/attachment/object limits before implementation; reuse ordinary Note text limits where appropriate, but attachment support for community replies has not been decided. Do not accidentally enable ordinary reply attachments or nested replies.

**Gate:** out-of-order delivery and restart reconstruct the same verified structure; parent deletion preserves descendants; cross-thread references/cycles rejected; deep or wide hostile trees remain bounded; ordinary reply behavior unchanged.

## P12.5E — Incremental synchronization and historical distribution

A node signs and persists its own contribution, sends it to available community peers, and receiving nodes check signatures, publication eligibility and context before storing and propagating. Duplicate signed IDs are idempotent. No need to contact the root author. Reuse limited community peer relationships and scoped synchronization from P12.3, rather than a full mesh or transferring the whole discussion after each reply.

| Record | Scheduling priority |
| --- | --- |
| Author deletes and authorized moderation actions | Immediate/highest priority when reachable |
| New starters and new replies | High |
| Missing parent records | High, within bounded requests |
| Older discussion history | Background or on demand |
| Associated media | P12.3 budgeted scarcity-first replication |

New subscribers receive recent active discussions first; historical discussions are fetched from available replicas on demand or retained/repaired through background replication. They need not download years of history before participating. Moderators prioritize discussion records; other participating nodes contribute within resource limits. Use independent holds and preserve necessary proof/tombstones even when content is evicted, with retention rules still to specify. A node must indicate incomplete/unavailable history honestly rather than assume no reply exists. Define how to identify missing records efficiently under concurrent writers, catch up across gaps, bound batches, avoid repeat transfer, handle conflicts and retries, and prioritize repair without starving live traffic or ordinary OSP. Do not infer missing objects from a single unreliable peer's assertion.

Private visitor/on-demand reading must use appropriate existing privacy boundaries, not reveal identity or generate public hosting activity from opening content. Subscriber background synchronization and personal opening remain distinct. Prioritize signed deletions and moderation evidence; immediate priority does not guarantee instantaneous delivery to offline replicas.

**Gate:** incremental idempotent sync, bounded traffic and catch-up under multiple simultaneous writers; recent-first join; historical retrieval from surviving replicas; priority deletes/moderation respected; privacy and ordinary OSP unaffected.

## P12.5F — Ownership, deletion and community removal

| Action | Scope and effect |
| --- | --- |
| Original author deletes root post | Signed Delete applies to all placements and ordinary post; remove root content/media access for that post, retain independent community discussion |
| Author withdraws a placement | Withdraw that placement from the selected community only; other placements and original post unaffected |
| Reply author deletes own reply | Remove its content; preserve descendants with structural placeholder |
| Member report threshold or moderator temporarily hides | Community-scoped reversible restriction, per Doc 27 |
| Authorized community removal | Two distinct authorized moderators agree; removal within that community, not deletion of author-owned original or other communities |
| Authorized closure | Retain discussion, prevent new replies under defined cutoff |
| Personal block/mute | Local experience only |
| Participant leaves/standing lapses | Previously valid contributions remain |

Root deletion differs from ordinary ADR 0028, where the root deletion closes the creator-operated discussion. In a community, replace deleted root with a minimal placeholder such as "Original post deleted by author"; preserve independently authored replies and allow eligible discussion to continue unless appropriately closed/removed by the community. Do not keep serving the deleted original through a stale placement or its media holds. Preserve unrelated legitimate references/holds to identical bytes per P12.3. Signed deletes and tombstones prevent stale resurrection. Placeholder identifiers must not retain deleted text/media.

Author withdrawal is a placement-scoped action, not power to delete other people's replies. Specify its precise discussion visibility/continuation, retention and handling of withdrawn placement versus root deletion before implementation; no silent ownership transfer. Close and remove are separate operations. See [Doc 27](27-p12-7-moderation-discipline-and-appeals.md) for agreed temporary hide/removal authority and appeal/restoration. Exact closure authorization, cutoff, combined expiry, treatment of replies to hidden/removed contributions and races with delayed publication/deletion remain technical gates. No moderator signs an author Delete on someone else's behalf. Preserve the user's ability to delete their own contribution; community moderation is not global censorship or erasure of earned reputation.

**Gate:** root deletion removes original content across placements while replies remain and may continue; parent deletion preserves descendants; closure blocks new replies under the defined rule; community removal affects only its scope; delayed/replayed records cannot restore deleted content or override valid moderation.

## P12.5G — Simulation and validation

These are development gates, not an instruction to run simulations during design. Complete P12 scope first; use exploratory simulations to size limits, then establish validation marks before acceptance runs. Reuse OSP simulation and real-node lab, with explicitly labeled fixtures for P12.6/P12.7 and later dependencies.

| Scenario | Expected result |
| --- | --- |
| Writer or specifically sponsored subscriber publishes | Eligible placement propagates without moderator preapproval |
| Sponsorship reused across communities/changed post; backdated unauthorized placement | Rejected under specified proof rules |
| Author/sponsor later loses standing | Previously valid thread remains |
| Subscriber replies | No sponsorship required; verify eligibility and bounds |
| Author offline; all moderators temporarily offline | Eligible discussion continues through available peers |
| Same post in two communities | Independent threads, moderation, storage holds |
| Nested replies arrive out of order; duplicate delivery/restart | Correct verified structure, no duplicate content |
| Parent reply deleted | Descendants preserved, no resurrection |
| Root deleted | Original content removed, independent discussion preserved |
| Authorized closure or removal | Closure preserves history and stops new replies; removal scoped to community |
| Join established community | Recent active discussion first |
| Historical discussion requested | Retrieve from available replicas or report incompleteness |
| Thousands of concurrent replies, huge/deep trees, missing parents | Bounded sync, processing, disk and queues |
| Forged records, invalid eligibility, late deletes/moderation and conflicting actions | No unauthorized placement or resurrection; defined conflict recovery |
| Visitor reads; ordinary OSP replies/posts | Private reading and existing ordinary behavior unchanged |

Define datasets/seeds, reference time, workload, actual peer topology, storage limits, expected record sets, baselines and numerical gates before validation. Measure propagation and catch-up latency, bytes per new reply, CPU/RAM/disk, queue/orphan bounds, replication availability/completeness, deletion/moderation convergence when reachable and impact on ordinary OSP/media. Test lost replicas and quiet communities as well as high activity. Document missing proof/partial histories rather than claim guaranteed consistency or availability. Revisit topology, record reconciliation, historical eligibility, conflicting moderation/deletes and long-term storage responsibilities in detailed design; these are explicit unresolved requirements.

## Definition of done

A–G implemented and validated after technical gates are resolved: author-authorized independent placements, historical publishing eligibility, accessible subscriber replies, nested structure, distributed discussion operation, bounded incremental/historical sync, scoped ownership/deletion/moderation and privacy/regression tests. No application code or simulations changed by this document. P12.7 governs moderation authority; P12.10 tests integrated operation. Next scoped design: P12.6 — electoral ledger and governance.
