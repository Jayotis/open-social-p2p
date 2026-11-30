# P12.9 — Community division, dormancy and recovery

**Status:** A–H scoped design agreed in maintainer discussion, 2026-11-29. Documentation only; not an accepted ADR, implemented protocol or authorization to start simulations. Parent [Doc 20](20-p12-organic-communities-working-design.md). Dependencies: [Doc 21](21-p12-1-discovery-and-organic-formation.md), [Doc 22](22-p12-2-community-identity-and-founding-agreement.md), [Doc 23](23-p12-3-subscriptions-synchronization-and-hosting.md), [Doc 24](24-p12-4-layered-standing-and-sponsorship.md), [Doc 25](25-p12-5-thread-admission-and-nested-replies.md), [Doc 26](26-p12-6-electoral-ledger-and-governance.md), [Doc 27](27-p12-7-moderation-discipline-and-appeals.md), [Doc 28](28-p12-8-front-page-interface.md). P12.10 supplies integrated validation.

**Technical review clarification:** [Doc 33](33-p12-technical-consensus-and-recovery.md) requires certified continuity for same-ID recovery. Historical membership and resumed work alone cannot replace a lost consensus quorum. Restore the quorum or follow previously certified recovery terms; otherwise preserve surviving history and form an independent successor with a new ID. Planned dormancy uses certified roster transition. Exact eligibility and recovery protocol remain open.

**Interface dependency:** [Doc 39](39-p12-technical-front-page-interface.md) records the agreed node-owned Front Page architecture. Lifecycle, recovery and related-community views should present verified local node state, with incomplete evidence and freshness made explicit; the app does not determine authority or initiate a takeover.

**Technical follow-up:** [Doc 40](40-p12-technical-community-division-dormancy-and-recovery.md) records decisions 71–80, including contraction through natural vacancies, action-specific limited governance, historical participation and essential-record retention, and verified continuity or new-ID successor. Exact seat transition, historical bootstrap and retention/protocol gates remain open.

## Objective

Communities grow, specialize, divide, decline, become quiet or dormant and potentially revive without a permanent owner, central community registry or mandatory project-operated infrastructure. Preserve author ownership, voluntary relationships and independent community identity. Separate social operation from governing authority. Preserve legitimate historical continuity where surviving evidence permits it; no automatic takeover of an inactive identity or guarantee of indefinite availability.

## P12.9A — Organic community division

A specialized group may emerge within an established community, for example Gold Prospecting giving rise to Placer Mining, Metal Detecting and Prospecting Equipment groups. Reuse P12.1 sustained-interest discovery, independent interaction evidence and explicit formation interest, followed by P12.2 founding agreement and election. No separate mandatory splitting algorithm, automatic migration, automatic creation from a detected cluster or veto from the original leadership. The existing community continues independently. Nodes may identify emerging specialized conversations and suggest formation, but people choose whether to participate.

| Existing information | Treatment in a new specialized community |
| --- | --- |
| Personal follows and friendships | Retained |
| Independently earned machine relationships and reputation | Retained; existing privacy boundaries |
| Original community membership | Unchanged unless person independently leaves |
| Existing posts and discussions | Stay in their original contexts |
| Community-specific standing | Independently qualified under new community's formation/admission rules |
| Leadership, voting entitlements and authority | Not transferred |
| Rules | May be voluntarily adopted/adapted subject to ordinary founding approval |
| Community disciplinary history/restrictions | Not automatically transferred |

Authors may explicitly place their own existing posts into the new community using P12.5; independent discussions and media holds remain distinct. Existing legitimate evidence may inform candidate suggestions and founding qualification, not silently grant new community membership or authority. No forced migration or automatic copying of replies. A person may belong to both communities.

**Gate:** sustained specialized interests can produce appropriate suggestions; actual formation follows ordinary consent and verified genesis; original community, independent memberships and author-owned content remain intact.

## P12.9B — Voluntary governance forks

People may establish an alternative with the same subject, name and community-interest tag when they disagree with rules or leadership, or for any other reason. No permission, minimum percentage of the original membership, prior failed vote or proof of wrongdoing is required. The ordinary formation requirements still apply. A fork receives its own permanent ID, founding record, independent electorate, rules, leadership, hosting and discussion space. It is not an alternate authoritative history of the original ID.

