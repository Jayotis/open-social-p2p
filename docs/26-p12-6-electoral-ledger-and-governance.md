# P12.6 — Electoral ledger and governance

**Status:** A–I scoped design agreed, 2026-11-29. Documentation only, not an accepted ADR, implemented election protocol or permission to start development. Parent [Doc 20](20-p12-organic-communities-working-design.md). Dependencies: [Doc 22](22-p12-2-community-identity-and-founding-agreement.md) founding, [Doc 23](23-p12-3-subscriptions-synchronization-and-hosting.md) distributed record scopes, [Doc 24](24-p12-4-layered-standing-and-sponsorship.md) membership and roles. P12.7 covers discipline/appeals, P12.8 UI, P12.9 recovery and P12.10 integrated validation.

**Technical review:** [Doc 32](32-p12-technical-identity-and-governance-history.md) distinguishes political approval from technical history finalization. All recognized member nodes are initially eligible for the fixed certification roster; actual consensus, quorum, roster transitions and anonymous electoral mechanisms remain research gates. No new political approval threshold is established by this direction.

**Consensus follow-up:** [Doc 33](33-p12-technical-consensus-and-recovery.md) records preferred on-demand Tendermint-style BFT, Malachite as first candidate and automatic certified roster transitions; no library or exact quorum adopted. Technical certification is not an additional political approval.

**Technical follow-up:** [Doc 37](37-p12-technical-electoral-ledger-and-governance.md) records decisions 41–50, including Semaphore V4 as preferred candidate and the maintainer's clarification that anonymous ballot IDs, choices and confirmation status may be associated within the inspectable ledger; voter identity must remain private. Exact cryptographic protocol and dependency checks remain open.

## Objective

Adapt the maintainer's recovered The Vote (Governance website, WordPress page 655, backup 2024-03-19; recovered Markdown Governance-The-Vote.md) to OSP community governance. The objective is to detect an unreliable or fraudulent election and prevent its result from changing governance, not to promise that fraud attempts are impossible. Verify one eligible entitlement per identity, detect duplicate/counterfeit votes, protect ballot privacy in normal operation and allow individual ballot checks and independent result verification. This is a social media community, not a national election: keep complexity proportionate; reuse OSP privacy and synchronization infrastructure where practical. No centralized electoral authority, money, transferable asset market, global blockchain or new project-operated election service required.

**Supersession within this working design:** the earlier 85% validation example is not a fixed requirement. Use the moving majority-bound validation rule in E. Two-thirds decision requirements for specified role/governance actions are separate from majority verification. No change to accepted ADRs by this document.

## P12.6A — Election initiation and fixed electorate

| Decision | Electorate |
| --- | --- |
| Formation and initial founders | Qualified consenting founding participants (Doc 22) |
| Founder election, replacement and confidence | All recognized members |
| Moderator promotion | Founders |
| Rule proposal | Founders |
| Rule acceptance | Moderators (including founders, counted once) |
| Community rule review | All recognized members |

Reader and higher roles are recognized members; Subscribers without Reader standing and Visitors do not vote in general membership decisions. One eligible identity, one entitlement in the applicable election regardless of inherited roles or hardware count. An identity is not proof of one unique human; use existing earned standing and test collusion.

Before issuance, agree on the fixed eligible electorate, community ID, unique election ID, purpose, choices, opening/closing and validation periods, thresholds, applicable policy version and initiation authorization. Bind these and the electorate commitment in a verifiable election definition. Subsequent ordinary membership expiry, admission, departure or promotion does not change the electorate; emergency key compromise and invalid eligibility evidence need explicit treatment. No mid-election parameter changes. A legitimate change requires cancellation/invalidation and a new election, not a changed definition under the old ID.

Founders collectively authorize ordinary elections. The previously agreed governance protocol authorizes scheduled annual reviews, triggered confidence/rule retention elections and founder vacancy replacements; participating nodes initiate mandatory elections even when all founders refuse. Founding elections use a verified bootstrap proposal and founding electorate before elected founders exist. Agree on a single snapshot and reference time rather than assuming incomplete local membership views agree; define canonical evidence, late records, conflict resolution, initiation deduplication, opening/closing and quorum mechanics. These are technical blockers, not implemented capabilities.

**Gate:** independently verify the same eligible electorate and definition, preserve it through churn and reject unauthorized changes; mandatory/initial elections are possible without discretionary founder permission.

## P12.6B — Anonymous electoral entitlements

