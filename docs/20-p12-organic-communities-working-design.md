# P12 — Front Page: organic communities (working design)

**Status:** Working design baseline, 2026-11-28; consolidated 2026-11-29. Product direction and working rules agreed in discussion, with numerical starting values subject to tests and unresolved technical decisions explicitly marked. Not an accepted ADR, final protocol specification or authorization to implement. Intended to guide P12 scoping while the P11 backlog is being completed. The revised milestone order is in PR #337. This document explores a collective-governance alternative to the single-owner model proposed in [ADR 0041](decisions/0041-public-communities-and-stewards.md); it does not accept or supersede that ADR or the existing [Front Page plan](16-front-page-and-communities.md). Resolve the design questions below before revising either.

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

The working levels are Visitor (public reading outside membership), Subscriber, Reader, Writer, Moderator and Founder/Admin. The membership roles are cumulative: Founder inherits Moderator, Writer, Reader and Subscriber; Moderator inherits Writer and lower levels; Writer inherits Reader and Subscriber; Reader inherits Subscriber. Count each identity once in any applicable electorate or approval roster. See [Doc 22](22-p12-2-community-identity-and-founding-agreement.md) for the initial roles and founding bootstrap. Public reading is open to visitors without earned membership. A recognized reader earns membership through sharing and hosting community content, analogous to nodes earning standing through network work. A writer contributes original posts and can earn writer standing through replies and sharing, with a route for a newcomer to propose a starter through a moderator or sponsor (section 6). Readers and writers are distinct participation roles; readers drive delivery demand, writers drive discussion and moderation demand. Hosting/mirroring is also a capability; it does not by itself grant governance votes or moderation authority.

### Subscription and continuing participation

A voluntary community subscription establishes a relationship and authorizes the node to contribute to that community, with the hosting responsibility made clear to its owner. Introduce Subscriber as the stage before earned Reader standing. Adapt follower-style synchronization, prefetching, bounded verified hosting and serving other members. The always-on home node continues doing useful work when its owner is not using the app, including when the owner is away. Membership is maintained by ongoing node work, not frequent app interaction; a deliberate unsubscribe is distinct from an unexpected hardware/network failure. Define limits, work windows, expiry, recovery and fair opportunities when demand is low. There is no arbitrary cap on memberships merely because a person belongs to many communities; contribution and resource bounds matter.

Do not confuse community subscription hosting with private viewing. [ADR 0020](decisions/0020-sharing-media-you-open.md)'s proposed 48-hour sharing of opened media was superseded by [ADR 0025](decisions/0025-shared-posts-are-found-and-hosted.md) before implementation. [ADR 0024](decisions/0024-watching-found-posts-without-your-identity.md) keeps viewed stranger content private. Community replication should be independent of what the owner personally opens or reads, within their authorized subscription settings. No publishing individual reading histories.

### Layered standing and recognition

Adapt the existing network's layered approach ([ADR 0011](decisions/0011-measuring-peers.md), [ADR 0018](decisions/0018-earned-direct-connections.md)) rather than introduce a single transferable score.

| Stage | Working route |
| --- | --- |
| Visitor | Public reading, no membership required |
| Subscriber | Voluntary subscription and contribution opportunity |
| Reader | Useful, checked community work with two established members |
| Writer | Posts/replies/sharing and recognition by a moderator who shares or allows a thread starter |
| Moderator | Voluntary promotion from established participants |
| Founder/admin | Voluntary promotion from moderators and community approval; initial founders use the formation process |

Two-member recognition is the starting design for Reader standing; a moderator's recognition is needed to become a Writer. Two members must not be able to promote themselves to Writer merely by mutually sponsoring one another. The agreed starting requirement is at least two distinct established member vouchers backed by independently checked useful work for Reader standing; a moderator voucher is not required for Reader standing. Writer standing requires moderator recognition through approval or resharing of a thread starter in addition to the participation requirements. Sponsorship should reward useful contribution, not arbitrary paired signatures. Exact writer credit, qualification, work thresholds and role transitions need simulation and decisions.

Local trust and community-recognized standing are technically distinct. Existing peer records stay private and determine a node's own peer choices. For common governance eligibility, synchronize narrowly scoped signed attestations of earned standing, without exporting private peer records, individual downloads, reading histories or machine-to-person mappings. The same person should not receive multiple governance votes merely by operating more hardware; a profile or voucher does not cryptographically establish a unique human. Define an agreed eligible electorate for each election; a local reputation disagreement must not silently alter its result.

