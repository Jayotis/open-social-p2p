# P12 technical review 3 — distributed agreement, roster transitions and recovery

**Status:** Architectural directions 6–10 agreed in maintainer discussion, 2026-11-29, following [Doc 32](32-p12-technical-identity-and-governance-history.md). Preferred consensus architecture and first library candidate only; not a final wire protocol or dependency selection; Malachite is tested first ([Doc 42](42-p12-build-plan.md), trial 1b). Product scope [Doc 26](26-p12-6-electoral-ledger-and-governance.md), [Doc 29](29-p12-9-community-division-dormancy-and-recovery.md). Build plan [Doc 42](42-p12-build-plan.md).

## 6 — On-demand Byzantine fault-tolerant agreement (agreed direction)

Prefer Tendermint-style BFT consensus for authoritative per-community governance revisions. Evaluate [Malachite](https://github.com/circlefin/malachite), a Rust consensus engine, as the first candidate (trial 1b passed and the maintainer gave the go on 2026-11-30: its core crates are adopted for stage 7; [report](testing/p12-trial-consensus.md)); reuse its consensus core if its API, license, dependency tree, security and toolchain/ARM64 compatibility meet OSP requirements. Compare alternatives if necessary. Raft is insufficient for independently operated potentially Byzantine nodes; HotStuff-style consensus is an alternative for evaluation if warranted. No cryptocurrency, blockchain platform, continuous block production, external validator service or replacement OSP transport. Use existing OSP identity, privacy, transport, storage and synchronization where appropriate; adapter design and protocol compatibility remain open.

Consensus operates on demand for authoritative revisions, including necessary roster updates, not ordinary content, hosting, membership renewals or routine moderation. Persist the required voting, locking and round state across restart. Automatic technical certification is distinct from human political approval and anonymous elections, as in Doc 32. Initially all recognized member identities are eligible; one identity has one certification weight, not one per device. No leadership-exclusive certification.

Under the conventional equal-weight Tendermint model, a fixed roster of n requires floor(2n/3)+1 votes, assuming less than one-third Byzantine voting weight and protocol-specific network/liveness assumptions. Examples: 3 requires 3; 5 requires 4; 7 requires 5; 20 requires 14; 100 requires 67. These illustrate the preferred model, not finalized quorum or minimum roster requirements. Unavailable and uncooperative nodes can block progress; quorum safety does not guarantee liveness. A roster of three tolerates no unavailable certifier. Do not confuse this strict technical quorum with political two-thirds or electoral validation requirements.

## 7 — Certified automatic roster transitions (agreed)

Distinguish current recognized membership from the currently certified technical roster. Freeze the roster for each consensus height/round under the chosen protocol; no opportunistic selection of whoever is reachable. Existing certified roster agrees the replacement roster from independently verified membership evidence; it takes effect at a specified subsequent revision, with no overlapping authoritative successor paths. Batch changes where practical. No human founder approval for ordinary roster maintenance; no special technical veto for officeholders.

New Readers qualify for a subsequent update; renewals maintain eligibility; actual expiry or voluntary departure supplies evidence for removal. Temporary unreachability does not constitute departure. Respect frozen political electorates separately. Explicit withdrawal ends local participation promptly even if the remaining roster cannot certify removal. Need deterministic evidence cutoff, admission/removal timing, key authorization, proof availability, reliable reconfiguration and bootstrap. Malachite's per-height validator-set interface is a candidate integration point, not a verified OSP adapter.

## 8 — Prevention of quorum-loss stalls (agreed direction)

Proactively certify necessary roster changes instead of waiting for the next substantive governance action. Use approaching voucher expiry to schedule maintenance and expedite explicit departure where practical; exact batching and scheduling policies remain open. Temporary outage: retry and synchronize. If quorum cannot progress, leave governance pending/limited, preserve last independently verified authority and continue authorized social activity. Never lower threshold or remove identities simply because their nodes are unreachable; a partition is indistinguishable from permanent loss by a timeout alone. A founder vacancy and a lost technical quorum are distinct problems.

## 9 — Recovery pathways (agreed)

1. Restore the previous certified quorum and resume ordinary consensus if possible.
2. Follow a valid previously certified recovery/dormancy procedure when available, preserving the original ID and verifiable lineage under its stated fault assumptions.
3. If the previous quorum is permanently lost and there is no legitimate certified continuity pathway, preserve surviving records and offer voluntary founding of an independent successor with a new ID. It may reuse name, tag, purpose and voluntarily adopted rules, and include a historical reference, but does not inherit authority or transfer other people's posts, membership or private records automatically.

Do not treat silence, elapsed time, historical membership alone, local popularity or a locally trusted checkpoint as globally unique authority. This qualifies Doc 29's same-ID recovery aspiration: historical evidence and resumed work may qualify participants but cannot replace consensus continuity on their own. Do not claim every community can survive permanent quorum loss.

## 10 — Planned dormancy (agreed direction)

Before losing the current quorum, certify a dormant-state checkpoint and a transition to a viable roster of willing qualified custodians using the ordinary certified reconfiguration mechanism. Preserve founding identity, latest governance revision, necessary historical membership evidence and authorized recovery terms within voluntary resource limits. No permanent separate emergency committee. The old roster relinquishes authority at the certified transition; the new roster has technical continuity authority only, not additional political rights. It may retain proof, certify appropriately qualified returning members and necessary roster changes; it cannot appoint itself leadership, bypass elections or unilaterally change rules. Returning members requalify under Doc 29's requirements; expand the roster as appropriate and certify return to active status. Preserve ID and surviving legitimate records, not a promise of complete media retention. If the dormant roster itself loses quorum, the same recovery limits apply.

Example: 20 certifiers (14 required in the illustrative model) may certify a transition to seven willing qualified custodians (five required thereafter), but only while the original quorum can still certify a valid transition. Seven is not an agreed minimum. Exact eligibility while ordinary vouchers expire, minimum viable roster, transition criteria, authority limits and recovery proof remain open. No automatic dormancy based on local reachability. Do not allow former members to regain governance by historical status alone.

## Scope boundary and remaining gates

The maintainer agreed to stop expanding exceptional recovery research at this stage and return to everyday P12.3 operation. Carry these unresolved matters into the pre-development roadmap rather than invent a new recovery authority:
- Validate Malachite's actual core interface, maintenance, license, Rust minimum version, dependency/advisory cost, ARM64 build/performance and integration with OSP's bounded transport and durable storage; no library version or dependency adopted.
- Specify exact consensus and reconfiguration contract, quorum/minimum roster/fault assumptions, bootstrap, evidence cutoff, valid value/authority checks, crash-safe voting, proposer scheduling, network liveness, state retrieval and catch-up. Assess cost across small and large communities.
- Design dormant eligibility/authority transition and recovery verification; assess historical signing-key compromise and forward-secure or scoped certification keys if necessary. No additional cryptographic key scheme selected.
- Test conflicting proposals, partitions, dishonest voting, roster churn and loss, restart, old-history catch-up, planned dormancy and successor formation. Set measurable acceptance gates in advance. No tests run and no production code changed.

Research pointers for later verification: [Tendermint consensus specification](https://docs.tendermint.com/master/spec/consensus/), [HotStuff paper](https://arxiv.org/abs/1803.05069), [Malachite source](https://github.com/circlefin/malachite), [etcd disaster recovery](https://etcd.io/docs/v3.5/op-guide/recovery/). These are reference candidates, not claims of completed integration or an independent library audit.

Next: P12.3 technical review — subscriptions, synchronization and distributed hosting ([Doc 23](23-p12-3-subscriptions-synchronization-and-hosting.md)). Revisit unresolved consensus and recovery gates before the final dependency-aware roadmap is approved.
