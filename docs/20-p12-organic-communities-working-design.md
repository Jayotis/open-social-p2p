# P12 — Front Page: organic communities (working design)

**Status:** Working discussion notes, 2026-11-28; expanded 2026-11-29. Not an accepted ADR, protocol specification or authorization to implement. Intended to guide P12 scoping while the P11 backlog is being completed. The revised milestone order is in PR #337. This document explores a collective-governance alternative to the single-owner model proposed in [ADR 0041](decisions/0041-public-communities-and-stewards.md); it does not accept or supersede that ADR or the existing [Front Page plan](16-front-page-and-communities.md). Resolve the design questions below before revising either.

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
4. Nodes look for suitable established communities first and suggest them to their owners when found. If there is no suitable community, nodes suggest formation to people with relevant relationships and invite willing candidates to help found or moderate. Existing communities do not own the subject or tag and cannot prevent voluntary alternatives or forks. Nodes assist in coordination; no role or membership is automatically accepted.
5. If enough people agree, establish a durable community identity, rules, initial governance and distributed hosting arrangements. If nobody volunteers, ordinary tagged conversations can continue without formal governance.

Follows and sustained conversations around tags and threads develop friendships, reveal profiles through ordinary authorized discovery and build relationships between nodes through the existing work/trust mechanisms. Preserve profile permissions, private follows and viewing privacy; social, machine and community trust remain distinct.

The activity required to suggest a formation depends on whether suitable existing communities are already known. Exact evidence, observation windows, independence checks, thresholds, matching and coordination protocol remain open. Views and likes may help the person's own node understand interests, but private views must not be broadcast; existing Like restrictions in [ADR 0038](decisions/0038-likes-and-activity.md) must be respected. No new public proof or ranking use of Likes is approved here.

## 3. Distinguishing communities that share a tag — next investigation

Two groups might both use `^gold`, one discussing prospecting and one discussing investments. The tag supplies context; the pattern of actual interactions identifies possible groups. A person may participate in both. Do not merge communities or assign members solely by name or a graph partition.

Existing implementation: [cluster.rs](../crates/osp-node/src/cluster.rs) is a pure weighted, undirected graph implementation using Louvain-style grouping. [ADR 0034](decisions/0034-a-universe-in-levels.md) makes social geography depend on real lines, not topics or directory co-listing; [ADR 0033](decisions/0033-what-the-universe-may-show.md) limits its data and keeps map drawing from making network requests. The code is a candidate for reuse, not a ready-made formation protocol.

Research proposal (not settled):
- Build a separate local, tag-conditioned interaction graph from already available verified public posts and public reshares referring to them; consider signed public replies where available. Cap repeated pair interactions and consider sustained activity across time. Private follows can inform the owner's local suggestions, not be exported as evidence. Do not use likes as ranking or governance weight.
- Test whether the existing graph routines can identify distinct candidate groups. Universe's hierarchical display tree is designed for bounded map rendering, not overlapping membership or consensus; do not use its local cluster IDs as community IDs.
- Compare independent nodes' partial views. Investigate a bounded opt-in exchange of public evidence or formation proposals; the same graph yields the same tree, but different graphs need not. Do not expose readers, private ties or machine-to-person mappings to reconcile views.
- Require explicit human agreement on a shared founding record before a formal community exists. The tag and cluster result are not authority. The permanent ID, concurrent proposals, overlapping groups, invitation eligibility and later merge/split semantics need decisions. Distinct communities may coexist without a forced merge.
- Extend the simulation with two dense groups sharing a tag, bridge participants, a same-directory/no-interaction group, an adversarial burst, incomplete views and offline nodes. Measure false suggestions, missed suggestions, stability, overlap handling and bounded cost before setting thresholds. Keep the existing Universe social map unchanged unless a separate ADR permits a new layer.

### Organic cell division and governance forks

Communities can give rise to independent communities organically, through specialization or disagreement with leadership, moderation or rules. A specialized group may choose a different tag. A governance fork may retain exactly the same tag and subject, with different founders, moderators and rules. For example, half a community might be dissatisfied but not meet the eventual removal threshold. They may form another community regardless of the original community's vote. The example does not set an election threshold.

Forking requires people to actively choose to establish a separate community. It is not an automatic consequence of clustering, a failed vote or a node's observation of dissent. The original founders cannot veto formation. Nodes can assist willing participants using the ordinary formation mechanism. No forced migration; people may remain in either or both communities. Existing friendships and independently earned machine relationships remain. Each new community establishes its own identity, leadership, rules and hosting.