Agreed: Subscribers and Members are distinct. Established Readers, Writers, Moderators and Founders/admin are recognized members with equal general community voting rights, counted once per eligible recognized identity even if holding multiple roles. Moderation and founder permissions add responsibilities, not extra general votes. Visitors and unqualified Subscribers have no general governance vote. Specialized decisions have role-specific electorates (section 5).

### Voucher independence and continuing standing

Agreed working rules, adapting [ADR 0029](decisions/0029-vouchers-within-six-steps.md), [ADR 0018](decisions/0018-earned-direct-connections.md) and [ADR 0011](decisions/0011-measuring-peers.md):

- At most one counted membership voucher per issuing recognized identity, recipient and community. Repeated jobs strengthen that relationship, not the voucher count. The issuer must already hold recognized membership when issuing or renewing a voucher, and its node must have independently checked useful work. New subscribers cannot qualify each other in a circle; admission chains originate in already recognized membership, with the initial founding electorate/roster requiring a separate bootstrap rule.
- Treat distinct identities and independent established paths, history of actual work and contribution on separate days as the starting defense against circular self-qualification. Distinct keys alone are not evidence of distinct humans. Rely initially on the cost of earning network and community standing, rather than introduce arbitrary gatekeeping or intrusive identity checks. Test whether coordinated established members can cheaply manufacture a voting bloc, especially in small or valuable communities. Relationship age, path constraints and sponsorship limits are possible protections to measure, not fixed quotas or requirements beyond the agreed baseline.
- Start with 30-day voucher validity, renewal around day 20, a rolling 30-day work window, a 14-day half-life for local work reputation, and qualification work on at least three separate days as the inherited starting values to test. A membership renewal requires continuing verified useful participation, not merely an old reshare still existing. Exact thresholds and how local fading is translated into a signed renewal remain to be specified. Provide opportunities for useful checked work in quiet communities; no artificial traffic solely to maintain standing. Always-on nodes do the work without recurring owner interaction; temporary failures are not intentional departures.
- An honestly issued valid voucher does not become invalid merely because its issuer later loses membership. It remains valid until its original expiry, but the former member cannot renew it until they qualify again. Keep independent relationships developing so a longstanding member is not dependent forever on their first two vouchers. This prevents ordinary expiry from cascading through the community. Forgery, key compromise and other invalid-at-issuance cases are distinct from ordinary loss of standing; specify revocation and dispute treatment separately.

### Self-maintaining membership ledger

The membership register is derived automatically from synchronized signed evidence of admission, renewals, expiry, role promotions and departures, rather than a founder-maintained allowlist. A subscriber with sufficient valid Reader evidence becomes a member without a founder or moderator approving the admission. Other nodes verify the evidence against community rules. Writer and higher role recognition still requires the appropriate role-specific evidence/approval.

A community-scoped voucher could include community ID, issuer, subject, qualification kind, issuance time, expiry, renewal reference and signature; these are candidate fields, not a wire format. Check the issuer's eligibility at issuance using the relevant historical state. Define canonical record ordering, replacement/deduplication, equivocation handling, policy versions, agreed evaluation time, unsubscribe/rejoin, key rotation/revocation, retention/compaction and how to fetch missing evidence. Keep ordinary membership eventually consistent: replicas with the same valid records, rules and reference time should derive the same state; incomplete views must not be presented as final. No global blockchain or community-wide vote on every admission or renewal.

For each election, fix an agreed membership snapshot at its eligibility cutoff, with roles appropriate to the question. Nodes must verify and agree on the electorate before minting the election entitlements. Subsequent admission, renewal, expiry, unsubscribe or promotion does not silently change that election's electorate. Specify emergency compromise handling separately. Do not use uncoordinated local clocks or incomplete local reputation snapshots to determine the final electorate. Snapshot agreement, late evidence, clock skew, missing records and conflicting histories need a defined protocol.

