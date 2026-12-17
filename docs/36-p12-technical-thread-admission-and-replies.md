# P12 technical review 6 — thread admission and distributed nested replies

**Status:** Decisions 31–40 agreed by the maintainer, 2026-11-29; decision 35 amended by the maintainer, 2026-12-16. Architectural direction only; not a final wire protocol or tested implementation; built in [Doc 42](42-p12-build-plan.md)'s stage 6. Product scope [Doc 25](25-p12-5-thread-admission-and-nested-replies.md); dependencies [Doc 34](34-p12-technical-subscriptions-sync-and-hosting.md), [Doc 35](35-p12-technical-standing-and-sponsorship.md); build plan [Doc 42](42-p12-build-plan.md).

## Reuse and boundaries

Reuse signed ordinary OSP posts and existing media, certified signing keys, SQLite, P12.3 scoped synchronization/holds, P12.4 standing and sponsorship, ADR 0019 deletes/tombstones and ADR 0024 private viewing. Ordinary ADR 0028 replies remain root-only, creator-controlled and separately distributed; community discussion records need a distinct context and access path. Do not change the ordinary reply model or expose private cache, private follows or opened-only activity. No new discussion server, consensus for routine publications, or mandatory author/moderator hop.

## 31 — Deterministic independent thread identity (agreed)

One thread per original signed post per permanent community ID. Derive thread identity with domain-separated BLAKE3 over unambiguously encoded community ID and original signed post ID. Author signs separate placement authorization. Same pair is idempotent; different community gives independent replies, moderation state and hosting holds without copying original media. A tag, reshare or sponsorship alone does not authorize placement. Define exact domain, encoding, placement version and replay handling; preserve original signed bytes and author ownership.

## 32 — Historical publishing eligibility (agreed)

Verify author, applicable Writer privilege or exact-post sponsorship/moderator authorization, applicable restrictions, policy and governance state at publication. Subsequent ordinary lapse, withdrawal or sponsor loss does not invalidate valid historical contributions. Signed claimed date alone cannot authorize backdating. Keep reference to sufficient historical authorization evidence; missing proof remains pending. Integrity failures, valid deletion and moderation are separate. Exact cutoff, clock, late-arrival, historical authority and proof retention semantics remain gates.

## 33 — Lightweight publication receipts (agreed starting approach)

Use compact signed receipt records generated automatically by established community peers during ordinary synchronization. Witness attests receipt of exact signed publication and authorization commitment and its observed eligibility, not editorial approval. Candidate fields: community ID, hash committing to complete publication/authorization, witness identity, observed time, historical authority reference and signature. Start with two distinct established member witnesses for later historical verification; not a prepublication approval quorum. Currently authorized contributions may propagate immediately, with receipts gathered subsequently. If historical proof is insufficient, seek evidence; a draft composed offline but never published must obtain current authorization before publication. No trusted timestamp service, blockchain or per-post consensus. Consider batched commitments only if measured cost warrants.

Receipts are attestations, not cryptographic proof of wall-clock time. Colluding witnesses can backdate; stale authority views and clock skew must be handled. Define what qualifies as independent witness, time/freshness bounds, authority cutoff anchoring, exact proof policy, delayed or unavailable witnesses, conflicting receipts, retention and integrity challenges before implementing. Do not promise detection of all backdating or accept a claimed old timestamp alone. Examine whether same mechanism can serve historical voucher/sponsorship verification, without assuming it solves all proof requirements. RFC 3161 is a reference for timestamping concepts, not a selected dependency.

## 34 — Independent nested signed replies (agreed)

Each community reply identifies community ID, thread ID, immediate parent, author, content, publication evidence and signature. Index parent-child links in SQLite; independently verify context, identity and authority. Reject cross-thread links/cycles; deduplicate; bounded pending orphan state and parent retrieval; distinguish missing parent from valid tombstone. Preserve descendants of deleted parent using minimal placeholder. No arbitrary conversation nesting cap; bound traversal, stack, paging and orphan processing, progressively load branches and limit visual indentation. Exact sibling ordering, text/object limits and whether community reply attachments are supported remain open.

## 35 — Signed participation declaration for Subscriber replies (agreed)

Explicit subscription permits a signed community-scoped declaration of participation, without existing member approval. Exchange only where necessary to verify participation; no public global subscription directory, earned membership, restricted record access or vote from declaration. Visitors read privately but cannot reply; Subscriber and Reader may reply and start threads only with specific sponsorship or moderator authorization; Writer and above may start independently. Apply per-identity and node-wide bounds, unfamiliar contributor intake limits, existing spam defenses and applicable discipline; no per-reply sponsorship. Signed withdrawal ends participation, subject to defined historical publication semantics. Exact declaration validity, expiry/replay, proof scope, rate limits and abuse handling open. This is a deliberately low-cost admission boundary, not Sybil resistance.