Research questions: how to handle overlapping clusters; distinguish a new community from impersonation; whether optional lineage references and voluntary public-post references are useful; preserve authorship and original thread context; reconsider community-specific standing based on legitimate evidence rather than automatically copying authority. Private ballots and membership lists must not be repurposed as public lists of prospective fork members. Test specialization, same-purpose forks, incomplete network views, transient bursts and collusion without destabilizing the existing community.

## 4. Roles, leadership and capacity

The working roles are visitor, reader, writer, moderator and founder/admin. A person may occupy more than one. Public reading is open to visitors without earned membership. A recognized reader earns membership through sharing and hosting community content, analogous to nodes earning standing through network work. A writer contributes original posts and can earn writer standing through replies and sharing, with a route for a newcomer to propose a starter through a moderator or sponsor (section 6). Readers and writers are distinct participation roles; readers drive delivery demand, writers drive discussion and moderation demand. Hosting/mirroring is also a capability; it does not by itself grant governance votes or moderation authority. Exact work thresholds, membership evidence, role transitions, expiry and reader/writer voting eligibility remain open.

Founders/admin collectively establish rules and governance, but do not permanently own the community. A new community begins with at least three founders; the founder roster is always an odd number. Nodes identify suitable candidates using history of tag/thread participation, independent relationships, original contributions, reliable hosting and participant trust. Candidates voluntarily accept and receive approval from the emerging community. First use of a tag does not confer authority. The founding proposal contains the proposed founders, name, rules and governance; collective agreement establishes the durable community identity and distributed hosting. Moderators approve and regulate threads and their nodes maintain/mirror discussions. Authority belongs to an accountable identity, not irreplaceable hardware. Moderators can be promoted from established participants; founders can be promoted from moderators. Nodes can identify need and suggest candidates; people consent, and the community grants authority. Exact initial electorate, approval rules and founding record, how to handle temporary vacancies without invalidating an existing community, and transitions between odd-sized founder rosters remain open.

Require moderation capacity to grow as the community grows. Consider active readers and writers separately, thread/reply volume, workload and actual hosting availability rather than raw audience size alone. The capacity ratios, minimum moderator roster, promotion/demotion procedures and reader/writer voter eligibility are not decided. No one obtains extra votes by operating multiple nodes. A reader's private viewing history is not evidence to be published for governance.

## 5. Founder confidence: disapproval first, confirmation second

The direction agreed is a periodic, low-burden negative-confidence review (annual or twice yearly remains open). Members need not cast routine approval votes in every community.

- A founder continues by default if nobody votes or nobody disapproves.
- When disapproval reaches the as-yet-undecided trigger, it starts a removal process, not an immediate removal. This avoids removing someone simply because members experiment with a disapprove button.
- Notify eligible community members that the founder is facing removal and give them a defined opportunity to affirmatively approve the founder's continuation.
- Resolve the challenge after that opportunity under a verifiable rule. The default of continued service applies to the unchallenged routine review; the effect of silence during a triggered confirmation period remains to be decided.
- Open questions: trigger (including whether an initial individual objection alone triggers notice), voter eligibility and privacy, confirmation window, retention threshold and denominator, duplicate/withdrawn ballots, outcome if nobody responds after a challenge, early challenges, repeated abusive challenges, notification delivery to offline nodes, distributed certification of results, staggered terms, and loss of authority when a term ends.

The initial working collective approval threshold discussed is two-thirds. Do not automatically apply that to the disapproval trigger or founder retention vote. Quorum and the denominator for governance actions remain unresolved.

### Rules and annual community review

Founders/admin develop community rules collectively and propose them to the moderators for acceptance. Once accepted through the eventual governance procedure, rules are subject to annual community approval/review. If nobody votes, the rules remain unchanged. Use the same two-stage disapproval and confirmation approach discussed for founders: a challenge triggers notice and an opportunity to approve retaining the rules, rather than immediate change. Exact founder agreement and moderator acceptance thresholds, voting eligibility, challenge triggers, confirmation denominator and what happens to challenged rules if not retained remain open. Separate ordinary rule amendments from an annual review; do not require every member to approve routine administration. Annual rules review is agreed; founder review frequency (annual or twice yearly) remains open.

### Moderation appeals