Founders/admin collectively establish rules and governance, but do not permanently own the community. A new community begins with at least three founders; the founder roster is always an odd number. Nodes identify suitable candidates using history of tag/thread participation, independent relationships, original contributions, reliable hosting and participant trust. Candidates voluntarily accept and receive approval from the emerging community. First use of a tag does not confer authority. The founding proposal contains the proposed founders, name, rules and governance; collective agreement establishes the durable community identity and distributed hosting. Moderators approve and regulate threads and their nodes maintain/mirror discussions. Authority belongs to an accountable identity, not irreplaceable hardware. Moderators can be promoted from established participants; founders can be promoted from moderators. Nodes can identify need and suggest candidates; people consent, and the community grants authority. Exact initial electorate, approval rules and founding record, how to handle temporary vacancies without invalidating an existing community, and transitions between odd-sized founder rosters remain open.

Require moderation capacity to grow as the community grows. Consider active readers and writers separately, thread/reply volume, workload and actual hosting availability rather than raw audience size alone. The capacity ratios, minimum moderator roster, promotion/demotion procedures and exact specialized electorates are not decided. No one obtains extra votes by operating multiple nodes. A reader's private viewing history is not evidence to be published for governance.

## 5. Founder confidence: disapproval first, confirmation second

The direction agreed is a periodic, low-burden negative-confidence review (annual or twice yearly remains open). Members need not cast routine approval votes in every community.

- A founder continues by default if nobody votes or nobody disapproves.
- When disapproval reaches the as-yet-undecided trigger, it starts a removal process, not an immediate removal. This avoids removing someone simply because members experiment with a disapprove button.
- Notify eligible community members that the founder is facing removal and give them a defined opportunity to affirmatively approve the founder's continuation.
- Resolve the challenge after that opportunity under a verifiable rule. The default of continued service applies to the unchallenged routine review; the effect of silence during a triggered confirmation period remains to be decided.
- Open questions: trigger (including whether an initial individual objection alone triggers notice), specialized eligibility details and privacy, confirmation window, retention threshold and denominator, duplicate/withdrawn ballots, outcome if nobody responds after a challenge, early challenges, repeated abusive challenges, notification delivery to offline nodes, distributed certification of results, staggered terms, and loss of authority when a term ends.

The initial working collective approval threshold discussed is two-thirds. Do not automatically apply that to the disapproval trigger or founder retention vote. The original electoral design recovered below provides a separate ledger-validation threshold of 85%. Quorum and the denominators for specific governance actions remain unresolved. The two-thirds threshold is the working starting value for founder and moderator rule approval as well as thread admission; the 85% electoral validation and two-thirds decision rule must be specified separately from automatic thread approvals and routine disapproval reviews.

### Community elections: anonymous ballots, public validation

Source: maintainer's recovered **The Vote** from `the.governance.page`, WordPress page 655, backup dated 2024-03-19 (recovered Markdown `Governance-The-Vote.md`, 2026-11-29). This section paraphrases the electoral mechanism, not the unrelated governance website. It is the working foundation for P12 elections, not an accepted cryptographic protocol.

The original design separates two actions: the member anonymously casts a ballot, then publicly attests that their own ballot appears correctly on the shared ledger. The voter receives a private receipt/reference to locate their ballot; everyone can see the choice on the ledger, but should not be able to link the record to the member. Validation must not reveal the private association between the voter and the ballot.

Use the original coin/wallet analogy: one election-scoped coin for every eligible voter; one destination wallet for each available choice; a new coin entitlement and ledger for each election. Coins represent voting rights only, not money, transferable assets, mining or financial balances. No global cryptocurrency or global blockchain is required. Investigate a community-scoped replicated ledger and existing reviewed cryptographic mechanisms before choosing an implementation.

### Electorates and administration

| Matter | Working electorate / authority |
| --- | --- |
| Initial community formation and founder selection | Eligible founding participants; bootstrap criteria to settle |
| Rule proposal | Founders collectively, two-thirds working threshold |
| Rule acceptance and implementation | Moderators, two-thirds working threshold |
| Annual rule review, founder confidence/removal, founder promotion | All eligible recognized members |
| Moderator promotion | Electorate and procedure unresolved |
| Moderation appeal | Panel of three moderators, then founders/admin on escalation |

Founders collectively establish ordinary election parameters and authorize exactly one anonymous voting entitlement per eligible member from the fixed membership snapshot; they create the election ledger. No individual founder can mint extra voting entitlements or decide the result. Community nodes independently verify the authorization and count, replicate the ledger, and verify the outcome. The member's own node generates its anonymous electoral identity/credential. Mandatory annual reviews and properly triggered leadership challenges must not depend on fresh discretionary permission from the people subject to review. The agreed direction is a protocol-defined route to initialize these elections even if founders refuse; who authorizes or performs anonymous issuance in that case, and how conflicts are resolved, remain technical blockers rather than assumed capabilities.