**Amended by the maintainer, 2026-12-16.** A new subscriber takes part at once through reactions and emoji-only replies at any depth: the standard emoji and their combinations. Text replies open automatically once the subscriber has enough verified working relationships, without Reader membership, moderator approval, a waiting period or a minimum number of posts. Social contributions earn no technical standing; the rules for requested, needed and verified work stand. How it's built is [ADR 0049, 6.2](decisions/0049-community-threads-and-replies.md#62-replies), accepted the same day: emoji replies need only a declaration, and text opens at one valid voucher.

## 36 — Distributed discussion replication (agreed)

Sign and persist own contributions, send to available eligible community peers, verify and propagate via Doc 34 incremental sync/reconciliation. No required root-author or moderator intermediary. Prioritize discussion records over media within resources; moderators prioritize complete discussion records, founders inherit and retain governance proof; other participants recent and partial historical records. Preserve deletion/moderation evidence and repair scarce/incomplete discussions, fetch history from surviving replicas as needed. No guaranteed completeness or indefinite retention. Exact record retention budgets, repair priorities and private scope remain gates.

## 37 — Private public-discussion access (agreed)

Use ADR 0024 private-viewing architecture for distributed read-only bounded public endpoints: recent threads, specific thread/branch, missing parents, public rules and necessary public verification evidence. Any authorized replica can serve; reader independently verifies. Do not present reader's stable public OSP identity to community peers or enroll/host merely by reading, discovering or viewing media. Preserve existing transport metadata limitations and private cache boundary; participation/authoring reveals only necessary identity/scope. Resolve source discovery and proof bootstrap without leaking restricted records or reading activity. No separate anonymity network or absolute anonymity claim.

## 38 — Scope-specific deletion and continuity (agreed)

Extend signed deletes and tombstones for community contexts. Original author delete applies to original content across all placements; remove its content and access to associated media through affected references, preserve independent replies and allow discussion to continue unless valid closure/removal. Reply author deletes own content, preserve descendants. Minimal structural identifiers and valid tombstones prevent stale resurrection when records arrive later; do not retain deleted content in placeholder. Independent legitimate blob holds/references unaffected. Community removal is scoped moderation, not author's Delete; local block/mute stays local. Define late-delivery/delete races, proof retention and resource bounds.

## 39 — Reversible discussion closure and reopening (agreed)

Signed thread-scoped moderation state separate from original post/replies and removal. Open/reopened allows eligible replies; closed preserves existing discussion and disallows new replies; hidden/removed restrict visibility and admission under P12.7. Legitimate preclosure publication survives delayed delivery, newly unauthorized publication does not; private drafts remain local. Use decision 33 receipt research for historical cutoff where appropriate. Nodes derive state from authorized actions, not timestamps or last arrival alone. Routine closure requires no governance consensus; exact moderation authority, competing actions, cutoff/reopening, appeals and visibility semantics remain P12.7 decisions.

## 40 — Reversible author withdrawal of a placement (agreed)

Author may withdraw one placement by signed action without changing original post or other communities. Withdrawn thread displays minimal original-post-withdrawn placeholder; existing replies remain, eligible discussion may continue unless valid closure/removal. Release affected placement media commitment, preserve unrelated legitimate references and holds. Reinstatement requires fresh publishing authorization and references same deterministic thread ID, restores root visibility if valid, never creates duplicate discussion or evades applicable moderation; author Delete cannot be reversed via placement reinstatement. Define version transitions, replay/conflicting actions, effective cutoff, consent and stale replica handling. No ownership transfer.

## Remaining gates

Specify exact signed record encoding, thread ID and placement state, subscriber/reply proof, historical authority/time and receipt security assumptions, access/relay authorization, deletion and moderation conflicts, limits, indexed traversal and retention. Verify actual dependency implementation; exercise duplicates, cross-scope and malicious/backdated records, independent witness failures/collusion, late parents and deletes, deep/wide trees, author/moderator outages, partial replica catch-up, private reads, withdrawal/reinstatement and ordinary OSP regression. Set measurable acceptance marks after exploratory simulations, label fixture dependencies and rerun against real mechanisms. No simulations, code or dependencies changed.

Next: P12.6 technical review — anonymous electoral entitlements, ledger validation and governance ([Doc 26](26-p12-6-electoral-ledger-and-governance.md)).
