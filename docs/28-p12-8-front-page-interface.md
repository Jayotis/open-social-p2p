# P12.8 — Front Page interface

**Status:** A–I scoped design agreed in maintainer discussion, 2026-11-29. Approved for building 2026-11-29, in the order of [Doc 42](42-p12-build-plan.md); not yet implemented. Parent [Doc 20](20-p12-organic-communities-working-design.md). Depends on P12.1–P12.7 ([Docs 21–27](20-p12-organic-communities-working-design.md#scoped-p12-specifications)); P12.9 supplies recovery and P12.10 integrated validation. Navigation direction has since been explicitly recorded in the 2026-11-29 staged revision of ADR 0031; it is built with each stage of [Doc 42](42-p12-build-plan.md).

**Technical dependency:** [Doc 38](38-p12-technical-moderation-discipline-and-appeals.md) defines the agreed moderation and appeal architecture, including automatic hide expiry, scoped restrictions, enforceable appeal decisions and continued appeal access after exclusion. UI presents verified node state and captures intent, not independent authority.

**Technical follow-up:** [Doc 39](39-p12-technical-front-page-interface.md) records decisions 61–70, including local indexed feeds, event-driven updates, bounded offline caching and durable queued intent, unified composer, progressive reply loading, shared permissions, election UI, Activity and automatic resource allocation. Exact app–node contracts and physical-device performance gates remain open.

## Objective and responsibilities

OSP should feel like a social media application that happens to be decentralized, not a decentralized system that happens to provide social media. People discover and participate in public communities without needing to understand cryptographic proofs, distributed ledgers, replication or reputation algorithms. Preserve [Doc 15](15-feature-responsibility-model.md): Flutter presents state and captures intent; the person's home node owns durable community state, checks authority, signs records, synchronizes and performs background work. The app does not contact community peers/indexes directly or decide protocol validity. Ordinary screens use plain words; Advanced exposes useful independently verifiable details without disclosing private credentials or reading history.

[Doc 16](16-front-page-and-communities.md) and proposed [ADR 0041](decisions/0041-public-communities-and-stewards.md) describe an older single-owner prototype. They need explicit revision through the decision process once P12 design is complete; do not silently implement the older model or supersede accepted ADRs with this scope. This specification describes the collective-governance experience, not a new protocol or visual mockup approval.

## P12.8A — Navigation and Front Page layout

Agreed destination order and purpose:

| Primary destination | Purpose |
| --- | --- |
| Home | Personal social feed and relationships |
| Front Page | Public communities and discussions |
| Media | Media/video discovery (P13 scope) |
| Universe | Explore people and social connections |
| You | Profile, settings and home-node management |

Front Page and Media are distinct primary navigation buttons, not modes buried inside Home. This confirms the maintainer's earlier navigation intent. [ADR 0031](decisions/0031-app-shell-home-universe-you.md) currently records Home · Universe · You; formally revise the shell decision during P12 consolidation before implementation. Retain shared Post and Activity entry points, accessible search, plain-language principles and existing first-run journey unless explicitly revised. P13 determines the Media experience; no premature Media implementation or empty destination required by P12. Exact adaptive layout and integration timing remain to specify.

Front Page has three views:
- **Joined:** discussions from subscribed communities, including those where the person has not yet earned Reader standing.
- **New:** recently discovered eligible community discussions, chronologically ordered from the node's available records, subject to moderation and personal filters. *It waits for stage 9 (the maintainer, 2027-01-01): until communities can be found, it would repeat Joined.*
- **Discover:** established communities and emerging groups found by the home node; search and exploration, not a popularity ranking of posts.

Cards identify community, author, original content and available discussion information. Open exact community placement rather than conflate independent discussions. Show counts/freshness honestly; the node is not a complete global index. No Hot/Top rankings or Like-based ranking introduced; [ADR 0038](decisions/0038-likes-and-activity.md) remains unchanged. Preserve current ordinary Home and Universe behavior.

**Gate:** all intended destinations and shared actions reachable; Joined/New/Discover distinct; no unapproved ranking or network disclosure.

## P12.8B — Community discovery and emerging communities

Discover evolves as the home node explores, even when the phone app is closed. Show suggested established communities (relevant interests and existing relationships), emerging groups and recently discovered communities. Manual search by name/tag remains available; return distinct community identities even if names/tags overlap. Explain suggestions in plain local terms (e.g. people you know participate), without exposing private follows, reading activity or trust paths. Suggestions are not membership or endorsements. No central exhaustive directory or global count implied.

An emerging group is visibly distinct from an established community: existing conversations and related people, no formal membership, leadership or community rules yet. Let people explore ordinary available conversations, explicitly express interest and volunteer for formation; never infer consent from viewing, follows or tag use. Prefer suggesting suitable established communities before formation, without giving them ownership of a subject/tag. Nodes assist opted-in coordination and formation per [Doc 21](21-p12-1-discovery-and-organic-formation.md) and [Doc 22](22-p12-2-community-identity-and-founding-agreement.md). Show tentative proposal, consent/candidate/approval state and pending activation where applicable; no community claimed established until founding proof is complete and verified. Voluntary forks remain distinct. [Doc 29](29-p12-9-community-division-dormancy-and-recovery.md) adds locally discovered related communities without hierarchy, potentially inactive historical communities with honest freshness labels, and deliberate revival interest distinct from new formation. Show limited governance and recovery status without suggesting an automatic takeover or guaranteed historical availability.

**Gate:** background discovery populates the app from real node events; private reading remains private; search distinguishes same-tag identities; emerging interest/volunteering and founding approval are deliberate.

## P12.8C — Community page, subscription and membership

A public community page has name/icon, tag, description/purpose, available counts and freshness, subscription action and discussions. Sections: Discussions, About, Rules (current and previous versions), Governance (leadership, elections and decisions), subscription settings (status, resources and unsubscribe). Opening a public community does not automatically subscribe or disclose a stable public reading identity. Clearly distinguish public Visitor, Subscriber and recognized membership. Show known counts rather than pretend global completeness.

Before Subscribe, explain that the owner's node will contribute bounded hosting/synchronization resources as described in [Doc 23](23-p12-3-subscriptions-synchronization-and-hosting.md). Explicit consent, clear unsubscribe and consequences; no automatic membership from browsing. Do not require separate manual requests for automatic Reader qualification. Show unobtrusive progress:
- Subscriber: read, reply and contribute resources; sponsored starters available.
- Reader: recognized member, with voting rights; node earns and maintains qualification automatically.
- Writer: recognized publishing/sponsorship privileges based on social contribution and moderator recognition, not technical work alone.
- Moderator and Founder: voluntary responsibilities granted through the defined governance process.

Show actual qualification/authority state, pending or incomplete evidence and loss/restoration when relevant. Notify once on earned membership; routine renewal stays silent. Explain targeted disciplinary restrictions separately from legitimate earned standing. Do not expose raw private work history, voucher partners or reputation points as a leaderboard. Membership is visible, not gamified; no artificial work incentives. Avoid prominent leadership badges beside ordinary contributions; show role where acting in an official capacity and provide the governance roster. Count inherited roles once. Founder vacancies, suspension, departure and recovery follow Docs 24/26 and P12.9, not visual assumptions.

**Gate:** browse without subscribe; deliberate subscription, automatic Reader recognition, clear Writer/leadership privileges, unsubscribe and accurate private status without scoreboards.

## P12.8D — Unified publishing and sponsorship

Use the ordinary OSP composer, including the existing supported attachment/media capabilities. Add optional community publishing destinations. Tags can suggest communities but never create placements by themselves. Author selects exact community IDs; show eligibility per destination (eligible independently, sponsorship/moderator authorization required, restricted, missing proof). Each placement is explicit and independent, references the same author-owned signed post, and does not duplicate media bytes or import ordinary replies. Existing author-owned posts can be explicitly placed later. Do not require all selected placements to succeed before showing the status of the others.

For Subscriber/Reader starters, integrated sponsorship flow suggests eligible Writers or moderators (existing relationships where appropriate). Author explicitly requests review of the proposed contribution; do not automatically disclose drafts to suggested sponsors or broadcast a request to every Writer. Sponsor sees exact proposed post/community/author and understands the specific accountability; may accept or decline. Scoped authorization binds exact content, author and community, and cannot be reused for a modified or different contribution. The node verifies authorization and current eligibility under Doc 25; no subsequent collective moderator preapproval or mandatory moderator mirroring. Sponsorship does not transfer authorship or affect unrelated conduct. Define request privacy, retries, expiration, withdrawal and edited drafts during technical design.

Present meaningful per-placement states:

| State | Meaning |
| --- | --- |
| Draft | Not published |
| Awaiting sponsorship | Specific request pending |
| Publishing | Node processing/distributing an authorized placement |
| Published | Node has verified publication state; not a promise every peer has it |
| Temporarily hidden | Community review pending, with reason/expiry where applicable |
| Removed | Authorized community removal applied |

Also distinguish declined/expired authorization, missing evidence, retryable failure and withdrawn/deleted content. Preserve durable drafts, requests and pending actions across reconnects; never silently repost or publish to a different community. Exact draft storage and publish sequencing (ordinary post vs placements) to settle in app/API design.

**Gate:** one composer, multiple independent placements, reuse existing post, consent for each destination, scoped sponsor review, clear per-destination states and idempotent retries.

## P12.8E — Thread and nested reply interface

Retain familiar OSP original post appearance and provide collapsible nested discussion branches. Show author, text, supported media for root, community context, reply count based on available records and existing compatible interaction actions. Community reply attachment limits remain a protocol decision in Doc 25; do not infer media replies or change ordinary ADR 0028 replies from the composer design.

Collapse/expand individual branches; cap visual indentation rather than conversational depth. Deep branches open in their own view with context/back navigation. Load older replies progressively; virtualize large lists and avoid rendering thousands simultaneously. Support jump to exact reply from notification and direct share link identifying its community/thread/contribution. Opening links respects private viewing; no automatic subscription or new hosting from personal reading. Exact link formats and compatibility need design.

Ordering choices: Newest/Oldest order sibling replies by agreed chronology (deterministic tie-break); Unread surfaces branches containing unread contributions using private local reading state. Do not flatten parent/child relationships or use Likes to rank. Define unread semantics and navigation without publishing reading history. Distinguish missing/loading parent, author-deleted placeholder, community-hidden/removed contribution and personal local filter. Preserve independent descendants; root deletion need not close community discussion. Closed thread shows reason/state and disables new replies; follow Doc 25/27 for authority. Visitors can read but must subscribe to reply; eligibility and restrictions explained before attempting actions.

**Gate:** navigate wide/deep and incomplete threads smoothly, restore branch state, direct links land correctly, cross-community discussions stay independent, no leak of private reading history or resurrection of deleted content.

## P12.8F — Elections, rules and governance

Governance section exposes leadership (founder seats/vacancies, moderators and relevant authority status), active elections, rules and governance history, using the verified state from [Doc 26](26-p12-6-electoral-ledger-and-governance.md). Important decisions appear in Activity. Present relevant electorate eligibility, question/candidates, choices, time windows and status in plain language; ineligible viewers cannot vote. Ordinary users do not manage coins, wallets, keys or cryptographic proofs.

Ballot screen provides explicit unselected choices, deliberate cast confirmation and optional authorization for automatic validation if the owner's node subsequently checks the exact completed ledger and finds the ballot correctly recorded. No automatic vote or implicit authorization from opening a screen. Explain anonymity in normal operation without claiming immunity to all surveillance. Keep ballot ID/choice private to owner. Validation is shown under the member's profile name and says only that the ledger shows their vote correctly, never the choice (Doc 26, Correction 2026-11-30). Provide manual validation and a dispute if missing/misrecorded.

No running totals in the official app while voting open, including Advanced. The underlying eligible ledger is not sealed and may be independently inspected with other tools. At close present completed provisional totals, own ballot verification state, validation progress and dynamic required validations, then certified/failed/inconclusive result. For example 75 of 100 for retention, 80 named validations and 76 required validates the majority bound if all other checks satisfied. Do not present the arithmetic as proof of all integrity requirements. Clearly distinguish valid rejection, insufficient turnout/validation, unresolved disputes, invalid ledger and certified decision. Advanced after close exposes inspectable electoral records and verification evidence within authorized scope, never voter-to-ballot mappings or private investigations.

Members may register/withdraw anonymous disapproval of an individual founder, moderator or rule throughout the year. Explain that reaching the agreed threshold triggers a retention election, not automatic removal. Annual reviews, ongoing challenges, automatic vacancies and binding certified decisions follow Docs 26/27. Show nomination/acceptance, applicable approval and challenge states; exact multiple-candidate choices and disputed election recovery depend on remaining protocol decisions.

**Gate:** ordinary anonymous ballot, optional explicit validation authorization, own-ballot check/manual validation/dispute, no live tally, intelligible result, individual accountability and authorized advanced verification.

## P12.8G — Moderator and founder tools

Manage community appears for appropriately authorized leadership within each community, not a separate administration application. The interface is primarily a shared task queue; founders inherit Moderator tools under identical moderation limits and have additional applicable governance responsibilities. Node checks actual authority before signing regardless of visible controls. Never assume holding a leadership title means eligible for every case.

Queue includes reports/flags (grouped), temporary hides and deadlines, pending second/collective approvals, appeal assignments, Writer nominations, sponsorship requests and other unresolved tasks. Review view includes available relevant contribution/context, rule version, reports/evidence as authorized and response. Select rule/reason for formal action; dismiss/restoration, temporary hide, request second approval for permanent removal, request required approvals for proportionate restrictions. Show waiting approvals vs completed decision. Only eligible impartial reviewers can decide an appeal; disclose conflicts and recuse. Fallback and member-authorized exclusion require the established election procedure, not a button bypassing authority. Affected participants can see reasons, relevant evidence and reply/appeal via their own ordinary screens even after loss of role/membership as provided by Doc 27. Protect reporter identities and restricted investigations outside authorized scope.

Moderators can indicate they are reviewing an item to distribute workload; this is bounded temporary coordination, not exclusive ownership, an authority grant or a permanent case lock. Abandoned reviews become available; handle concurrent decisions and stale claims through protocol verification. Define lease/expiry and assignment details.

Founder tools: rule proposals and approvals, leadership appointments within scope, governance administration, escalated impartial appeals, community health. Health displays available node-derived observations: discussion availability, moderation backlog, unresolved appeals, authorized seats/vacancies and governance freshness; suggest capacity/candidates based on real workload, not rigid popularity ratios. No private peer-history export or claim of authoritative global metrics. Suggestions do not automatically appoint leadership.

**Gate:** role-specific management queue, valid approval and appeal flow, conflict exclusion, temporary coordination expiry, no authority bypass, no private evidence leakage and honest health indicators.

## P12.8H — Notifications, storage and background activity

Extend existing Activity experience ([ADR 0038](decisions/0038-likes-and-activity.md)) rather than make a separate mandatory inbox. User-configurable notification preferences per community, sensible grouping/deduplication, durable pending notices and priority for actions affecting the user. No notification spam for background success.

| Event | Default direction |
| --- | --- |
| Reply to your contribution; sponsorship request/acceptance | Normal notification |
| Membership earned | Notify once |
| Emerging community found | Periodic summary |
| Leadership nomination | Notify |
| Eligible election/validation or governance challenge needing attention | Governance notification |
| Moderation affecting you; appeal outcome | Priority |
| Routine membership renewal | Silent |
| Hosting and sync | Silent |

Exact frequency, delivery across devices, privacy of previews, notification preferences and offline recovery remain to specify. Governance/appeal obligations and deadlines must remain discoverable even if push notifications are muted or unavailable. Do not invent delivery guarantees.

Under You, show total owner-defined community storage budget and usage, automatic allocation by default, advanced optional per-community limits/priorities (Doc 23). Illustrative figures are not prescribed defaults. Account for shared bytes and independent holds without misleading double-counting; explain changes and insufficient resources honestly. No arbitrary cap on number of subscriptions. Enforce actual global resource bounds on node, not UI alone.

Private summary of measured node contributions, e.g. content delivered, communities supported/discovered, emerging groups identified and current sync state. No public leaderboard or reputation score. Show only actual known events/counters, not fictional totals or public work records. Background exploration, hosting, sync and membership renewal continue with phone closed; show connection and capacity issues when relevant, not constant technical diagnostics.

**Gate:** configurable meaningful notifications, no duplicate alerts on reconnect, automatic bounded resource management, accurate private activity, home node works while app closed.

## P12.8I — Accessibility, usability and validation

Plain-language everyday interface; advanced technical details only where requested. Support system text scaling, screen reader labels/order, light/dark theme, accessible contrast and touch targets; no reliance solely on color or icons for eligibility, status or errors. Test small phones and adaptive layouts, including five destinations, deep threads, ballots and long rules. Preserve drafts, navigation and pending actions across app closure/reconnect. Keep action confirmation proportionate; no hidden irreversible actions.

| Connectivity or state | Required user experience |
| --- | --- |
| Phone disconnected from home node | Distinct status, available permitted cached information, no claim new action reached node |
| Home node disconnected from wider network | Durable supported outgoing actions queued on node, with status/retry; no claim completed |
| Community sync incomplete | Available records plus freshness/coverage; not falsely empty |
| Historical replies unavailable | Explain incomplete history, retry when possible |
| Election evidence incomplete | Provisional/unverified, never certified |
| Leadership authority suspended/revoked | Explain unavailable administrative actions; node rejects unauthorized requests |

Define exact offline draft/caching limits, reconciliation and pending/error states. Sensitive ballot receipts, moderation evidence and private activity must remain protected when caching and switching devices/accounts. No automatic repeat of signed actions on reconnect.

Client API is intent-oriented (names and wire schemas not decided): Front Page paginated views, community/search/formation state, subscribe/unsubscribe, draft/placement/sponsorship, thread/branch/reply, rule/roster/election/vote/validation/disapproval, reporting/appeals/management, preferences/storage/activity. Node returns durable action state, idempotency reference, verified eligibility/authority, provenance, coverage and safe errors. Flutter does not reimplement proof verification or interpret unverified network records as decisions. Existing device pairing and permissions remain.

### Real-device and performance gates

After all ten P12 design scopes are agreed, run exploratory development measurements, set numerical acceptance marks before validation, and record revisions rather than tune silently after failures. Reuse the approach of P11 Universe measurements on physical phones, including lower-powered supported devices, not desktop emulation alone.

| Journey | Required outcome |
| --- | --- |
| Discover/open community, same-tag alternatives | Public browse without subscription or privacy regression |
| Subscribe and earn membership, unsubscribe | Clear resource consent, accurate progression and withdrawal |
| Emerging group, volunteer/formation | Distinct tentative and verified states |
| Compose multi-community post, request/review sponsorship | Independent placements, no duplicate original or publication |
| Deep/wide thread, open linked reply, stale/missing records | Smooth bounded rendering, clear context and honest incompleteness |
| Cast anonymous vote, validate or dispute, inspect results | No live tally, clear eligibility and certification, private receipt |
| Challenge leader/rule; replacement election | Correct governance pathway, no discretionary leadership veto |
| Report, temporary hide, restriction, removal, appeal | Correct authorized actions and visible reasons, private investigation |
| Manage multiple communities | Shared task queue, correct role checks, fair storage and notifications |
| App close/reopen, phone/network loss, offline catch-up | Preserve drafts/navigation and durable pending states without replay |
| Accessibility journeys | Text scale, screen reader, contrast, touch and light/dark usability |

Test large feeds, thousands of nested replies, large moderation queues, simultaneous elections and competing media/community synchronization. Measure frame times/missed frames, memory, input/scroll and node response latency, pagination, network/CPU/disk overhead, recovery and ordinary OSP regression. Set device/build, datasets, workload, baseline and numerical marks before acceptance runs. Use clearly labeled fixtures for unfinished protocol dependencies, never bypass verification in production.

The agreed staged navigation is now recorded in ADR 0031; see Doc 30 for the mandatory technical review before implementation.

## Definition of done

A–I implemented and verified after resolving formal navigation ADR update, detailed app/node API, link/deep-link formats, offline state/permissions, exact role and evidence visibility, ballot/appeal protocol dependencies, notification and storage behavior, accessibility and measured gates. Doc 16 and ADR 0041 need explicit reconciliation with collective governance at P12 consolidation; ADR 0031 needs the agreed primary destinations recorded then. No application code, simulations or accepted ADR edits made by this specification. Next scope: P12.9 — community division, dormancy and recovery.