Working process:
1. Agree on a fixed eligible electorate from the membership ledger snapshot, election ID, choices, opening/closing rules and decision criteria before ballots are issued. Founders normally authorize one entitlement for each eligible member and the new ledger; verify a canonical eligibility commitment and issuance authorization. Do not rely on each replica's differing local reputation snapshot.
2. Each eligible member may cast one anonymous ballot (spend their one election entitlement). Nodes distribute the public records; a private receipt lets the voter find and check their own ballot.
3. Agree on a candidate closed ledger and its content hash. All members' participating nodes may replicate and audit it; founders/moderators must not exclusively control elections about their own authority.
4. In the separate public validation phase, eligible voters attest that their own ballot is correctly included in the same candidate ledger. Each distinct validator counts once; validation is not a vote for the winning choice. Technical proposal: sign an election ID, electorate commitment and exact ledger hash without linking the public signer to a ballot identifier. A node may assist with checking; do not substitute a generic automatic ledger check or an abstainer's audit for a voter's own ballot confirmation. Whether a node can automatically attest on explicit prior authorization and how abstention is treated remain open.
5. The recovered design uses **85% validation and a two-thirds electoral majority** to qualify a decision. The purpose is to tolerate some uncertainty while still demonstrating a true majority. Establish exact denominators, rounding and a conservative contested-ballot calculation before certification. A result is effective only after its evidence is independently verified; a failed or inconclusive election makes no governance change.
6. If the election contains more admitted votes than eligible voters, invalidate it: no decision; investigate and resolve the source of the excess before rerunning with new election-specific entitlements. An arbitrary flood of unadmitted messages must not itself be enough to invalidate an election. The user wants fraud exposed and resolved rather than allowing a suspect election to decide anything. Establish a fair dispute and evidence process; do not assume an anonymous ballot can identify its caster or that an unvalidated ballot proves wrongdoing.

**Original worked example and exact arithmetic.** For 100 voters, the original page illustrates 66 votes for B, 85 distinct voters validating, and 15 records potentially contested. Treating every unconfirmed record as favourable to B leaves 51 votes, still a majority of the full 100. With an exact at-least-two-thirds threshold, 67 votes are required, leaving 52 in that example. This is subtraction of the worst-case disputed records, not multiplication of the thresholds. The bound only applies if each confirmation covers one distinct genuine ballot and the number of potentially bad records is actually bounded. It cannot by itself prove a ledger is legitimate, account for arbitrary false confirmations, or safely handle every turnout scenario. In the original illustration the full electorate casts a ballot; an election with abstentions, multiple choices or a changed ledger needs explicit denominator and contest rules.

**Technical questions before implementation:** how to agree on a single electorate and ledger snapshot despite offline nodes or conflicting histories; how to authorize one anonymous ballot per eligible identity and prevent forged/duplicate entitlement (a count alone misses fraud below the electorate size); how to keep vote privacy including from issuers and network timing; how to bind public validation to a distinct correct ballot without exposing the link; how to handle a changed vote, private receipt, contested record, nonvalidation, abstention and coercion; whether validations can be withdrawn and how a corrected ledger is revalidated; how to resolve conflicting certificates and suppress repeated invalidation attacks without relying on administrators. Investigate established anonymous credentials/blind signatures or group membership proofs with election-scoped nullifiers, not home-grown cryptography. No particular mechanism is approved.

Test honest elections with partial turnout; malicious extra ballots both above and below the eligible count; replay and double-spending; missing/misrecorded ballots; dishonest validators and administrators; split ledger views, late or offline nodes; invalidation/retry, and contested-vote cases where a majority survives and where it does not. Include removal of a founder who refuses to cooperate. Do not treat a public validation as revealing an approval/disapproval preference.

### Rules and annual community review

Founders/admin develop community rules collectively and propose them to the moderators for acceptance. Once accepted through the eventual governance procedure, rules are subject to annual community approval/review. If nobody votes, the rules remain unchanged. Use the same two-stage disapproval and confirmation approach discussed for founders: a challenge triggers notice and an opportunity to approve retaining the rules, rather than immediate change. Two-thirds is the agreed working starting threshold for founder agreement and moderator acceptance; annual community review is open to recognized members. Exact denominators, challenge triggers, confirmation rule and what happens to challenged rules if not retained remain open. Separate ordinary rule amendments from an annual review; do not require every member to approve routine administration. Annual rules review is agreed; founder review frequency (annual or twice yearly) remains open.

