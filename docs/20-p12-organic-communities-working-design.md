# P12 — Front Page: organic communities (working design)

**Status:** Working discussion notes, 2026-11-28. Not an accepted ADR, protocol specification or authorization to implement. Intended to guide P12 scoping while the P11 backlog is being completed. The revised milestone order is in PR #337. This document explores a collective-governance alternative to the single-owner model proposed in [ADR 0041](decisions/0041-public-communities-and-stewards.md); it does not accept or supersede that ADR or the existing [Front Page plan](16-front-page-and-communities.md). Resolve the design questions below before revising either.

## 1. Principles and direction agreed in discussion

- A community is a group of people and independently operated nodes that develops around existing conversations, rather than a server someone creates and owns forever.
- Reuse OSP's existing discovery, following, signed posts, reshares, replies, vouches, hosting and machine relationships wherever applicable. Investigate extensions to existing spam protections rather than assume a separate anti-spam system is necessary or that the current protections automatically solve community abuse.
- Authors retain ownership of their original signed posts and replies. Community moderation governs their inclusion in that community, not their existence elsewhere. Hosting does not grant governance authority.
- Community building should be assisted by nodes in the background. Front Page surfaces emerging and established communities. The phone remains a window onto its owner's node; humans consent to joining and accepting responsibilities.
- Community names are not exclusive property. Independent communities can use the same tag. There is no project-wide community owner or master moderator.
- Preserve existing privacy boundaries: private follows, viewing activity, private trust queries and machine relationships do not become a public social graph.

## 2. Organic formation

Use a caret tag such as `^gold` as the working notation for an interest in a community (distinct from a normal topical hashtag). People can use it before a formal community exists.

Illustrative sequence:

1. Jimmy publishes a prospecting post with `^gold`. Alice and Bob find it through normal exploration; Sam publishes his own related post.
2. People read, like, reply to, reshare and follow one another. They continue using and supporting the tag. Their nodes discover more related posts and participants while the phone is off.
3. As repeated interactions and independent relationships develop, nodes identify an emerging cluster. Mere tag frequency, directory co-listing, or a burst of likes is not enough to establish a community.
4. Nodes suggest formation to people with relevant relationships and invite willing people to help found or moderate. The nodes assist in coordination; no role or membership is automatically accepted.
5. If enough people agree, establish a durable community identity, rules, initial governance and distributed hosting arrangements. If nobody volunteers, ordinary tagged conversations can continue without formal governance.

The exact evidence, observation windows, independence checks, thresholds and coordination protocol remain open. Views and likes may help the person's own node understand interests, but private views must not be broadcast; existing Like restrictions in [ADR 0038](decisions/0038-likes-and-activity.md) must be respected. No new public proof or ranking use of Likes is approved here.

## 3. Distinguishing communities that share a tag — next investigation

Two groups might both use `^gold`, one discussing prospecting and one discussing investments. The tag supplies context; the pattern of actual interactions identifies possible groups. A person may participate in both. Do not merge communities or assign members solely by name or a graph partition.

Existing implementation: [cluster.rs](../crates/osp-node/src/cluster.rs) is a pure weighted, undirected graph implementation using Louvain-style grouping. [ADR 0034](decisions/0034-a-universe-in-levels.md) makes social geography depend on real lines, not topics or directory co-listing; [ADR 0033](decisions/0033-what-the-universe-may-show.md) limits its data and keeps map drawing from making network requests. The code is a candidate for reuse, not a ready-made formation protocol.

Research proposal (not settled):
- Build a separate local, tag-conditioned interaction graph from already available verified public posts and public reshares referring to them; consider signed public replies where available. Cap repeated pair interactions and consider sustained activity across time. Private follows can inform the owner's local suggestions, not be exported as evidence. Do not use likes as ranking or governance weight.
- Test whether the existing graph routines can identify distinct candidate groups. Universe's hierarchical display tree is designed for bounded map rendering, not overlapping membership or consensus; do not use its local cluster IDs as community IDs.
- Compare independent nodes' partial views. Investigate a bounded opt-in exchange of public evidence or formation proposals; the same graph yields the same tree, but different graphs need not. Do not expose readers, private ties or machine-to-person mappings to reconcile views.
- Require explicit human agreement on a shared founding record before a formal community exists. The tag and cluster result are not authority. The permanent ID, concurrent proposals, overlapping groups, invitation eligibility and later merge/split semantics need decisions. Distinct communities may coexist without a forced merge.
- Extend the simulation with two dense groups sharing a tag, bridge participants, a same-directory/no-interaction group, an adversarial burst, incomplete views and offline nodes. Measure false suggestions, missed suggestions, stability, overlap handling and bounded cost before setting thresholds. Keep the existing Universe social map unchanged unless a separate ADR permits a new layer.

## 4. Roles, leadership and capacity

