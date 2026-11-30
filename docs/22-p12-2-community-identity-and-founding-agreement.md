# P12.2 — Community identity and founding agreement

**Status:** Scoped design agreed in maintainer discussion, 2026-11-29. Approved for building 2026-11-29, in the order of [Doc 42](42-p12-build-plan.md); not yet implemented. Exact records come in each stage's spec ADR. Parent: [Doc 20 — P12 organic communities](20-p12-organic-communities-working-design.md). Predecessor: [Doc 21 — P12.1 discovery and organic formation](21-p12-1-discovery-and-organic-formation.md). Candidate selection mechanics and numerical starting values below require explicit specification and testing.

**Technical review:** [Doc 32](32-p12-technical-identity-and-governance-history.md) records the agreed BLAKE3 founding ID, canonical JSON, individual named approvals, certified governance history and member-node certification direction. Exact schema, election binding, consensus and bootstrap remain open.

## Objective and boundaries

Turn a voluntary, locally discovered emerging community into an independently verifiable established community with a durable identity, approved founding roster, initial membership ledger and versioned rules. No creator ownership, mandatory project server, shared community signing key, automatic formation or authority from a cluster result. Carry forward legitimately earned participation rather than make the founding participants start again as subscribers.

P12.1 supplies emerging-group evidence and tentative coordination. P12.2 defines the founding state and its proof requirements. P12.3 provides subscription and ongoing synchronization/hosting, P12.4 ongoing membership evidence and expiry, P12.5 thread admission, P12.6 the election protocol and recurring governance, P12.7 discipline and appeals, P12.8 the full interface, P12.9 dormancy/recovery/forks, and P12.10 integrated tests. In particular, P12.2's production activation depends on the secure election and electorate-agreement mechanisms of P12.6: design their shared interfaces early, prototype with explicit test certificates if necessary, and defer the actual activation gate until independently verifiable election evidence is available. A mock certificate or ordinary founder signatures must never substitute for an approved founding election in production.

## P12.2A — Formation proposal coordination

Build on the consent-gated tentative coordination from P12.1E. A tentative proposal includes a proposed name, community-interest tag, purpose, supporting public participation evidence, identities of consenting interested participants, and candidate founder nominations. Define versioned proposals, explicit consent/withdrawal, evidence verification, canonical proposal references, deduplication, expiration and restart persistence. Keep any exchanged identity or evidence within the permitted coordination scope; do not publish private follow, view, work or machine relationship records.

A participant's node can initiate or contribute to a proposal, but the initiator gains no special authority. Nodes may suggest coordinating overlapping proposals; only willing people decide to join or combine them. The same tag, purpose, participants or display name do not force a merge. An initiator going offline must not prevent other consenting participants from continuing. A proposal with no willing participants stays pending or expires without creating a community. A changed proposal requires fresh agreement on the affected commitments; prevent stale signatures being attached to altered terms.

**Gate:** consent precedes coordination; proposals are replay-safe, versioned, bounded and recoverable, no automatic merge or founder appointment, and a nonresponsive initiator is not a privileged blocker.

## P12.2B — Initial electorate and founder selection

The initial electorate consists of interested participants who satisfy the qualifying participation requirements. It is not every observed participant, and it is not just the prospective founders. Fix and agree on the qualifying electorate snapshot before voting.

### Initial membership qualifications

| Requirement | Agreed starting qualification |
| --- | --- |
| Consent | Explicit willingness to participate in the formation |
| Community participation | Meaningful activity around the tag |
| Relationships | At least two independent qualifying participants |
| Work | Useful work checked independently by other nodes |
| Time | Meaningful work/interaction on at least three separate days in the preceding 30 days |
| Existing standing | Previously earned OSP relationships and standing |

The initial evidence substitutes qualifying participants for already recognized community members, because none yet exist. Reuse legitimate OSP relationships and first-hand work, not an ungrounded cycle of freshly generated identities attesting to one another. Distinct keys do not establish distinct humans. Original posts are not required from every participant: discovery, sharing and hosting may qualify a Reader. Do not export private peer records to establish this evidence; specify a narrowly scoped attestation, eligibility verification, independent evidence requirements, time semantics, and how disagreements about the initial electorate are resolved. Ordinary ongoing community vouchers are scoped to the established ID and must not simply be invented retroactively; founding evidence or a bounded initial standing record can bootstrap them. Define the transition to the P12.4 renewal/expiry rules so no permanent grandfathering or artificial reset occurs.

### Founder qualifications and election

Potential founders must qualify for initial membership, demonstrate original contributions, established independent relationships, reliable hosting, sustained participation, and voluntarily accept nomination and responsibilities. They must receive collective approval. Nodes identify candidates; humans elect them. No privilege attaches to using a tag first or initiating a proposal.