### Moderation appeals

A member can challenge a moderator action and obtain review by a panel of three moderators, then escalate to the founders/admin collectively. Review is community-scoped, not a network-wide appeal authority. Agreed safeguards: exclude the original deciding moderator and conflicted panel members from the independent review panel; provide a fallback for communities unable to supply three impartial moderators. Define that fallback, panel selection, decision threshold, escalation procedure, timelines and privacy for appeal evidence. No specific panel vote rule or appeal outcome has been decided.

## 6. Thread starters and replies

A thread starter intended for an established community identifies that community. Moderators' nodes approve and host/mirror the starter before it propagates as an accepted community thread. Begin the design with a two-thirds moderator approval threshold, rather than unanimity; exact roster, approval denominator, availability proof and handling of offline moderators remain to be specified. A pending thread is still the author's ordinary post where applicable, not necessarily admitted to the community.

### Automatic admission and approval synchronization

The submitting node sends the starter to a moderator node with which it has a relationship, rather than contacting the entire roster. Pending starters synchronize within the moderation scope (section 7). Each eligible moderator's node evaluates independently against recognized standing, sponsorship, applicable community rules and current disciplinary restrictions, and signs its own approval if qualified. When two-thirds of the applicable moderator roster have approved, the starter becomes eligible for community-wide distribution and hosting (21 of 31 moderators in the illustrative fixed-roster example). Bind approvals to the same community, starter, rule version and roster; determine exact cutoff, rounding, stale approvals, conflicting decisions and availability requirements before implementation.

An established writer normally qualifies through automated evaluation; a sponsored reader may qualify under the sponsorship rules; a new subscriber needs moderator recognition. Human intervention is for exceptions and challenges, not for individually endorsing every post. Approval establishes permission to participate, not endorsement of the content. A moderator's approval or sponsorship recognition for writer qualification is distinct from the collective threshold for admitting a thread. Automatic approval must not be represented as a human opinion, and reputation alone cannot guarantee that content complies with every rule.

Replies and nested replies inherit the community tag/context automatically. A signed community/thread/root/parent reference is the working model; a visible tag alone cannot prove admission. Preserve author ownership and separate community removal from author deletion. Clarify cross-posting, creator-controlled threads under [ADR 0028](decisions/0028-replies-let-in-by-the-creator.md), moderation disagreements, and recovery when approvals conflict.

Replies should not require every moderator to manually approve every contribution. Nodes should handle most moderation/admission work automatically by considering community-specific relationships and standing of the posting profile/node under community rules. Reuse the existing network reputation protocol as the starting point for community-scoped reputation, with separate context and independently checked evidence. A person or machine can be trusted in OSP or in a specific community without automatically becoming trusted everywhere. Keep social authority separate from machine work.

A new profile can request a moderator to allow its thread starter, or earn writer standing through replies and sharing. An established writer can vouch for/sponsor a proposed thread, enabling a newcomer to build relationships and reputation; both can earn community reputation from successful sponsorship. Sponsorship is not itself a moderator vote or automatic acceptance; how it contributes to automated approval, when reputation is credited, evidence of independent useful work, expiry, collusion, spam, limits and accountability for bad sponsorship remain design questions. Do not credit simply signing arbitrary mutual sponsorships without resolving abuse risks. [ADR 0029](decisions/0029-vouchers-within-six-steps.md) and existing machine-reputation decisions are starting points; define how the scoped records relate to them.

### Post-publication moderation and disciplinary restrictions

Agreed: one authorized moderator can temporarily hide a thread within the community; permanent removal from that community requires collective moderator approval. A member may challenge the action through the three-moderator appeal panel and then founders/admin. The author retains ownership of their original signed post; hiding or removing a placement is not deletion of the author's content. Define temporary hide duration, propagation, restoration, evidence visibility, collective threshold and conflicting/expired actions.

Keep disciplinary records separate from earned reputation. Reputation establishes sustained, independently checked work and genuine relationships; it is not a measure of agreement with administrators or a guarantee of one unique human. A discussion-rule violation may justify a community-scoped restriction (for example, on posting), but does not erase legitimate machine, social or community work, or automatically affect wider OSP standing. Maintain separate recognized role/authority records. Decide whether any disciplinary sanction may affect membership or voting eligibility, with safeguards against electorate manipulation; no automatic disenfranchisement from a moderator's hide action. Bad data, forged work or compromised credentials are distinct integrity issues handled under the appropriate reputation/security rules.