The working roles are visitor, reader, writer, moderator and founder/steward. A person may occupy more than one. Readers and writers are distinct participation roles: readers drive delivery demand; writers drive thread and moderation demand. Hosting/mirroring is a separate capability, not a vote or a promotion by itself.

Founders establish rules and governance, but do not permanently own the community. Moderators approve and regulate threads and their nodes maintain/mirror discussions. Community governance authority belongs to an accountable identity, not irreplaceable hardware. Moderators can be promoted from participants; founders can be promoted from moderators. Nodes can identify a need and suggest candidates; people consent, and the community grants authority.

Require moderation capacity to grow as the community grows. Consider active readers and writers separately, thread/reply volume, workload and actual hosting availability rather than raw audience size alone. The ratios, minimum roles, promotion/demotion procedures and reader/writer voter eligibility are not decided. No one obtains extra votes by operating multiple nodes. A reader's private viewing history is not evidence to be published for governance.

## 5. Founder confidence: disapproval first, confirmation second

The direction agreed is a periodic, low-burden negative-confidence review (annual or twice yearly remains open). Members need not cast routine approval votes in every community.

- A founder continues by default if nobody votes or nobody disapproves.
- When disapproval reaches the as-yet-undecided trigger, it starts a removal process, not an immediate removal. This avoids removing someone simply because members experiment with a disapprove button.
- Notify eligible community members that the founder is facing removal and give them a defined opportunity to affirmatively approve the founder's continuation.
- Resolve the challenge after that opportunity under a verifiable rule. The default of continued service applies to the unchallenged routine review; the effect of silence during a triggered confirmation period remains to be decided.
- Open questions: trigger (including whether an initial individual objection alone triggers notice), voter eligibility and privacy, confirmation window, retention threshold and denominator, duplicate/withdrawn ballots, outcome if nobody responds after a challenge, early challenges, repeated abusive challenges, notification delivery to offline nodes, distributed certification of results, staggered terms, and loss of authority when a term ends.

The initial working collective approval threshold discussed is two-thirds. Do not automatically apply that to the disapproval trigger or founder retention vote. Quorum and the denominator for governance actions remain unresolved.

## 6. Thread starters and replies

A thread starter intended for an established community identifies that community. Moderators' nodes approve and host/mirror the starter before it propagates as an accepted community thread. Begin the design with a two-thirds moderator approval threshold, rather than unanimity; exact roster, approval denominator, availability proof and handling of offline moderators remain to be specified. A pending thread is still the author's ordinary post where applicable, not necessarily admitted to the community.

Replies and nested replies inherit the community tag/context automatically. A signed community/thread/root/parent reference is the working model; a visible tag alone cannot prove admission. Preserve author ownership and separate community removal from author deletion. Clarify cross-posting, creator-controlled threads under [ADR 0028](decisions/0028-replies-let-in-by-the-creator.md), moderation disagreements, and recovery when approvals conflict.

Replies should not require every moderator to manually approve every contribution. Reuse the existing OSP relationships and investigate community-scoped trust developed by participating nodes. A person or machine can be trusted in OSP or in a specific community without automatically becoming trusted everywhere. [ADR 0029](decisions/0029-vouchers-within-six-steps.md) is a starting point; whose relationships count, writer admission, trust expiry, newcomers and resistance to collusion still need design.

## 7. Replication, growth and fading

Founders' and moderators' nodes maintain and mirror threads; other willing nodes may replicate within their own limits. Approval evidence and verified availability are separate. No mandatory project-operated community server. Decide how signed approvals, replies, moderation and elections synchronize and converge when nodes disagree, go offline or return with stale data. Test whether normal operation can continue with an offline founder or minority of moderators.

Front Page discovers emerging conversations and established communities, while background exploration continues through existing node mechanisms. A community can grow its governance capacity through voluntary promotions. If nobody is willing to serve as founder, it fades rather than being centrally maintained. Existing author-owned posts and any surviving mirrors can remain available. Dormancy, revival without identity hijacking, and historical retention need decisions.

## 8. Next design sessions

1. Organic formation and overlapping same-tag groups: inspect/reuse the graph machinery, agree on evidence and coordination, then design simulation gates.
2. Founding agreement and roles: permanent identity, founding record, initial governance, reader/writer roles, growth and succession.
3. Community trust and admission: reuse existing vouches and machine protections without leaking private information or giving hosting governance rights.
4. Governance: confidence/disapproval and retention vote, eligibility, thresholds, distributed records, conflicting decisions and recovery.
5. Thread and replication design: approvals, hosting, nested replies, moderation scope, offline operation and bounded synchronization.
6. Front Page product experience and testing: navigation, emerging and established communities, real-device journeys and hostile/scale simulations.

The sequence is a discussion aid, not final implementation stages. Continue the Bitsocial research before committing to a protocol; record useful ideas, component licensing and compatibility. Do not import its backend simply because it is open source. Once the design is agreed, revise Doc 16 and replace or substantially amend proposed ADR 0041 through the normal decision process. Independent testers are welcome but are not a prerequisite for development.