The founding roster must have at least three founders and always be odd-sized. Recommend a roster appropriate to the initial size and workload. The working selection method discussed is individual approval of candidates, with the intended odd roster size agreed before voting; candidates must meet the two-thirds working approval threshold and election validation requirements. Rank approved candidates by approval and take an appropriate odd number up to the agreed roster size (illustratively, if five places are intended but only four candidates qualify, take three). If fewer than three qualify or consent, formation remains pending. Treat the ranking/tie rule, exact ballot format and threshold denominator, roster recommendation formula, candidate withdrawal after voting, and fallback selection mechanics as open technical decisions, not an accepted election algorithm. Do not give the proposed founders discretion to exclude eligible voters or appoint themselves.

Example (illustrative only): 40 observed participants, 24 interested and qualified participants, seven suitable candidates, five willing candidates. The 24 are the initial electorate. They approve the founders and the founding agreement. The five candidates do not alone constitute the electorate.

**Gate:** independently verify consent and eligibility from the same agreed snapshot; reject circular-only evidence, duplicate identities in the electorate and unqualified candidates; validate the odd roster, consent and election outcome; fewer than three approved willing candidates cannot activate a community.

## P12.2C — Founding rules and collective approval

Use a simple, versioned standard community rules template; do not require founders to write a complete custom rulebook before a community can form. The template has three sections:

1. **Community protocol:** non-overridable requirements for collective rather than permanent personal ownership, earned membership, anonymous voting/public validation, leadership accountability, appeals, author ownership and freedom to leave or form a separate community.
2. **Default community conduct:** a simple common starting ruleset for relevance, spam/disruption, harassment/threats, respect for contributions and the OSP Terms of Use where applicable. These are the agreed template direction, not final rule wording or an additional project-wide enforcement service.
3. **Community-specific rules:** placeholders, initially empty if appropriate, to be developed after formation according to the subject and needs of the community.

The founding electorate collectively approves the founding agreement: purpose, elected founder roster, initial membership commitment, adopted template version and initial governance/hosting arrangements. Do not require a pre-existing moderator electorate. After formation, the normal rule-making route applies: founders collectively propose changes, moderators collectively approve implementation, then members review annually as in Doc 20. The template must be content-versioned and verifiable; updates must not silently change an established community's adopted rules. Distinguish protocol compatibility upgrades from community rule amendments.

Use the recovered anonymous voting and public validation model as revised in [Doc 26](26-p12-6-electoral-ledger-and-governance.md): dynamic majority-bound validation, not a fixed 85% requirement. The two-thirds working founding approval threshold is a separate decision rule. Exact denominators, abstentions, multiple-candidate mechanics, supermajority uncertainty, entitlement issuance and secure founding-election authority before any founders are elected remain technical gates. Initial candidates must not control certification of their own election. Separate candidate selection and agreement approval where required; the final certificate must bind the exact approved agreement and roster. Do not assume the election system is already built or bypass it to activate a community.

**Gate:** every founding agreement identifies the exact adopted template and approved terms; changed rules or roster cannot inherit old approval; no custom rules are required at genesis; invalid or inconclusive election evidence leaves the proposal pending.

## P12.2D — Permanent community identity

Use a cryptographic hash of the canonical immutable founding record as the permanent community ID. Include a unique random value so independently founded communities can have identical names, tags and purposes without sharing an identity. Working founding record contents:

- Protocol version, original name/tag/purpose, unique random identifier and creation date.
- Initial founder identities and initial membership ledger commitment.
- Adopted standard rules template version and content commitment.
- Formation election reference, with independently verifiable approval evidence accompanying the record.

Define canonical serialization, domain separation, hash, nonce generation, time validation and signature/election verification before implementing. Avoid circular commitments: freeze a canonical founding proposal/core and a noncircular election reference before voting; bind the election certificate to the exact proposed founding record or its commitment and keep the certificate outside any hash it authenticates. Resolve the precise record/hash/election ordering with P12.6. No private signing key owned by the community or shared among founders. Each authorized identity signs its own acts.

| Immutable | Versioned subsequent state |
| --- | --- |
| Founding record and derived community ID | Display name and current tag |
| Original founder roster | Current founder and moderator rosters |
| Initial membership commitment | Current membership and roles |
| Adopted initial rules template | Current authorized rules |
| Founding election reference | Later decisions and elections |

Changes of membership, rules or leadership do not change the community ID. [Doc 29](29-p12-9-community-division-dormancy-and-recovery.md) specifies certified changes to the odd authorized founder seat count (minimum three), legitimate revival preserving the original founding record, and restricted historical membership recovery distinct from new formation. The initial founding roster requirement is unchanged. Original founders may all leave; independently verifiable governance history carries authority forward. A voluntary fork has a new founding record and ID; an optional lineage reference does not transfer authority. Define version sequencing and conflicting update resolution in the relevant later steps; no silent last-writer-wins authority replacement.

**Gate:** identical canonical records yield the same ID on all nodes; different independent founding records yield distinct IDs; modified founding content or mismatched approval is rejected; later authorized changes and original founder departure do not change the ID. Verification does not require contacting the original founders.

## P12.2E — Initial governance and membership records

Activate the established community with the following initial records:

| Record | Initial contents |
| --- | --- |
| Community identity | Immutable founding record and valid founding approval evidence |
| Membership ledger | Qualified consenting founding participants and initial standing evidence |
| Founder roster | Approved odd-sized founder roster (at least three) |
| Moderator roster | All founders by inheritance; additional approved moderators if appointed |
| Rules | Adopted versioned standard template and any approved initial specific rules/placeholders |
| Elections | Founding election and validation records |
| Discipline | Empty |
| Content index | Empty until ordinary community admission succeeds |

### Cumulative roles

Roles are layered, not mutually exclusive. Subscriber grants subscription/hosting/sharing capability; Reader inherits Subscriber and adds recognized membership/general voting; Writer inherits Reader and adds established writer participation; Moderator inherits Writer and adds reactive moderation; Founder/Admin inherits Moderator and adds administration/collective governance. Visitor public reading remains outside membership. A founder is also a moderator, writer, reader and subscriber. Count a person once in each applicable electorate or approval roster, not once per role or machine. Founders participate in founder and moderator decisions in their respective capacities. In a three-founder community all three are initially eligible moderators, so no additional moderator appointment is required just to start.

Qualified founding participants sharing and hosting receive Reader standing; qualifying original contributors can receive Writer standing with the appropriate recognition. Interested but unqualified participants remain Subscribers if they consent. The elected founders receive their inherited roles. Preserve actual previously earned participation, not permanent entitlements. Define initial evidence/recognition and ongoing renewal with P12.4. Determine role-loss/suspension interaction with inherited capabilities and separate disciplinary records later; no automatic stripping of reputation because of discipline.

Elected founders identify additional suitable moderator candidates from the membership as needed, based on already collected evidence; candidates consent and receive collective founder approval for initial appointments. Moderator promotion uses two-thirds of founders as agreed in [Doc 24](24-p12-4-layered-standing-and-sponsorship.md); exact procedure, succession and odd roster changes remain open. Count inherited founder roles once in moderator decisions. Ordinary threads require eligibility verification, not collective moderator approval.

### Existing content

Previously tagged posts remain ordinary author-owned OSP posts. They may be suggested as candidates for admission but never automatically become community threads simply because a matching community has been established. Require the normal author-authorized placement and independently verified publishing eligibility defined in P12.5. No automatic copying of old content or assignment of people to the community.

**Gate:** initialization respects the agreed membership snapshot and role inheritance; no duplicate counting; founders can act as the initial moderators; unqualified subscribers do not gain membership; initial records preserve prior eligible evidence and can be replicated and verified; pre-existing posts are not admitted without the normal procedure.

## P12.2F — Formation, conflict and recovery testing

Formation is an atomic **logical** transition. Only when the complete validated founding record, election/approval evidence, initial electorate/membership commitment, approved founders and initial governance/rules are available may a node expose an established community or exercise its authority. Otherwise it remains a tentative proposal or incomplete/unverified record. Implement local atomic persistence or equivalent crash-safe activation; asynchronous replicas need not switch simultaneously. A joining node must be able to verify the complete founding evidence independently without contacting any original founder. Define bounded fetch/catch-up and retention of enough historical proof for verification.

| Scenario | Required result |
| --- | --- |
| Qualified participants approve complete founding agreement | Established identity and initial records match on verifying replicas |
| Fewer than three candidates qualify or consent | Pending, no authority granted |
| Candidate declines or withdraws | Reevaluate under specified selection/approval rules; no invalid roster |
| Founding election/validation fails, is inconclusive or conflicts | No activation; agreed recovery/retry path |
| Initiator or prospective founder goes offline | Other participants can continue coordination; no privileged initiator |
| Two independent same-tag proposals | Both may form distinct identities |
| Overlapping proposals | Voluntary coordination only |
| Different arrival order, duplicate or stale records | No divergent accepted founding state from the same evidence |
| Modified founding record, wrong ID, wrong election certificate | Rejected |
| Restart/crash while incomplete or activating | Proposal or fully validated community recovered; no partial authority |
| Original founders leave after establishment | Stable ID; verify history independently, with later succession rules |
| Existing tagged posts | Not admitted automatically |
| Initial founder role | All lower roles inherited; no duplicate electorate votes |
| Earned founding participation | Initial standing recognized without permanent grandfathering |
| Privacy, replay, hostile input and scale | No private relationship or machine log leakage; bounded verification/sync; no authority from incomplete or forged evidence |

Define deterministic fixtures, canonical encodings, expected states and measurable bounds before running gates. Include a small three-founder community, larger community, conflicting initial electorate snapshots, stale or absent candidates, incomplete evidence and offline nodes. Record fixture/mock election tests separately from full election verification tests. No claims of secure election finality or production readiness until P12.6 integration passes. Review the relevant existing signed object/key and privacy decisions, and Bitsocial approaches/licensing before any reuse.

## Definition of done

P12.2 scope is A–F. Completion requires a specified and tested formation protocol, canonical identity, standard versioned template, initial membership and inherited roles, verifiable approved founding state, and recovery/conflict/privacy gates. An independently verifying node must distinguish emerging candidates, tentative proposals and established communities. If later dependencies are needed for a secure founding election or normal hosting/admission, state precisely which integration gate remains outstanding. Do not accept or supersede ADR 0041 silently. P12.3 is the next scoped design session.