## 7. Replication, growth and fading

The community group distributes and synchronizes among its own nodes, starting with founders/admin and moderators maintaining and mirroring threads. Member nodes share and host community content as part of earned participation; other willing nodes may replicate within their limits. Reuse existing follower-style synchronization, swarm-specific partners and verified work, existing OSP media transport and independent storage holds. Use distributed partial replication, scarcity-first community retention and randomized staggered retirement with fresh availability checks where practical. One owner-defined community storage budget is allocated automatically across communities, with optional advanced limits or priorities. Founders maintain essential governance records and inherit moderator responsibilities; moderators maintain thread/moderation records and a portion of media; subscribers and other members host portions within their resources. See [Doc 23](23-p12-3-subscriptions-synchronization-and-hosting.md) for scope permissions, consent, fair allocation, withdrawal, recovery and test gates. Approval evidence and verified availability are separate. No mandatory project-operated community server. Decide how signed approvals, replies, moderation and elections synchronize and converge when nodes disagree, go offline or return with stale data. Test whether normal operation can continue with an offline founder or minority of moderators.

### Logical synchronization scopes

Reuse OSP transports and synchronization: these are permissioned record scopes within one community network, not separate physical networks or a required hierarchy of connections. A node may participate in several scopes according to its roles.

| Scope | Participants | Typical records |
| --- | --- | --- |
| Administration | Founders/admin | Rule proposals, administrative decisions, escalated appeals; private deliberations |
| Moderation | Founders and moderators | Pending starters, approvals, moderation actions and appeals |
| Membership | Recognized members | Scoped membership vouchers, standing, promotions, electoral ledger records |
| Content | Subscribers and members | Accepted threads, replies, updates, hosting information |
| Discovery | Wider OSP network | Public descriptions and discoverable content |

Finalized governance decisions and the evidence required to verify them must reach members, not remain exclusively in the administration scope. Public electoral ledger visibility and necessary verification data must be reconciled with member privacy, anonymous ballots and private administrative/appeal information. Define record-specific read/write/relay permissions, bootstrap and access for prospective members to obtain membership evidence, role changes, subscription/unsubscription, revocation, storage limits and catch-up. Do not expose private records merely because an authorized node also participates in a wider scope. Authority to synchronize is not automatically authority to issue or approve a record.

Front Page discovers emerging conversations and established communities, while background exploration continues through existing node mechanisms. A community can grow its governance capacity through voluntary promotions. People can unsubscribe or stop maintaining their community relationships, including as annual administrative reviews prompt them to reconsider their involvement. Annual review does not require a vote to remain subscribed. If nobody remains related/subscribed or willing to govern and maintain a community, its organized activity goes idle rather than being centrally maintained. The tag itself is not owned and can remain in ordinary posts or be used in other communities. Existing author-owned posts and surviving mirrors can remain available. Distinguish an inactive community ID from the tag; exact inactivity evidence, expiry, vacancy handling, revival without identity hijacking, and historical retention need decisions.

## 8. Technical design map (proposed)

Keep local detection separate from community agreement. Keep community lifecycle, member standing and thread admission separate state machines; a graph cluster or a reputation change must not automatically confer governance authority. Candidate signed records include a founding agreement, versioned rules, scoped membership recognition, placement and approval, sponsorship, moderation and appeal, election definition, anonymous ballot, public validation and certified result. A subscription need not be a globally published record; preserve privacy and disclose only what is required to participate. Reuse existing signed objects, storage and synchronization where possible. These are functional concepts, not finalized record names, schemas or message types.

Provisional technical parts: P12.1 tag parsing/discovery/formation; P12.2 community identity and shared governance state; P12.3 subscriptions, sync and hosting; P12.4 layered standing and sponsorship; P12.5 thread admission and nested replies; P12.6 elections and leadership/rule review; P12.7 moderation and appeals; P12.8 Front Page app; P12.9 division, dormancy and recovery; P12.10 simulation, hostile testing and real-node validation. Validate dependencies and scope before turning these into an implementation sequence.

### Scoped P12 specifications

