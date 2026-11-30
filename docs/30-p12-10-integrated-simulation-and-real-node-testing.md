# P12.10 — Integrated simulation and real-node testing

**Status:** A–H product and validation scope agreed, 2026-11-29. Completes the ten P12 product-design scopes, not the technical architecture, implementation or acceptance tests. Parent [Doc 20](20-p12-organic-communities-working-design.md); all scoped specifications [21–29](20-p12-organic-communities-working-design.md#scoped-p12-specifications) apply. No authorization for the local development agent to begin P12 implementation. The maintainer and design/research assistant first complete the technical review below.

**Technical dependency:** [Doc 40](40-p12-technical-community-division-dormancy-and-recovery.md) records decisions 71–80. Integrated validation must distinguish ordinary social availability, political leadership recovery and technical certified continuity, including partitions, seat contraction through vacancies and new-ID successors where same-ID revival cannot be authorized.

**Technical follow-up:** [Doc 41](41-p12-technical-integrated-simulation-and-real-node-testing.md) records agreed decisions 81–90, including reproducible behavioral simulation, accelerated clocks, fault injection, progressive scale, physical-device validation, versioned acceptance gates and dependency-aware implementation. No measurements, tests or production implementation are authorized by this record; architecture consolidation and explicit roadmap approval remain separate steps.

## A — Simulation architecture

Extend existing OSP simulation tools (including osp-world and osp-crowd, subject to code audit) rather than inventing a separate incompatible model. Reuse real verification, admission, work, election and state transition code wherever the mechanism is under test. Simulate behaviours (casual readers, active contributors, writers, moderation/governance work, inactivity and dishonest participants), not predetermined earned roles or outcomes. A fixture may deliberately establish preconditions for an isolated test; label it and replace it with actual mechanisms for integrated acceptance.

Three complementary layers:
- Accelerated simulation: reproducible populations, social behaviour, independent node views, clock and multi-year lifecycle.
- Real-node lab: actual processes, storage, cryptography, synchronization, transports and controlled failures.
- Physical devices: actual phone journeys and representative home-node hardware, resource use and accessibility.

Audit available simulator clocks, transports, persistence and instrumentation before choosing extensions. Define deterministic seeds, scheduling/clock semantics, workload, topology, observability and limits. A simplified model can inform design but cannot prove real protocol correctness. Exploratory measurements determine sensible starting values; freeze each measured acceptance gate before running it. Investigate failures, record corrections and explicitly version any changed gate.

## B — Normal community lifecycle

Start with ordinary signed posts, community-interest tags, follows and reshares, no established communities. Independent nodes discover sustained overlapping interests, suggest existing communities where appropriate or coordinate voluntary formation. Some suggestions must remain unformed because interest, founders or approval are insufficient. Test actual electorate qualification, agreement, founding election and atomic independent activation. Subscribers consent to hosting, perform checked work and earn/renew standing. Test Writer recognition, sponsorship, nested discussions, reports/appeals, governance, leadership growth, leaving and rejoining. A node's work continues with the app closed; do not require constant human activity.

Use accelerated years for sustained growth, quiet small communities, seasonal activity, decline, specialization and same-purpose forks, dormancy and legitimate revival. No guaranteed success for each group. Measure suggestion precision/recall, eligible formation completion and failure reasons, work opportunities/renewal in low demand, peer dependence, leadership and resource adaptation, continuity and honest incomplete history. Check independent IDs/authority and author-owned posts, privacy and absence of automatic migration.

## C — Hostile participants and coordinated abuse

Distinguish disposable newcomers from established members who legitimately earned standing and then behave dishonestly; neither distinct keys nor machine count proves unique humans. Explore hostile population proportions 1%, 5%, 10%, 20%, 33%, 50% (not security claims); vary coordination, influence, resources and which roles or records are targeted. Include dishonest majority cases as boundary tests when useful.

| Scenario | Measure/check |
| --- | --- |
| Disposable identities, collusive vouchers and bogus hosting | Cost/time/independent work required to gain illegitimate influence; rejection of fabricated evidence |
| Spam and abusive sponsorship | Resource cost, admission controls, targeted restrictions and legitimate newcomer access |
| Coordinated reports | False and justified temporary hides, expiry, independent proof, dismissal and review |
| Abusive moderators/founders | Scope, authority checks, impartial appeal, mandatory confidence elections without leader veto |
| Dishonest voting/issuance/validation | Duplicate/unauthorized ballots, invalid snapshots, conflicting results, missing/misrecorded ballots and unresolved disputes |
| Floods, selective withholding and stale/replayed records | Bounded queues, recovery, privacy and effect on legitimate traffic |
| Hostile legitimate majority | Distinguish procedurally valid undesirable decisions from fraud; exit/fork remains available |

Measure cost and actual harm before adding restrictions that burden honest participants. No promise that a legitimate hostile majority makes good decisions, or that one-identity voting equals one-human voting. Test the stated fault assumptions, not unconditional Byzantine resistance.

## D — Network failures and recovery

Randomly disconnect 10%, 25%, 50%, 75%, 95% of machines as exploratory conditions; additionally target scarce content, leaders, eligible issuers and essential governance replicas. Distinguish phone disconnection, node outage, deliberate leave and permanent loss. Test author offline, all moderators offline, all founders offline, 30-day outage/expiry, resource pressure, restart, damaged/missing state and rejoin. Social operations continue wherever authorized and available; automatic temporary protection only when its proof is verifiable; no invented authority.

Partition a 100-member community into 60/40 as an illustrative case; vary other sizes, durations, asymmetric reachability, clock skew and stale evidence. Both sides can perform valid ordinary social actions; neither may finalize conflicting authoritative governance. Elections without sufficient agreement/certification remain unresolved. Verify reconciliation of threads/replies, deletes and tombstones, moderation and reversals, vouchers/expiry, frozen electorates, ballots/validations, leadership and recovery. No last-arrival-wins governance. No resurrection of deleted content. Test conflicting histories, concurrent revival and complete leadership loss under the explicit technical fault/reachability assumptions. Prefer delayed governance to incompatible authoritative outcomes.

## E — Scalability and resource consumption

Explore communities with 5, 20, 100, 1,000, 5,000 and 10,000 subscribers; 100,000 as an exploratory scalability target, not a promised deployment size or mandatory full physical-node test. Also vary simultaneous subscriptions (including dozens), active writers/readers, threads, depth, reply bursts, elections and concurrent ordinary OSP/media workloads. Record actual number of simulated vs real participants, recognized electorate size and active workload. Use the standard Home Node as primary efficiency benchmark; Hunter and Creator profiles may offer additional storage, discovery or serving capacity, not minimum participation requirements.

Measure per-node CPU, memory, disk/index growth, bytes and rates, connection and queue counts, latency, replication/repair and availability, energy where measurable on physical hardware. Also measure founder/author load concentration, fairness, cold-start/catch-up, verification costs and workload effects on phone, Universe and media. Aim for bounded routine per-node work rather than full population fan-out; explicitly measure operations inherently scaling with electorate/history. Owner resource controls and independent holds remain effective. Establish hardware, workload, baseline and numerical pass/fail limits after exploratory measurement; no invented benchmark results.

## F — Physical devices and real-node testing

Extend the existing lab: Linux processes/VMs, representative ARM64 SBC, physical Android phones and iPhones, remote nodes on independent internet connections when available. Test same-router and separate networks, bandwidth limits, applicable direct/relayed/private paths, outages, restart and concurrent media/community synchronization. Preserve OSP privacy; never bypass transport policy for a passing result.

Full phone journeys: discovery, explicit subscription, actual checked work and earned Reader membership, sponsored/eligible publishing, nested replies, reports/appeals, anonymous voting and private validation, phone disconnect separately from home-node outage, catch-up/recovery and clear incomplete/stale state. Test device accessibility, responsiveness and navigation, durable intent/retries, no duplicate actions, no protocol details in normal screens. Endurance runs with app mostly closed measure memory/database growth, cleanup, CPU, stability and unattended responsibilities.

Every major mechanism needs both simulation and real-node validation; app-facing features additionally need physical phones, not solely API/emulator tests. Record missing hardware or connectivity as an outstanding gate, not a pass. Independent external testers welcome, not a prerequisite for P12 technical acceptance.

## G — Acceptance and dependencies

| Scope | Required result |
| --- | --- |
| P12.1 | Meaningful organic discovery and consent |
| P12.2 | Independently verifiable founding and identity |
| P12.3 | Bounded distributed synchronization/hosting |
| P12.4 | Legitimately earned and maintained standing |
| P12.5 | Independently admitted distributed nested discussions |
| P12.6 | Anonymous, independently verified electoral outcomes |
| P12.7 | Scoped moderation, discipline and impartial appeals |
| P12.8 | Responsive accessible Front Page and durable intent |
| P12.9 | Independent forks and legitimate recovery/revival |
| P12.10 | Integrated lifecycle, adverse conditions and real-device operation |

Each component has isolated tests, cross-component dependencies and final acceptance. A fixture cannot establish that its substituted dependency works. In particular, founding activation requires real electoral proof; standing requires actual checked hosting work; governance requires valid membership and fixed electorate; moderation and recovery require historical authority. Do not confuse passing unit tests with integrated completion. Regression-test ordinary posts, replies, follows, reshares, private reading, Universe, media, machine reputation, consent, deletion and transport privacy.

Record commit/build, scenario/seed, hardware, topology, clock, workload, baseline, predefined expected results and measured limits, actual results (including failures), missing dependencies, corrections, reruns and changed gate versions. Preserve logs with private data redacted. No silent threshold tuning or unsupported claims of passing.

## H — Consolidation, technical review and handoff

The maintainer agreed that the **design/research work is performed before handing P12 to the local development agent**. Product design is complete at the level of Docs 20–30. This is not a final wire protocol or development authorization. Consolidate Doc 16, the proposed ADR 0041 and the P12/P13 navigation revision to ADR 0031 explicitly, preserving the current Product Alpha behavior until implementation. Reconcile the product roadmap and distinguish the later public release gate from P12 communities.

### Mandatory pre-implementation technical design

The maintainer and design/research assistant audit the actual repository and review one technical area at a time. For each, establish existing code and ADRs at a recorded commit, what is actually built/tested vs proposed/in progress, reuse/extend/build options, external references and constraints, tradeoffs, recommendation, explicit maintainer decision, interfaces and test/dependency implications. Record decisions through the normal ADR process. Review relevant open-source implementations (including Bitsocial/Plebbit where applicable), licensing, security, maintenance, Rust/ARM64 compatibility and resource cost before adopting code. Candidate mechanisms such as Semaphore or blind signatures are research options, not approved dependencies. Do not invent measurements or assume code is merged/passing.

| Review area | Required outcome before handoff |
| --- | --- |
| Existing OSP infrastructure | Audited signed objects/identity/revocation, transport, local trust/work, swarms, storage holds, discovery, sync, app APIs and simulators; identify dependency status including ADR 0023/0026 |
| Discovery and formation | Tag parsing, overlapping groups, bounded discovery, opt-in coordination and founding bootstrap |
| Distributed records and identity | Canonical encoding/IDs, signatures, historical proofs, scope permissions, incremental sync, conflict semantics, clocks, retention and resource bounds |
| Hosting and membership | Verified work, independent vouchers, renewal/expiry and low-demand opportunities, bootstrap and state derivation |
| Elections and governance | Anonymous entitlement and ballot proof, electorate/ledger agreement, threshold/turnout semantics, individual validation/disputes, fault assumptions and finality |
| Discussions | Placement eligibility, distributed thread topology, nested reply sync, privacy, deletion and bounded history |
| Moderation | Report proof/privacy, temporary and lasting actions, authority, discipline, appeals and conflict handling |
| Recovery | Vacancies, seats/quorum, historical electorate bootstrap, concurrent recovery and continuity |
| Resource management and UI | Scarcity/retirement, scheduling, budgets, phone-node contracts, offline UX, hardware targets |
| Test architecture | Existing tool reuse, actual mechanism coverage, reproducible workloads, exploratory values and acceptance-gate method |

Technical review may identify a need for bounded research prototypes; agree their scope before implementation, and do not treat them as production features. Existing independent backlog work may continue. The local agent should receive resolved architecture, protocol contracts and dependency-aware tasks, not be asked to choose core product or architecture on its own. Escalate newly discovered architectural gaps to the maintainer rather than silently changing scope.

### Provisional development phases (not an execution order yet)

1. Complete the technical research and existing infrastructure review **here, before local-agent handoff**.
2. Community discovery, identity and signed record foundations.
3. Distributed hosting, synchronization and membership qualification.
4. Anonymous electoral mechanisms and founding agreement (research/interfaces may need to precede phases 2–3).
5. Publishing, sponsorship and nested discussions.
6. Governance, moderation, discipline and appeals.
7. Division, dormancy and recovery.
8. Front Page and incremental device integration.
9. Integrated simulation, hostile testing and real-node validation.

Testing accompanies every implementation phase. Resolve cycles/dependencies, define vertical slices, exact prerequisites, tests, files/interfaces and exit conditions after the technical review. Distinguish agreed requirements, working numerical values to measure, and unresolved decisions. Do not hand the provisional sequence to the agent as a final task list.

**Handoff gate:** all material architectural decisions and dependency status recorded; scoped implementation tasks with explicit inputs/outputs, acceptance requirements, allowed exploratory measurements, privacy and regression obligations; maintainer approves the final roadmap. No production P12 development before that approval.

## Definition of done

Product-design scope A–H is agreed. Technical design and approved implementation roadmap are the next separate stage. P12 implementation is complete only after all individual and integrated gates pass, including real-node and physical-device evidence. No code, simulation or performance result is claimed by this document.