A member can challenge a moderator action and obtain review by a panel of three moderators, then escalate to the founders/admin collectively. Review is community-scoped, not a network-wide appeal authority. Proposed safeguards to review: exclude the original deciding moderator and conflicted panel members, define panel selection, decision threshold, handling of small communities or unavailable reviewers, escalation procedure, timelines and privacy for appeal evidence. No specific panel vote rule or appeal outcome has been decided.

## 6. Thread starters and replies

A thread starter intended for an established community identifies that community. Moderators' nodes approve and host/mirror the starter before it propagates as an accepted community thread. Begin the design with a two-thirds moderator approval threshold, rather than unanimity; exact roster, approval denominator, availability proof and handling of offline moderators remain to be specified. A pending thread is still the author's ordinary post where applicable, not necessarily admitted to the community.

Replies and nested replies inherit the community tag/context automatically. A signed community/thread/root/parent reference is the working model; a visible tag alone cannot prove admission. Preserve author ownership and separate community removal from author deletion. Clarify cross-posting, creator-controlled threads under [ADR 0028](decisions/0028-replies-let-in-by-the-creator.md), moderation disagreements, and recovery when approvals conflict.

Replies should not require every moderator to manually approve every contribution. Nodes should handle most moderation/admission work automatically by considering community-specific relationships and standing of the posting profile/node under community rules. Reuse the existing network reputation protocol as the starting point for community-scoped reputation, with separate context and independently checked evidence. A person or machine can be trusted in OSP or in a specific community without automatically becoming trusted everywhere. Keep social authority separate from machine work.

A new profile can request a moderator to allow its thread starter, or earn writer standing through replies and sharing. An established writer can vouch for/sponsor a proposed thread, enabling a newcomer to build relationships and reputation; both can earn community reputation from successful sponsorship. Sponsorship is not itself a moderator vote or automatic acceptance; how it contributes to automated approval, when reputation is credited, evidence of independent useful work, expiry, collusion, spam, limits and accountability for bad sponsorship remain design questions. Do not credit simply signing arbitrary mutual sponsorships without resolving abuse risks. [ADR 0029](decisions/0029-vouchers-within-six-steps.md) and existing machine-reputation decisions are starting points; define how the scoped records relate to them.

## 7. Replication, growth and fading

The community group distributes and synchronizes among its own nodes, starting with founders/admin and moderators maintaining and mirroring threads. Member nodes share and host community content as part of earned participation; other willing nodes may replicate within their limits. Reuse existing follower-style synchronization and verified work where appropriate; no particular transport or topology is decided. Approval evidence and verified availability are separate. No mandatory project-operated community server. Decide how signed approvals, replies, moderation and elections synchronize and converge when nodes disagree, go offline or return with stale data. Test whether normal operation can continue with an offline founder or minority of moderators.

Front Page discovers emerging conversations and established communities, while background exploration continues through existing node mechanisms. A community can grow its governance capacity through voluntary promotions. People can unsubscribe or stop maintaining their community relationships, including as annual administrative reviews prompt them to reconsider their involvement. Annual review does not require a vote to remain subscribed. If nobody remains related/subscribed or willing to govern and maintain a community, its organized activity goes idle rather than being centrally maintained. The tag itself is not owned and can remain in ordinary posts or be used in other communities. Existing author-owned posts and surviving mirrors can remain available. Distinguish an inactive community ID from the tag; exact inactivity evidence, expiry, vacancy handling, revival without identity hijacking, and historical retention need decisions.

## 8. Next design sessions

1. Organic formation, existing-community suggestions, overlapping same-tag groups and voluntary forks: inspect/reuse the graph machinery, agree on evidence and coordination, then design simulation gates.
2. Founding agreement and roles: permanent identity, founding record, initial governance, reader/writer roles, growth and succession.
3. Community trust, earned reader/writer membership and thread sponsorship: reuse existing vouches and machine protections without leaking private information or giving hosting governance rights.
4. Governance: annual rules review, founder confidence/disapproval and retention vote, eligibility, thresholds, three-moderator appeals and founder escalation, distributed records, conflicting decisions and recovery.
5. Thread and replication design: approvals, hosting, nested replies, moderation scope, offline operation and bounded synchronization.
6. Front Page product experience and testing: navigation, emerging and established communities, real-device journeys and hostile/scale simulations.

The sequence is a discussion aid, not final implementation stages. Continue the Bitsocial research before committing to a protocol; record useful ideas, component licensing and compatibility. Do not import its backend simply because it is open source. Once the design is agreed, revise Doc 16 and replace or substantially amend proposed ADR 0041 through the normal decision process. Independent testers are welcome but are not a prerequisite for development.
