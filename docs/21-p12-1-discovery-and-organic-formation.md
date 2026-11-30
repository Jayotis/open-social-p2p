# P12.1 — Community discovery and organic formation

**Status:** Scoped design agreed in maintainer discussion, 2026-11-29. Approved for building 2026-11-29, in the order of [Doc 42](42-p12-build-plan.md); not yet implemented. Parent design: [Doc 20 — P12 organic communities](20-p12-organic-communities-working-design.md). Numerical values below are starting values for simulation, not validated production thresholds. Resolve the protocol and test details in the relevant substep before building it.

**Technical review:** [Doc 31](31-p12-technical-discovery-and-formation.md) records agreed bounded local seed expansion, scheduling, matching and tentative proposal direction. Exact parser and protocol details and measured gates remain open.

## Objective and boundary

A home node recognizes sustained relationships around a community interest through its normal background discovery and synchronization, looks for suitable established communities first, and suggests subscribing or helping form a new community. Emerging communities are local observations, not network-created institutions. No user must be online or actively searching for the node to discover one. People decide whether to join, coordinate or form; no automatic membership, invitations sent without consent, founder appointments, or community creation.

P12.1 covers detection, matching and opt-in tentative proposal coordination. P12.2 establishes formal founding agreement, initial electorate, permanent identity, rules and governance. P12.3 implements actual subscription/synchronization and hosting; P12.4 implements recognized membership; P12.5 implements admitted threads and nested replies; P12.8 provides the full Front Page experience. Use test fixtures or internal interfaces for later-stage dependencies. Do not claim established-community discovery is authenticated until P12.2 supplies verifiable records. Keep ordinary OSP posts, feeds, searches, privacy and Universe behavior intact.

## Existing foundations

- [Signed objects and Note/Announce/Vouch types](../crates/osp-proto/src/types.rs): recognize tags from signed post text, use already checked signed public reshares; do not invent a second content format.
- [Directory discovery](../crates/osp-node/src/directory.rs), [local search](../crates/osp-node/src/control.rs) and ordinary synchronization: use public evidence already held or obtained through existing discovery. Local search is not a broadcast query. No global directory of all communities.
- [Universe evidence extraction](../crates/osp-node/src/db/universe.rs), [graph routines](../crates/osp-node/src/cluster.rs), [background world processing](../crates/osp-node/src/world.rs): reuse appropriate pure graph and bounded background processing mechanisms, not the Universe hierarchy or its local place IDs as membership or community identity.
- [ADR 0033](decisions/0033-what-the-universe-may-show.md), [ADR 0034](decisions/0034-a-universe-in-levels.md), [ADR 0039](decisions/0039-sharing-your-universe.md): preserve map privacy and exclude opened-only posts and profiles. [Opened-post storage](../crates/osp-node/src/db/opened.rs) is an explicit boundary, not a discovery source.
- [ADR 0028](decisions/0028-replies-let-in-by-the-creator.md): ordinary replies are not generally propagated through public outboxes, feeds, search or directory lists. Use reply evidence only where legitimately available and permitted; do not change reply distribution here. Community-thread reply distribution is later work.
- [ADR 0029](decisions/0029-vouchers-within-six-steps.md), [ADR 0018](decisions/0018-earned-direct-connections.md), [ADR 0038](decisions/0038-likes-and-activity.md): existing vouches, independently checked work and local interests can support suggestions within their existing privacy and purpose limits. No change to their existing authority or export rules.
- Reuse the existing `osp-crowd`/Universe simulation approach, extending fixtures for tagged posts, public interactions, incomplete discovery and overlapping groups. Inspect actual tool and module boundaries before choosing how to extend them.

## P12.1A — Community tag recognition and indexing

**Agreed behavior (prefix revised 2026-11-29):** use `@-`, replacing the earlier caret notation. A community-interest tag expresses community interest before a formal community exists. For example, `#gold` is a content topic, `@-gold` is community interest and `@-gold-prospecting` is a more specific interest. Multiple community-interest tags may occur in one post. Recognize case-insensitively and support international characters. A tag is not a unique community identifier, a membership claim or an assertion of thread admission.

- Extract from verified signed Note text on the node; do not change the signed content. Older clients can display the ordinary text.
- Maintain a bounded local index referencing existing post IDs and authors; avoid duplicate post storage. Use canonical matching keys separately from display spelling.
- Before coding, specify Unicode normalization/case-folding, valid characters, boundaries, length/count caps, hyphen handling, and malformed, URL, code and punctuation cases. Preserve distinctions between different legitimate tags; do not assume visual lookalikes are identical.
- Maintain the index through normal ingest, deletion, blocking, hiding where applicable, eviction, restart and ordinary promotion from opened-only to eligible content. Never index an opened-only post just because someone viewed it.

**Gate:** parser and index tests for multiple tags, case, international text, punctuation and bounds, duplicate ingestion, deletion/blocking, retention and restart. Existing post format, ordinary hashtag behavior, search and feed semantics remain unchanged. Opened-only and private data do not enter the discovery index.