Participants may remain in either or both communities; no automatic transfer of posts/replies, community-specific standing, disciplinary records, offices or ballots. Authors can deliberately place their own existing posts in the alternative. Do not infer consent from membership, dissent, public criticism or a failed election. Never use private disapproval, anonymous ballots, private follow relationships or confidential disciplinary/appeal information to recruit a fork. Distinguish separate communities with identical names/tags by their identities and available public descriptions/relationships; optional lineage references, if useful, are context only, not authority or a required declaration of grievance.

**Gate:** same-purpose alternatives form without original leadership cooperation; same-name/tag IDs remain independently verifiable; no cross-community authority or private recruitment leak.

## P12.9C — Relationships, not hierarchy

Discover related communities locally through public tags/descriptions, authors contributing to multiple communities, author-authorized cross-posts and sustained legitimate interactions. Existing private relationships may inform the owner's local recommendations without being exported as a social graph. Use only information the node legitimately possesses; do not expose private reading history, ballots, protected membership lists or peer relationships. Show related communities in the community page/Discover under P12.8. No global registry or exhaustive ranking claim.

Common subjects/members provide discovery opportunities; shared original posts retain separate discussions; common hosting machines can reuse verified bytes under independent resource holds. Shared leadership identities have authority only in the community that granted it. Historical lineage or a suggestion does not create a parent/child hierarchy, federation authority or cross-community disciplinary power. A specialized community may grow larger than its predecessor without changing either's rights. Exact recommendation algorithms, bounded discovery work and optional public lineage representation remain technical decisions.

**Gate:** locally discover relevant related communities; verify distinct IDs and scopes; no authority inheritance, private history export or automatic merge.

## P12.9D — Decline, seats and limited governance

Quiet discussion or declining membership does not equal failure. Resource allocation adapts under P12.3; nodes suggest leadership candidates based on actual workload and availability rather than fixed audience ratios. Moderators may voluntarily retire. Changes to the authorized founder seat count require a certified membership decision. Keep an odd authorized count, minimum three; temporary vacancies can leave an even number or fewer than three serving founders. At initial formation at least three approved willing founders are still required.

Seat contraction must not bypass the founder confidence/removal procedure. For example, where nine authorized seats are no longer needed, the membership may authorize contraction to three, subject to safe transition; no arbitrary deletion of incumbent seats or manufactured quorum. Exact proposal/initiation, threshold/turnout, handling of occupied seats, pending replacement elections, sequencing and expansion/contraction authority certificates remain open. Actual vacancies automatically initiate replacement elections under Doc 26; coordinate a valid roster contraction with pending elections, not unilateral cancellation by founders. Ordinary loss of standing suspends office authority, not automatic removal. Define prolonged suspension, resignation, vacancy evidence and transitions; absence of a reachable node alone is not proof of departure.

| Observed condition | Response |
| --- | --- |
| Less discussion | Continue ordinary operation |
| Declining subscriptions/membership | Adapt hosting/sync resources within existing budgets |
| Insufficient moderators | Suggest eligible willing candidates |
| Actual founder vacancy | Automatic replacement election |
| Insufficient effective authority for collective decisions | Limited governance; preserve social operation |
| Leadership gone/unable to restore through ordinary replacement | Governance recovery (E) |

In limited governance, reading, eligible publishing/replies, hosting and independently authorized existing moderation continue wherever records/peers permit. Collective actions lacking required authority wait; no authority defaults to the last reachable founder, no lower quorum invented by a node. Member-triggered temporary protection remains available under Doc 27 when proof requirements are met. Mandatory elections and appeals follow their independently authorized routes. Nodes report incomplete evidence honestly; they cannot promise progress across every partition or when no eligible actors remain.

**Gate:** reduced workload does not dissolve community; seat changes certified and removal safeguards preserved; vacancies trigger elections; limited governance does not unnecessarily halt valid social operation or create unauthorized power.

## P12.9E — Governance recovery with recognized members

Recognized membership retains ultimate recovery authority. Where the legitimate community history and current eligible electorate can be verified, nodes initiate a recovery election under agreed protocol without fresh founder permission. Establish actual lack of sufficient leadership authority, unresolved vacancies and applicable recovery rules; preserve ordinary participation while recovery proceeds. Verify a fixed electorate, candidates' consent and election definition, independently certify results under Doc 26 and synchronize new authority. No automatic appointment from a node suggestion, candidate's old title or possession of historical files.

Ordinarily founders are elected from qualified moderators. Restricted recovery exception, agreed:

| Available eligible willing candidates | Recovery candidate pool |
| --- | --- |
| Sufficient qualified moderators | Moderators under ordinary requirements |
| Insufficient qualified moderators | Qualified Writers may also be nominated |
| Insufficient qualified Writers to restore leadership | Qualified Readers may also be nominated as the last-resort tier |

The exception is for legitimate governance recovery only, not ordinary promotions or bypass of membership qualification. Define insufficiency and consent, candidate qualification, order of fallback, required seats, temporary authority, exact election criteria, multiple candidates, quorum and restoration of normal procedures. Lower-level candidates assume inherited responsibilities only on valid certification. Use no automatic founder authority or self-appointment. A returning original founder has no automatic restoration of a seat already validly vacated/replaced. Distinguish a still-held suspended office from a replaced office.

Recovering nodes must independently verify founding identity, certified governance lineage and legitimate current membership. Do not choose a convenient historical electorate, treat an old signature as current authorization, or resolve conflicting histories by last-writer-wins. Define recovery epoch/cutoff, agreement and conflict prevention across partitions, proof availability, role authority transition and liveness/fault assumptions. If evidence is insufficient or conflict unresolved, withhold authoritative recovery; offer new community formation under a new ID when continuity cannot be established.

**Gate:** recovery works without original leadership under defined reachability assumptions; lower-tier candidates only in authorized exceptional recovery; old/replayed/conflicting authority cannot take over; normal social functions remain available where possible.

## P12.9F — Dormancy and natural fading

Lifecycle descriptions are local observations, not a centrally assigned status or automatic dissolution rule. Conditions may overlap (a quiet community can have limited governance); preserve evidence and distinguish unavailable information.

| State | Description |
| --- | --- |
| Emerging | Conversations developing before verified formation |
| Active | Established community operating normally |
| Quiet | Low discussion activity but continuing participation/subscriptions |
| Limited governance | Insufficient effective leadership authority for some collective actions |
| Dormant | No known continuing community participation |
| Recovering | Participants attempting legitimate restoration |

No fixed inactivity deadline dissolves an established identity. Do not confuse seasonal quiet, an app being closed, a node outage or partition with abandonment. Different nodes may observe different conditions; use qualified freshness/coverage and avoid assertions of globally absent membership. The tag remains free for use; dormant identity is not available for somebody else to claim.

As active support falls, resource allocation can gradually fall under P12.3 consent, budget, scarcity-first retention and independent holds. Preserve necessary proof where surviving nodes can within resource limits:

| Record | Retention priority |
| --- | --- |
| Community ID and founding agreement | High |
| Certified rules, governance/leadership history | High |
| Membership and authority records | Necessary historical proof for verification and recovery |
| Threads/replies | Available storage, active/historical replication policy |
| Media | Existing bounded replication and independent holds |
| Expired operational records | Eligible for authorized cleanup |

Higher priority is not permanent availability or a duty to keep hosting after explicit withdrawal. No compulsory project archive. Respect author deletions, private caches, moderation evidence retention/access and unrelated holds. Design minimal historical proof/checkpoint retention compatible with privacy, stale-record safety and owner-controlled storage. Do not retain all raw reports/private evidence or secret ballot mappings to support revival.

Discover may surface a historically known inactive community with an honest potentially-inactive label and surviving content; allow explicit interest in legitimate revival. No automatic subscription, public disclosure of who read old posts or claim of complete archives.

**Gate:** seasonal quiet or temporary outages do not dissolve community; storage adapts without deleting unrelated holds; surviving identity/history discoverable within available evidence; no automatic takeover from inactivity.

## P12.9G — Revival and historical continuity

| Surviving evidence | Permitted direction |
| --- | --- |
| Valid governance lineage and current recognized members | Resume operation or recover leadership as needed (E) |
| Valid history but no currently recognized members | Restricted historical-membership recovery bootstrap |
| Insufficient or irreconcilable continuity proof | No authoritative revival; form a new community with new ID if participants choose |

Ordinary 30-day voucher expiry may leave no eligible issuers after years of dormancy. Agreed restricted exception: former recognized members may qualify a recovery electorate if they control their original identities, explicitly opt into revival, prove their historical recognized membership from surviving signed evidence, and resume useful community participation before exercising recovery authority. Historical membership is a route to earning recovery authority, not an everlasting entitlement or a permanent vote. Newcomers who merely discover an abandoned ID cannot constitute its recovery electorate. No automatic return of former leadership or transfer of authority from a stored database.