Each P12 step receives its own scoped specification after its substeps have been discussed and agreed. Doc 20 remains the master design reference; scoped documents specify boundaries, requirements, dependencies and completion gates. Agreement on a scope is not evidence of implementation or passing tests.

| Step | Scoped specification | Design status |
| --- | --- | --- |
| P12.1 | [Doc 21 — Community discovery and organic formation](21-p12-1-discovery-and-organic-formation.md) | A–F agreed; implementation details and measured gates remain |
| P12.2 | [Doc 22 — Community identity and founding agreement](22-p12-2-community-identity-and-founding-agreement.md) | A–F agreed; election integration and exact selection/verification details remain |
| P12.3 | [Doc 23 — Subscriptions, synchronization and hosting](23-p12-3-subscriptions-synchronization-and-hosting.md) | A–G agreed; dependency integration, exact algorithms and measured gates remain |
| P12.4–P12.10 | To be documented individually as their substeps are agreed | Pending |

## 9. Design baseline and remaining gates

Agreed product/technical direction: organic discovery and voluntary formation/forks; at least three odd-numbered founders; earned subscriber-to-member progression and continuing standing; layered community vouchers with expiry and independent work; self-maintaining membership register and fixed election snapshot; role-specific electorates and founder-administered ordinary elections; anonymous voting/public validation; logical synchronization scopes; automated two-thirds thread admission; community-scoped reversible moderation and appeals; discipline separate from reputation; natural dormancy.

Before implementation, resolve the following (not an instruction to build):
- Formation bootstrap and candidate/electorate agreement, permanent identity, initial rules and odd-roster changes during vacancies; promotion/recall details.
- Canonical membership evidence, issuer qualification, clock/cutoff semantics, expiry and conflict resolution, privacy-preserving exchange, low-demand work, collusion/scale tests.
- Election snapshot agreement, threshold/denominator/abstention semantics, anonymous one-use entitlement issuance, ballot verification and public validation, ledger finality and mandatory elections when administrators refuse. Prototype and review cryptography before product integration.
- Record schemas, policy versions, scope authorization, sync and resource bounds, approval certificates, replication, stale/offline behavior, nested thread rules, moderator appeal fallback, temporary hides and restoration. Define disciplinary authority separately from contribution evidence.
- Front Page UX (join/leave, discovery, emerging/established/forked communities, roles, pending thread states, notices and elections), phone-node API, privacy disclosures and accessibility.
- Simulation and real-node gates with normal small and large communities, dishonest peers, low demand, churn, conflicting state, offline administrators, and privacy and resource assertions. Review Bitsocial designs and licensing before deciding reuse.

The baseline is detailed enough to plan scoped technical work, not to claim security, convergence or protocol completion. Use later decisions to revise Doc 16 and ADR 0041 explicitly; do not silently replace accepted OSP privacy or reputation rules.

## 10. Next design sessions

1. P12.1 organic formation, existing-community suggestions, overlapping same-tag groups and voluntary forks: scope agreed and recorded in [Doc 21](21-p12-1-discovery-and-organic-formation.md); implementation details and measured gates remain.
2. P12.2 founding agreement and roles: scope agreed and recorded in [Doc 22](22-p12-2-community-identity-and-founding-agreement.md); initial electorate, standard template, permanent identity, cumulative roles and atomic activation; exact protocol and secure founding election integration remain. P12.3 subscriptions, synchronization and hosting is now scoped in [Doc 23](23-p12-3-subscriptions-synchronization-and-hosting.md). Next scoped session: P12.4 layered standing and sponsorship.
3. Community trust, earned reader/writer membership and thread sponsorship: reuse existing vouches and machine protections without leaking private information or giving hosting governance rights.
4. Governance: adapt the recovered anonymous-vote/public-validation ledger, settle the electorate, 85% validation and two-thirds result rules, annual rules review, founder confidence and retention, three-moderator appeals and founder escalation, conflicting decisions and recovery.
5. Thread and replication design: approvals, hosting, nested replies, moderation scope, offline operation and bounded synchronization.
6. Front Page product experience and testing: navigation, emerging and established communities, real-device journeys and hostile/scale simulations.

The sequence is a discussion aid, not final implementation stages. Continue the Bitsocial research before committing to a protocol; record useful ideas, component licensing and compatibility. Do not import its backend simply because it is open source. Once the design is agreed, revise Doc 16 and replace or substantially amend proposed ADR 0041 through the normal decision process. Independent testers are welcome but are not a prerequisite for development.