## P12.1B — Relationship evidence

Collect community-conditioned evidence from public signed objects already received through authorized discovery. A post author using a tag expresses interest; a verified public reshare of another author's tagged post provides an interaction edge. Count distinct identities and canonical signed acts; repeats from the same pair cannot manufacture an unlimited edge weight. Track sustained interactions across days. Do not infer relationships from directory co-listing, raw tag frequency or one prolific publisher.

| Evidence | Use and boundary |
| --- | --- |
| Original tagged public post | Interest and participation, not a relationship by itself |
| Signed public reshare of tagged post | Tag-conditioned interaction; check original and reshare provenance |
| Replies | Conversation where legitimately held; no expansion of private or ordinary reply distribution |
| Follows | Owner's local context only; no exporting private follow graph |
| Hosting/checked work | Local evidence of useful participation where already authorized; do not export private work logs or link machine IDs to people |
| Existing vouches | Supporting trust where legitimately held; not automatically a tag-specific relationship or membership proof |
| Views | Private owner-interest context, never public evidence |
| Likes | Local interest context only under ADR 0038; not graph ranking, public trust or governance weight |

Separate public evidence from private local context. Only already-public, authorized signed evidence can be exchanged for proposal coordination; a node's own observation or private evidence is not proof to strangers. Use bounded observation windows, time validation, deduplication and edge caps. Do not disclose who merely viewed content or which machines transferred it.

**Gate:** repeated reshares are deduplicated appropriately; independent interactions strengthen the right tag-conditioned edges; unrelated co-listing, isolated authors, invalid signatures, blocked/deleted objects and private data do not produce shared relationship evidence. Confirm that available public acts alone can support the first version without changing reply protocols.

## P12.1C — Emerging groups

Build separate local tag-conditioned relationship graphs, reusing the existing pure weighted graph/clustering routines where appropriate. Do not modify the Universe display tree or add topic-based geography to it. The hierarchy's disjoint groups are not an overlapping-membership algorithm: evaluate an overlap-aware candidate extraction or secondary-association approach. One person may participate in more than one group for the same tag or in several different tags. Two groups sharing a tag may have different purposes or the same purpose. Neither owns the tag.

| Parameter | Agreed initial direction / starting value |
| --- | --- |
| Meaningful recurring interaction | At least three separate days before a formation suggestion |
| Activity assessment window | Rolling 30 days |
| Relationship fading | 14-day half-life as a starting model |
| Participants | Multiple distinct people with actual recurring relationships; not simply a number of tagged posts |
| Potential founders | At least three suitable candidates before suggesting formation; formal founder roster is odd and at least three in P12.2 |
| Detection | Automatic background processing |
| Candidate membership | Overlap supported; no binding membership or authority |

Use these starting values to measure detection and avoid overengineering; exact edge weights, minimum group size beyond founder candidates, independent evidence, cutoff, update cadence and overlap criteria are not fixed. Candidate suitability considers relevant participation history, independent relationships, original contributions, reliable hosting and trust within what is already known and privacy-permitted. Do not require private details to be exported or turn a local score into shared authority. A candidate is a suggestion, not a qualified founder.

Persist or deterministically rebuild bounded local candidate state; use stable local handles where useful to avoid repeatedly notifying the owner as a cluster shifts. A local handle is not a global community ID. Schedule bounded work outside latency-sensitive media/hosting/sync paths; incremental or batched computation is an implementation choice. Identical evidence, rules and evaluation time should yield reproducible results; different nodes have partial views and need not find the same clusters simultaneously.

**Gate:** distinguish sustained interaction from same-tag coincidence; detect two groups sharing a tag, preserve bridge participants in both, resist burst spam and one prolific author, and remain stable under ordinary churn and restart. Confirm no Universe regression and no new network traffic from opening or panning its map.

## P12.1D — Existing-community matching

Before suggesting formation, check locally known established communities and ordinary discovery sources for a suitable match. Use tag plus available public description, purpose and relationships rather than tag equality alone. Suggest subscribing to a relevant established community when found. An existing community cannot prevent a new one, including a voluntary same-purpose governance fork. [Doc 29](29-p12-9-community-division-dormancy-and-recovery.md) defines specialized division through this same ordinary formation pathway, related-community discovery without hierarchy, and distinct revival of a verified existing ID rather than automatic new formation. State only that a suitable community is known or not found in the observed network; absence from the local view does not prove global absence.

Implement and test matching with synthetic community descriptors or a narrow adapter until P12.2 defines authenticated identity and governance descriptors. Do not invent a trusted global registry or treat an unverified descriptor as an established community. Actual subscribe action is a P12.3 dependency. Keep discovery background and bounded; no new broadcast of private owner-interest searches.