Retain the original coin/wallet concept: one election-scoped voting coin entitlement per eligible identity; one destination wallet per available choice; new entitlements and ledger for each election. A coin is a logical voting right, not money or an ordinary transferable NFT. Its authenticity, uniqueness, election scope and single use must be independently verifiable, without a public identity-to-ballot association. Member nodes generate private electoral credentials; authorization and issuance are separate. No individual founder or node can mint extra valid votes. Consider eliminating separate coin issuance if a proof of membership in the fixed electorate plus election-scoped nullifier supplies equivalent authorization.

Investigate, do not select yet:
- [Semaphore](https://github.com/semaphore-protocol/semaphore) and [documentation](https://docs.semaphore.pse.dev/): anonymous group membership proofs and scope-specific nullifiers; investigate off-chain Rust integration, proof generation/verification, setup assumptions, group commitment, licensing and ARM64/home-node resources.
- [RFC 9474](https://www.rfc-editor.org/rfc/rfc9474.html) RSA blind signatures and other reviewed anonymous credential schemes: alternative anonymous entitlement issuance; distributed issuer availability and one-per-identity enforcement require separate design.
- NFT-style unique independently verifiable objects, without public ownership/transfer history, monetary value or mandatory external blockchain.

Use reviewed cryptography, not home-grown schemes. Establish one authorized private credential commitment per eligible identity, prevent duplicate enrollment and replay, bind proof to exact election/choice, define lost keys/credential recovery, and prevent unauthorized extra issuance even below the eligible count. No claim of absolute non-transferability if private keys are shared. Evaluate anonymity from issuers and other members, supply/audit checks, independent verification, licensing, dependencies and maintenance. Semaphore alone does not solve electorate consensus, final ledger agreement, transport privacy or distinct ballot validation. No choice of cryptographic library, quorum or issuer topology approved.

**Gate:** only an eligible credential can authorize a ballot, at most one per election; no ordinary founder or administrator can link choices to public identities or stop mandatory issuance simply by refusing to participate.

## P12.6C — Ballot casting and open distributed ledger

Each election has its own replicated ledger. Nodes verify and propagate eligible anonymous ballots, reject counterfeit/replayed/double-spent entitlements, reconcile records and totals, and agree on a closed candidate ledger for validation. No single founder-operated ledger. A ballot has a private local receipt/reference allowing its voter to find the exact record and verify the choice. Keep receipts/private credentials on the owner's node; do not synchronize identity-to-ballot links.

Agreed visibility: open electoral records to authorized participating nodes throughout voting; the official OSP app does not present live vote totals. Members can inspect records using independent software. Do not impose cryptographic sealing or require distributed decryption solely to hide interim results. At close present completed ledger/totals in the app, provisional until independently certified. Public validation means inspectable within the appropriate community scope, not automatic publication of the membership ledger to the wider OSP network. Resolve exact role-specific read permissions and historical verification without leaking private member records.

Reuse existing OSP privacy/transport boundaries where practical. Avoid sending public voter identity with a ballot; evaluate ordinary timing/linkability risks and disclose limitations. No separate elaborate mix network or national-election-grade surveillance defense required. Do not promise anonymity against compromised devices or sophisticated observers.

Define canonical closed ledger hash, cutoff/late ballots, duplicate-spend conflict handling, deterministic counting, agreement/finality across offline and conflicting replicas, bounded exchange and retry. Do not assume incremental sync alone provides agreement.

**Gate:** no live tallies in official app, independently inspectable records, no exposed identity/choice link in normal operation, independently verified counts and closed ledger, including conflicting/offline peers.

## P12.6D — Individual ballot checks and public validation

Voting and validation are separate acts. The voter's own node checks its private ballot reference and choice against the exact completed ledger. Offer explicit authorization at vote casting for automatic public validation after that check succeeds; otherwise allow manual confirmation. No automatic attestation merely because the ledger parses or the count looks correct. If missing or incorrect, do not validate; enable a dispute flag. Notify the owner of the result. A member who never voted cannot validate a ballot.

Each public validation binds election ID, electorate commitment and exact candidate ledger hash. Publicly verify that it represents an eligible voter confirming their own distinct genuine anonymous ballot. The maintainer clarified that the associated anonymous ballot ID, choice and confirmation status may be visible together within the authorized ledger scope; the voter's public OSP identity must not be disclosed. One counted validation per voter/ballot; a signature by an eligible identity alone does not prove the distinct correctly recorded ballot property. Doc 37 selects reuse of the election-scoped Semaphore nullifier as the candidate linkage mechanism, with separately bound ballot and validation messages. The exact protocol remains a blocker. Validation does not mean support for the prevailing choice. Keep private receipts private. Define whether confirmation can be revoked, automatic permission duration and treatment of changed/corrected candidate ledgers (no pooling validations across versions).

Statuses: validated (own ballot correct), disputed (missing or incorrectly recorded), unconfirmed (no valid confirmation). At most one active dispute flag per eligible voter per election; preserve vote privacy, investigate credible evidence rather than assume all flags truthful or all nonvalidators dishonest. Missing votes are not necessarily among records already on the ledger. Define evidence process and how to safely bound unresolved uncertainty without identifying ballot ownership.

**Gate:** checks detect missing/changed votes; automatic validation requires prior authorization and successful own-ballot check; no duplicate, false-scope or cross-ledger confirmations; proof of distinct ballot correspondence is independently verifiable.

## P12.6E — Dynamic validation, result certification and disputes

The goal is a genuine strict majority that survives worst-case uncertainty, not a fixed validation percentage. For a reconciled binary/majority ledger let B = admitted ballots counted in the decision, W = ballots for the proposed winning choice, V = distinct genuine ballots correctly validated on this exact ledger. Let M = floor(B/2)+1 and U = B−V. Conservatively treat every unvalidated record as favorable to the winner. If all uncertainty is bounded by U, require:

    W − U >= M
    V >= B − W + M

For B=0 no decision; no majority or no validations cannot pass. Use integer arithmetic, not rounded percentages. Validation is based on cast ballots rather than all eligible identities; nonparticipation alone is not an unvalidated ballot. With B=100:

| Winning votes W | Minimum V | Maximum U |
| ---: | ---: | ---: |
| 51 | 100 | 0 |
| 55 | 96 | 4 |
| 60 | 91 | 9 |
| 66 | 85 | 15 |
| 67 | 84 | 16 |
| 75 | 76 | 24 |
| 80 | 71 | 29 |
| 90 | 61 | 39 |
| 100 | 51 | 49 |

Original example: 66−15=51, greater than half of 100. For 60 cast with 40 approval, M=31, V must be at least 51. The earlier 85% figure is an illustration, not a minimum for all elections. The bound keeps the original decision denominator rather than treating uncertain votes as removed from both numerator and denominator.

**Critical conditions:** This calculation is not an integrity proof on its own. It assumes each counted validation corresponds to a distinct genuine correctly recorded ballot and that all potentially incorrect/missing records are covered by the uncertainty model. Credible evidence of omitted ballots, falsely claimed validations, extra entitlements, conflicting ledgers, or other uncertainty outside that bound must be resolved or the election cannot be certified. Do not deduct the same dispute twice or automatically assume a missing ballot is already counted in U. Multiple choices, abstention (including explicit abstain ballots), candidate elections, unresolved dispute accounting and proof rules require exact treatment before implementation. Do not use plurality as a proven majority.

Separate outcome policy from ledger validation. Founder/rule retention use certified simple majority. Existing two-thirds working approval thresholds for founding agreement/candidate selection, moderator promotion and founder/moderator rule approval remain separate. Define their exact denominators, minimum participation and require the uncertainty bound to preserve the applicable supermajority itself before authorizing such decisions, as agreed in Doc 37; a verified simple majority alone does not establish a required two-thirds decision. Do not invent fixed turnout numbers. Decision-specific quorum/turnout thresholds remain open; avoid a tiny voting bloc deciding significant matters just because others did not participate. Rounding for an at-least-two-thirds threshold uses ceiling(2D/3) for the agreed denominator D.

| Condition | Result |
| --- | --- |
| No votes, no validations, insufficient turnout or insufficient dynamic validation | Inconclusive, no governance change |
| Admitted ballots exceed eligible count, confirmed fraud or unreconciled/inconsistent ledger | Invalid, no governance change |
| Too many unresolved disputes or unbounded credible missing/incorrect ballot evidence | No certification pending investigation |
| Validated result does not meet applicable decision threshold | Proposal not carried; distinguish from invalid election |
| All integrity, turnout, validation and decision checks satisfied | Certified decision independently enforceable |

An arbitrary flood of rejected unauthenticated messages must not invalidate an otherwise valid election. Detect fraudulent votes even below eligible count. Investigate discrepancies, retain appropriate evidence and resolve before correction/revalidation or rerun with new election ID/entitlements as required. No decision from conflicting certificates or unagreed ledger. Exact dispute threshold/evidence, conflict resolution, retry deadlines, quorum, result certificate schema and treatment of dishonest validators are unresolved.

**Gate:** test exact boundary/rounding cases, partial turnout, above/below-count fraud, genuine missing votes, disputed flags and conflicting ledgers; close and decisive majorities require different validation levels; no unverified result changes governance.

## P12.6F — Founder confidence, removal and succession

Routine confidence review annually, with anonymous disapproval register/withdrawal available throughout the year. Default: founder continues if insufficient disapproval. Working trigger is max(2, ceiling(0.10 × recognized electorate size)). Two disapprovals for 5–20 members; 5 for 50; 10 for 100; 100 for 1,000. This is a challenge trigger, not removal. Reaching it automatically initiates a retention election and notifies eligible members; approve = retain, disapprove = remove. A certified simple majority of applicable votes cast, subject to E's integrity/validation/turnout rules, decides. No two-thirds retention requirement. A certified removal ends founder authority immediately; no waiting for successor or founder veto.

If nobody votes, validation/turnout insufficient, tied, or election invalid, no governance change on that result. A triggered but unresolved challenge stays unresolved and cannot be dismissed at leadership discretion. Define repeat/retry, notice, review/reset and cutoff periods, independent verified anonymous disapproval counts and withdrawal, trigger snapshot and treatment of membership churn, preventing duplicate challenges or replay, and what happens during an unresolved challenge. Do not apply the two-choice winning-majority rule mechanically to a one-sided disapproval register; establish its own proof of distinct eligible active disapprovals. These are technical/policy details still open.

At formation at least three willing founders and an odd roster (Doc 22). Maintain odd authorized seats, allowing temporarily even or fewer than three serving founders through vacancy. Actual removal, resignation or other defined vacancy automatically initiates replacement election without remaining founders' discretionary approval. Nodes suggest suitable moderators; candidates consent; all recognized members vote and certified winner assumes authority. No automatic appointment or transfer of office to hardware. Ordinary standing lapse suspends exercise of leadership authority, not immediate formal removal (Doc 24); prolonged suspension/inactivity, vacancy determination, role status after removal, roster expansion/contraction, quorum during vacancies, multiple candidates, ties, turnout and P12.9 low-leadership recovery still need design. Do not permit vacant seats to be used to manufacture administrative majorities. [Doc 29](29-p12-9-community-division-dormancy-and-recovery.md) requires certified membership decisions for seat expansion/contraction (odd, minimum three), no bypass of removal, and limited governance during insufficient authority. It defines exceptional recovery candidate fallback from moderators to qualified Writers and Readers, and a restricted historical-membership recovery electorate when no current recognized members remain. Exact initiation, eligibility, quorum, decision thresholds, concurrent recovery/seat transition rules and independent certification remain technical gates.

**Gate:** annual and early challenge pathways, threshold rounding, anonymous disapproval/withdrawal and deduplication, valid retention/removal, invalid result leaves state unchanged, removed founder cannot exercise authority, automatic replacement even with hostile remaining leadership.

## P12.6G — Community rules and annual review

Founders develop/propose specific rules with two-thirds collective approval; moderators accept with two-thirds collective approval; then versioned rule takes effect. Count inherited roles once; exact threshold denominators, certificates, conflicts and effective times remain open. Preserve current and past rules and their authorization evidence, without exposing private deliberation or ballots' identities.

Individual community rules, not only the entire rulebook, are reviewed annually; members may register/withdraw anonymous disapproval throughout the year. Same working challenge trigger as F (10% rounded up, minimum two). Insufficient disapproval/no challenge leaves rule unchanged. Triggered retention election gives membership a chance to retain/reject that exact version; certified simple majority decides, subject to E. Rejection removes the challenged rule, not other rules or founders. Founders may propose a revised rule via normal approval. Invalid/inconclusive election leaves rule in force with challenge unresolved. Non-overridable OSP protocol requirements remain outside this process. Define stable rule IDs/version binding, withdrawal/reset, review and notification scheduling, amendments while challenged, conflicting certificates, transition/effective times and safeguards against evasion through trivial rewording. Do not assume a rejected rule retroactively erases earlier moderation actions; P12.7 defines consequences and appeals.

**Gate:** rule proposals require both applicable approvals; members can challenge one rule independently; successful certified rejection removes only that rule; no unauthorized override of protocol requirements.

## P12.6H — Independence, certification and retention

Founders administer ordinary elections, but membership owns the electoral infrastructure collectively. Mandatory elections derive authority from prior agreed protocol. Participating nodes verify and replicate evidence; eligible members cast/validate. Result certification is independently verifiable, not a discretionary leader signature. A valid certified decision instructs nodes to update governance; no additional founder/moderator approval. Enforce authority changes at the certified effective transition and reject subsequent unauthorized actions, handling historical records and stale replicas explicitly. Failure/inconclusive outcome leaves prior governance intact.

Electoral records and necessary eligibility/authorization evidence have higher retention priority than ordinary discussions. Replicate among recognized member nodes, not exclusively leadership; retain sufficient lineage to independently verify current leadership and rules even when old leaders leave or erase local data. Apply P12.3 storage/resource bounds; define compaction, history/checkpoint verification, access scope, repair and P12.9 recovery. No absolute availability promise with insufficient reachable replicas. Do not retain private ballot receipt/key mappings as governance evidence.

Technical gate: agreed snapshot/ledger/certificate protocol must support mandatory elections without founder cooperation while preventing conflicting authoritative outcomes or malicious self-authorized elections. Specify trust/fault and reachability assumptions, thresholds, partition behavior, recovery and unresolved election handling. A network partition may delay a safe decision; no promise of unconditional progress. No new privileged project service.

**Gate:** refusal/deletion by founders cannot veto a properly supported mandatory election; stale or dissenting administrators cannot override certified authority; surviving replicas can verify governing lineage and safely catch up.

### P12.7 integration

[Doc 27](27-p12-7-moderation-discipline-and-appeals.md) extends mandatory membership-election pathways to moderator confidence challenges, exceptional appeal fallback when impartial reviewers are insufficient, and disciplinary permanent membership exclusion (only a certified general membership election can authorize it). Ordinary moderation cannot disenfranchise or alter a frozen electorate. Exact initiation authority for fallback/exclusion, exclusion and appeal decision thresholds/turnout, evidence privacy, unresolved outcomes and review of membership-certified exclusion require joint P12.6/P12.7 technical design. No new thresholds inferred.

## P12.6I — Security, simulation and validation

After all P12 design stages, research/prototype candidate mechanisms and conduct exploratory simulations during development, then set numerical validation marks before acceptance runs. Record changes to marks rather than tuning silently after failure. No simulations requested now.

| Scenario | Required outcome |
| --- | --- |
| Full or partial turnout; nobody votes or validates | Apply exact turnout/dynamic thresholds; no empty decision |
| Duplicate spending, forged credentials, extra admitted votes above/below eligible count | Detect/reject fraud; invalid election cannot authorize change |
| Missing/misrecorded ballot; false/double confirmation; dispute flags | Detect and resolve or withhold certification; preserve privacy |
| Different ledger versions, late/offline nodes, network partitions | No mixed validations or conflicting effective decisions |
| Majority close/decisive, boundary rounding, multiple-choice/abstention | Exact agreed arithmetic and decision-specific criteria |
| Membership changes mid-election | Frozen electorate preserved |
| Founder refuses/all founders refuse; attempted parameter change | Mandatory pathway under defined assumptions; reject unauthorized changes |
| Certified founder removal, vacancy, contested rule | Enforce only authorized change; replacement automatic |
| Invalid election, ties or unresolved challenge | No governance change; defined recovery |
| Member joins after governance history, leadership replicas lost | Verify lineage from surviving records; report incomplete evidence |
| Ordinary OSP and community workloads during elections | Bounded costs, no privacy/transport regression |

Proposed sizes 5, 100, 1,000 and 10,000 recognized members; include small role electorates and bootstrap, partial turnout, coordinated dishonest members and offline administrators. Measure cryptographic generation/verification, ARM64 and typical home-node CPU/RAM/disk, network bytes/latency, synchronization, catch-up, storage retention, normal OSP traffic impact and privacy leakage. Establish datasets, seeds, threat/fault assumptions, expected results and numerical gates in advance. Use independent verification across nodes and real-node lab; fixtures explicitly labeled until full dependencies built. No claim of election security from simulations alone; review cryptographic protocol and assumptions.

## Definition of done

A–I integrated and validated after resolving anonymous authorization, distinct correct-ballot confirmation, agreed snapshot/ledger/finality, exact turnout/denominator/abstention/multiple candidate rules, supermajority uncertainty treatment, dispute investigation/reruns, challenge lifecycle, mandatory election liveness assumptions and succession/recovery. P12.7 defines moderation/discipline/appeals; P12.9 defines recovery; P12.10 tests integrated operation. Next scoped design: P12.7. No application code or tests changed here.
