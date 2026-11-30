# Front Page and public communities

**Status:** P12 product design agreed 2026-11-29. Replaces the previous single-owner F1/F2 prototype plan. See [Doc 20](20-p12-organic-communities-working-design.md) and scoped Docs 21–30 for the requirements; [ADR 0041](decisions/0041-public-communities-and-stewards.md) is the revised proposed architectural decision. Technical research and infrastructure review precede an approved local-agent development roadmap. No implementation authorization here.

## Product

Front Page is the public community discussion experience. Communities develop around sustained ordinary conversations and relationships, with voluntary formation and independently verifiable collective founding, not permanent ownership by a creator. Names and community-interest tags are nonexclusive. People can belong to multiple communities, specialize or form independent alternatives without permission. Private groups are separate future work.

The staged shell direction is Home · Front Page · Media · Universe · You, with Post and Activity accessible globally ([ADR 0031](decisions/0031-app-shell-home-universe-you.md), [Doc 28](28-p12-8-front-page-interface.md)). P12 supplies Front Page and P13 supplies Media; current Product Alpha behavior remains until the relevant stages are built.

Front Page has Joined, chronological New and Discover (locally observed suggestions, emerging groups, related communities and potentially inactive communities). Discover is not a popularity ranking and does not change [ADR 0038](decisions/0038-likes-and-activity.md). Hot/Top or ranking changes need separate decisions. Show incomplete/freshness information honestly; no claim of complete global counts.

## Community operation

- Voluntary subscription consents to bounded community hosting. Visitor reads publicly; Subscriber can participate in replies; Reader standing is earned through independently checked work and valid membership vouchers. Writers earn social recognition and can publish and sponsor; moderators and founders inherit lower roles. General recognized members have one vote each.
- Founding requires an agreed electorate, immutable identity/genesis, approved rules and at least three willing founders in an odd initial roster, independently certified. No shared private key, single owner or mandatory project-operated community service.
- Posts remain author-owned signed objects. Author-authorized placements reference originals, with separate community threads; independently verify publication eligibility, no routine moderator preapproval. Subscriber replies are nested, signed, distributed and independent of the root author's availability. Preserve independent descendants on author deletion.
- Collective governance uses anonymous one-use electoral entitlement, open ledger, private individual verification and independently certified decisions. Ordinary official app hides live tallies. Annual and triggered confidence/rule review, promotions, vacancies, appeals and legitimate recovery are specified in Docs 24, 26, 27 and 29.
- Reactive moderation is scoped to a community. Temporary hides, two-moderator removal, targeted discipline and impartial appeals follow Doc 27; no author Delete by moderators. Scripts flag for human review, except the separately authorized protocol mechanism for verified independent member-report temporary hides. Permanent membership exclusion requires certified membership election. Ordinary discipline does not erase earned reputation or voting rights.
- Distributed partial replication, scarcity-first community retention, independent storage holds, owner budget and bounded incremental sync. No guarantee every historical file remains available. Preserve necessary identity/governance proof. Dormancy is not dissolution or permission to take over an identity. Legitimate recovery may use restricted historical membership bootstrap.

## Responsibilities and privacy

Follow [Doc 15](15-feature-responsibility-model.md). Flutter shows state and captures intent; the home node verifies authority, maintains indexes and durable drafts/actions, signs appropriately authorized records and works while the phone is closed. Other nodes exchange authorized signed records and independently verify evidence; no leader required as sole intermediary. The phone contacts its own node, not community indexes.

The technical review specifies exact phone-node interfaces, canonical records, historical eligibility, permissioned read/write/relay scopes, sync, replication, electoral agreement and limits. Preserve existing private reading and relationship boundaries, transport permissions and ordinary ADR 0028 threads. Do not export private viewing history, machine trust records or secret ballot mappings. Private reports and appeals do not become public dossiers. Separate personal filtering from community moderation. Durable retries do not duplicate actions. Missing evidence is not proof of emptiness or abandonment.

## Scope and gates

| Specification | Scope |
| --- | --- |
| [21](21-p12-1-discovery-and-organic-formation.md) | Organic discovery and formation |
| [22](22-p12-2-community-identity-and-founding-agreement.md) | Founding identity and agreement |
| [23](23-p12-3-subscriptions-synchronization-and-hosting.md) | Hosting, subscriptions and sync |
| [24](24-p12-4-layered-standing-and-sponsorship.md) | Membership and sponsorship |
| [25](25-p12-5-thread-admission-and-nested-replies.md) | Distributed discussions |
| [26](26-p12-6-electoral-ledger-and-governance.md) | Electoral governance |
| [27](27-p12-7-moderation-discipline-and-appeals.md) | Moderation and appeals |
| [28](28-p12-8-front-page-interface.md) | Front Page UI |
| [29](29-p12-9-community-division-dormancy-and-recovery.md) | Lifecycle and recovery |
| [30](30-p12-10-integrated-simulation-and-real-node-testing.md) | Integrated validation and pre-development technical review |
| [42](42-p12-build-plan.md) | Build plan: order of work, stage specs and exit checks (proposed 2026-11-29) |

Do not build a single-owner production prototype or defer shared governance until public use. The maintainer and design/research assistant resolve architecture first; the local agent receives an approved dependency-aware implementation roadmap. Fixtures can isolate tests but cannot authorize production formation or substitute for real mechanisms. Final acceptance requires isolated and integrated tests, real-node evidence, physical phone journeys and regression coverage under Doc 30. No independent external testers required for technical completion.