**Gate:** relevant existing groups are suggested before ordinary new formation; unrelated same-tag groups are not treated as matches; partial discovery is handled honestly; multiple matches and voluntary alternatives remain possible. Mark fixture-based tests as such, with an integration check deferred to P12.2/P12.3.

## P12.1E — Formation suggestions and opt-in coordination

A node locally recognizes an emerging group when meaningful interaction and candidate requirements are satisfied. If no suitable established community is known, suggest helping establish the community to its owner where appropriate, through a minimal local notice or candidate interface for later Front Page integration. An illustration may show the tag, observed related participants/posts and potential founders; counts must be from permitted evidence and labeled as local observations, not global statistics. Do not disclose private trust paths. Allow the owner to express interest, defer or decline.

**Agreed coordination rule:** emerging communities remain local; only when someone explicitly expresses interest in helping establish one may their node start exchanging tentative formation proposals through existing authorized relationships. No background proposal broadcasts, unsolicited mass administrative traffic, or automatic outreach solely because a cluster exists. Coordination may compare the tag and substantially overlapping public participants/evidence and suggest that willing participants coordinate a proposal. No automatic merging, even when a tag and purpose match. The nodes coordinate; people decide.

A candidate can remain emerging indefinitely if nobody wants to found it. Ordinary conversation continues; future interest can reopen coordination. Define local suppression/cooldown, proposal limits, expiration, deduplication, privacy-preserving comparison, explicit consent for joining coordination, and cancellation; tentative records confer no rights. Use bounded public evidence and avoid disseminating private lists of prospective founders or members.

**P12.2 handoff:** a tentative proposal and consenting participants/candidates plus verifiable public evidence needed for subsequent qualification. P12.2 defines the initial electorate, selection and consent of actual founders, initial membership, collective approval, formal founding record and permanent ID. Do not choose these rules in P12.1.

**Gate:** no proposal messages without explicit formation interest; similar proposals may be suggested for coordination, same-tag independent groups remain possible, no automatic merge or founder status, and declining/deferment or absence of volunteers leaves ordinary posting functional. Test partial views, simultaneous proposals, offline participants, replay, repeated suggestions and bounded message traffic. Explicit governance forks may enter formation coordination despite an existing match; no automatic fork from dissent or clustering.

## P12.1F — Simulation and completion gates

Extend existing simulation fixtures before changing production thresholds. Record input ground truth and compare local observations rather than requiring global omniscience.

| Scenario | Expected result |
| --- | --- |
| Unrelated people publish the same tag or appear in one directory | No community suggestion based on coincidence alone |
| Established relationships repeatedly share tagged posts across three days | Emerging group detected when evidence and candidate requirements are met |
| Suitable established community is discovered | Subscription suggested first (fixture until P12.2/P12.3) |
| Prospecting and investment groups share `@-gold` | Distinct candidates recognized |
| A bridge participant is active in both | Both affiliations retained without automatic merge |
| Same-purpose separate groups or explicit governance fork | Independent alternatives allowed; no veto or automatic division |
| One author or coordinated short-lived burst floods tags | No automatic authority; bound work and measure false suggestions |
| A group specializes over time | Candidate subgroups can be recognized; no automatic migration |
| Nobody expresses formation interest | No proposal exchange; local observation only |
| Interested participants have overlapping or differing partial views | Bounded coordination suggestions, no false global agreement |
| Restart, stale evidence, expiry, deletion and block | Correct local rebuild/update; no private/removed evidence leak |
| 5,000-person population | Bounded background CPU, memory, disk, messages and interactive latency |
| Privacy and regression suite | No new disclosure of private follows/views, work records, opened-only content, or machine-to-person links; ordinary feeds/search/Universe and media work still function |

Before running a measured gate, define exact dataset, seed, time model, expected group labels and overlap, normal/hostile cases, and numerical limits appropriate to the SBC/home-node target and existing P11 performance baselines. Measure detection precision/recall, false suggestions, overlap recovery, candidate churn, time to suggestion, CPU/memory/disk cost, sync bytes and media/UI responsiveness. Compare candidate algorithms and justify changes to the starting values; do not invent passing measurements or tune after seeing results without recording a new gate. Use real-node checks where the existing lab permits. No dependence on independent external testers.

## Definition of done and dependencies

P12.1 is complete when A–F have documented implementation, automated tests, reproducible simulation results and privacy/performance gates; the node can identify local candidates from existing evidence, match known communities, and support consent-gated tentative coordination. If authenticated community matching or subscribe requires later records, record the deferred integration test explicitly and do not claim the complete product journey works. The full Front Page UI is later work. No production implementation or performance result is claimed in this document.

Preserve the separation of a local candidate, a tentative proposal and an established community. P12.2 is the next design step. Review the relevant Bitsocial/Plebbit approaches and licensing before any reuse; this specification does not import their implementation or change existing accepted ADRs. Revise the overarching Front Page plan and proposed ADR 0041 through the normal decision process before implementing the changed governance model.