This is a bootstrap problem, not solved by merely requiring ordinary current member vouchers when none can issue them. Define eligible historical reference state, independent proof and current identity/key validity (including compromised/lost keys), previously valid exclusion/removal/withdrawal handling, independent checked useful work in a dormant community, minimum independent former participants, consent, recovery electorate agreement, threshold/turnout, election-specific credentials, concurrent revival attempts and transition back to normal P12.4 membership. No numerical minimum, exact work threshold or automatic permanent credential was agreed for this exception. Do not allow one returning identity or a collection of stale keys to manufacture a legitimate electorate. Preserve frozen election rules and independent certification; no workaround that bypasses P12.6. If proof or sufficient qualified participants cannot be established, no recovery authority is granted.

A legitimately revived community retains the immutable original ID/founding agreement, verified certified governance history and last valid rules, plus surviving author-owned content in its original contexts. Restore leadership and ongoing membership via the authorized recovery pathway, not merely returning the old roster. Verify outstanding restrictions/expiry and legitimate deletions where applicable; preserve privacy and do not resurrect deleted content. Historical discussions/media may be incomplete and cannot be guaranteed restored. Do not silently reset governance to genesis or erase later certified decisions. If continuity cannot be verified, new formation is the safe alternative, clearly distinguished from revival.

**Gate:** genuine former members can requalify under defined recovery rules despite voucher expiry; stranger, former officeholder alone, compromised credentials or conflicting histories do not grant control; original ID/lineage preserved only on verified continuity; incomplete history shown honestly.

## P12.9H — Lifecycle simulation and validation

Use accelerated simulated time for multiple years of growth, specialization, forks, expiry/renewal, annual review, leadership turnover, resource pressure, seasonal quiet, dormancy and revival. Keep protocol clock/cutoff and expiry behavior explicit; real-node tests cover relevant time transitions without assuming accelerated simulation proves deployment safety. After all ten P12 design stages, conduct exploratory development measurements and establish numerical pass/fail marks before validation runs. Record any revisions; do not tune a failed gate silently. No simulation is being run by this specification.

| Scenario | Expected outcome |
| --- | --- |
| Specialized interest and same-purpose fork | Ordinary voluntary formation, no veto/migration |
| Shared name/tag, participants, posts and hosting | Distinct identities/authority/discussions; efficient independent holds |
| Cross-community authority or private dissent-based recruitment | Rejected; no privacy leak |
| Related community discovery | Local relationships without hierarchy |
| Seasonal quiet, shrinking activity and storage pressure | No automatic dissolution; bounded resource adjustments |
| Actual founder vacancy, approved seat contraction | Automatic replacement or certified transition; no removal bypass |
| Insufficient collective leadership / all founders depart | Limited governance and ordinary eligible social operation |
| All moderators gone; Writers or Readers remain | Restricted recovery fallback, certified authority only |
| Old founder returns after replacement | No automatic restoration or new unauthorized action |
| Years of dormancy; expired vouchers; former members return | Historical proof plus renewed participation pathway |
| Stranger, forged history, compromised credentials, replay or concurrent recovery | No unauthorized takeover or conflicting certified authority |
| Insufficient historical evidence | No authoritative revival; offer new-ID formation |
| Missing media, lost replicas and stale deletions | Honest incompleteness, no resurrection or unrelated hold deletion |
| Partition during apparent dormancy or election | Safe agreement/recovery under specified assumptions, not inferred abandonment |

Test small and large communities, multiple overlapping communities, membership/leadership churn, collusion, partial history, different local observations and resource constraints. Measure discovery accuracy, recovery progress/time under defined assumptions, verification cost, retention/repair availability, CPU/RAM/disk/network, false dormancy and effects on ordinary OSP/media. Establish seeds, topology, clock model, expected state transitions, fault assumptions and numerical marks before acceptance. Label fixtures for unfinished P12 dependencies; production must use real verification. No dependence on external testers.

## Definition of done

A–H implemented and validated after resolving seat-change and vacancy transition rules, authority/quorum during shortages, candidate fallback and historical electorate bootstrap, recovery agreement/conflicts, retention and proof privacy, dormancy observation and measured gates. No application code, tests or accepted ADR changes made here. P12.10 is now documented in [Doc 30](30-p12-10-integrated-simulation-and-real-node-testing.md); next is mandatory technical review before an approved local-agent roadmap.
