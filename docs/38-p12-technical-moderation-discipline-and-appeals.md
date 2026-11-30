# P12 technical review 8 — moderation, discipline and appeals

**Status:** Decisions 51–60 agreed in maintainer discussion, 2026-11-29. Working architecture, not accepted ADRs, a finalized wire specification, test results or authorization to implement. Product scope [Doc 27](27-p12-7-moderation-discipline-and-appeals.md). Dependencies [Doc 32](32-p12-technical-identity-and-governance-history.md), [Doc 33](33-p12-technical-consensus-and-recovery.md), [Doc 34](34-p12-technical-subscriptions-sync-and-hosting.md), [Doc 35](35-p12-technical-standing-and-sponsorship.md), [Doc 36](36-p12-technical-thread-admission-and-replies.md), [Doc 37](37-p12-technical-electoral-ledger-and-governance.md). Handoff gate [Doc 30](30-p12-10-integrated-simulation-and-real-node-testing.md).

## 51 — Signed community moderation records (agreed)

Reuse OSP signed-record infrastructure, community-scoped authorization, canonical agreement records and synchronization. Formal action identifies community, exact target, applicable rule/version, action, justification, approving identities, effective time/expiry and required signatures. Verify applicable authority and historical evidence independently; missing proof is not proof of invalidity. Founders acting as moderators have identical limits; count each identity once. No central moderation server, founder override or community-wide consensus for routine actions. Preserve local mute/block, original author Delete, protocol abuse protection and independently authored replies as distinct mechanisms. Community moderation is not network-wide deletion or discipline. Specify bounded schemas, signing domains, historical authority, causal references, private evidence commitments and time/expiry semantics before implementation.

## 52 — Private reports and anonymous threshold proofs (agreed)

Reuse preferred Semaphore membership proof candidate (Doc 37), conditional on cryptographic review. Detailed report, explanation and reporter identity are visible to authorized moderators only. Independently verifiable anonymous proof binds community, exact contribution, reporting cycle and eligible recognized-member snapshot; contribution/cycle-specific nullifier counts each eligible member once. Threshold proof can trigger temporary hide without any moderator online. Subscribers' reports and automated flags remain private review inputs, cannot count toward threshold. No automatic guilt, reputation loss or discipline. Dismissed evidence cannot re-trigger same hide. Illustrative scaling values in Doc 27 remain examples, not final formula. Define snapshot, counting window, scope, withdrawal, proof expiry, linkage between detailed report and public proof, and anti-replay/incident deduplication. Keep reporter identity and timing/linkability protections; no claim Semaphore alone makes reports anonymous. Test coordinated abuse by established members, not just disposable accounts. No additional cryptographic system selected.

## 53 — Bounded temporary hides and expiry (agreed)

Member-threshold hide: maximum 24 hours. One moderator: maximum 72 hours. If a moderator escalates a member hide, combined maximum 72 hours measured from initial hide for the incident, not 24+72 hours. These are agreed starting limits, not measured results. No restarting the clock through retransmission, repeated reports or cycling authorities; same dismissed evidence cannot restart hide. Two distinct moderators may authorize separate permanent removal. Expiry restores visibility automatically if no other valid restriction or original author deletion applies, even with all moderators offline. Define stable incident reference, independently verifiable start/cutoff, clock skew, concurrent first hides, genuinely new evidence, expiry notifications and stale-node recovery. No local arrival time as globally authoritative incident start. Test deadline enforcement and abuse of renewed incidents.

## 54 — Matching collective approvals (agreed)

Reuse canonical proposal and exact-hash signatures from Doc 32. Two people approving different grounds, targets or sanctions do not constitute agreement. Pending proposal adds no authority. Verify distinct eligible signers and applicable historical authorization, rule/version, decision, duration and reference roster. Required authority:
- Warning or temporary moderator hide: one moderator.
- Permanent community content removal: two distinct moderators.
- Targeted temporary participation restriction up to seven days: two distinct moderators.
- Extended participation restriction up to 30 days, or Writer revocation until reinstatement: at least two-thirds of applicable moderator roster.

Founders count once; exact denominator, minimum and conflict/recusal policy, approval validity/cutoff and combined restriction limits still require specification. No routine governance consensus per moderation action; distinguish collective signature verification from roster certification.

## 55 — Deterministic moderation precedence (agreed)

Derive current enforcement from verified records, not most recent arrival or timestamp. Maintain incremental indexed SQLite projection, update on relevant records and expiry; underlying records remain verifiable.
- Moderator dismissal supersedes report-triggered hide for the same incident.
- Independently justified valid formal moderator hide is distinct from dismissal of reports.
- Authorized permanent removal takes precedence over temporary hide.
- Authorized appeal explicitly supersedes challenged action.
- Original author Delete is never reversed by moderation restoration.
- Delayed delivery of expired action does not restart expiry.

Equally authorized genuinely conflicting decisions go to review. Define safe interim enforcement, causal references, conflict and supersession rules, independence of grounds, reopening and stale catch-up; do not claim identical results for nodes that have different available evidence. Same verified records under same protocol/time reference should converge. Preserve unrelated placements, independently authored descendants and placeholders. Formal closure authority and cutoffs still open (Doc 36).

## 56 — Narrow privilege restrictions (agreed)

Layer scoped restrictions over ordinary role permissions; record affected member, exact privilege(s), authorization and expiry. A thread-start restriction does not itself prevent replies, reading, hosting, earning standing, voting or appeals. Check indirect routes such as sponsorship and inherited roles; no bypass of valid restriction. Temporary restrictions expire automatically, returning otherwise eligible privileges without new moderator approval; permanent Writer revocation requires formal reinstatement, not erasure of work or membership. Distinguish standing lapse, integrity invalidation and formal discipline. No ordinary sanction disenfranchises. Define combined/repeated restriction limits, reinstatement, office implications, overlapping actions and historical validation of earlier legitimate contributions. Exclusion requires certified membership election (59).

## 57 — Independent appeal panel selection (agreed)

Derive deterministic selection order from appeal identity and certified eligible moderator roster. Exclude original decision-makers and conflicts; select first three eligible accepting within defined response window, replacing refusals/recusals/unavailable reviewers in order. Neither appellant nor original decision-maker chooses panel; no first-response race or repeated appeals to grind for preferred panel. Two of three matching approvals decide. If insufficient impartial moderators, escalate to impartial founders; two-thirds of eligible impartial founders with minimum two agreeing, excluding earlier decision-makers and other conflicts. Further appeal from moderator decision to founders remains available. If insufficient impartial founders, exceptional membership-election fallback via Doc 37, not routine third review. Temporary action expiry continues normally.

Specify canonical non-grindable appeal identity, fixed roster/reference, response windows, shared evidence of acceptance/nonresponse and replacement, certified selection where necessary, conflict challenges and recusal, appeal deadlines and fallback electorate/threshold. Deterministic ordering alone cannot establish agreement about who responded or is unavailable; reuse existing certification where needed rather than introduce a second consensus protocol. No central appeal administrator. Preserve affected party's evidence access and opportunity to respond.

## 58 — Enforceable appeal dispositions (agreed)

Matching signed decision references original action, rule/version, reasons, appropriate evidence and authorized reviewers. Uphold retains lawful original effect; modify applies authorized revised effect without bypassing severity authority; overturn removes challenged restriction; return for review initiates impartial review where authorized. Valid appeal directly supersedes challenged action, no original decision-maker assent. Prioritize synchronization of appeal decisions and enforce independently. Prevent reimposition using same evidence, no extension through appeal delay. Overturn restores content only where available and not otherwise deleted/restricted; never resurrect author Delete. Good-faith reversal alone is not misconduct. Define competing dispositions, review hierarchy, effective time, urgent relief, evidence scope/retention, notice and stale reconciliation. No requirement that every enforcing node sees private investigations.

## 59 — Permanent exclusion by membership (agreed)

Two-thirds of moderators approve exact justified exclusion proposal; give affected person notice, relevant evidence and opportunity to respond. Present privacy-safe case and response to recognized membership; only a certified anonymous general membership election can authorize permanent exclusion. Require two-thirds decision threshold, protected by dynamic validation under Doc 37. Exact denominator and minimum turnout still open; do not equate two-thirds with two-thirds of all eligible identities without explicit policy. Affected member retains vote including in their own exclusion election, and all other election eligibility remains frozen. Exclusion takes effect only on verified certified outcome, not proposal. Retain wider OSP identity, reputation, relationships, original posts and publicly accessible reading. Define exclusion's subscription/hosting implications, notice, evidence minimization, transition and re-entry. No unilateral or routine moderator disenfranchisement.

## 60 — Appeal of membership-authorized exclusion (agreed)

Excluded person retains access to appeal and relevant adverse evidence regardless of membership/subscription. Impartial review panel assesses procedural errors, wrong evidence, conflicts or relevant new evidence. If sufficient grounds, automatically initiate new membership election; original decision-makers cannot veto. Only membership may overturn its earlier certified exclusion, not ordinary appeal panel. On successful restoration, recognized membership/voting rights restored, earned standing preserved, Writer privileges restored if otherwise eligible and not separately restricted; ordinary renewal requirements apply, former leadership office not automatically restored. Define exact review panel authority/composition and escalation when impartial reviewers unavailable, evidentiary threshold, election electorate/choices/majority/turnout, treatment of appellant's participation in appeal election, deadlines, retry and inconclusive outcomes, appeal access/privacy and re-entry. Do not silently reuse original exclusion threshold for reversal without policy agreement. No promise of guaranteed progress without available reviewers and technical quorum.

## Remaining gates and verification

Resolve record schemas, receipt/time/cutoff semantics, report threshold/window and proof contract, privacy boundaries, moderator rosters/approval conflicts, combined restriction limits, closure authority, impartial panel selection and evidence access, appeal and exclusion policy, action precedence and retention/compaction. Integrate leadership accountability with Doc 37 (no founder veto). Private investigations and limited historical records, public-to-appropriate-scope enforcement proofs, safe explanations. Protect sensitive evidence and affected person's access; no permanent public disciplinary dossier. Existing author deletion, scoped synchronization, storage limits and ordinary OSP controls remain intact.

Test under offline moderators, repeat/false reports, collusion, overlapping roles, partitions, delayed expiry/reversal, same content in multiple communities, nested replies, conflicting author/moderator actions, stale proof, panel manipulation, exclusion/appeal and leadership abuse. Measure privacy leaks, false hides, review/restore delay, queue/backlog, CPU/storage/network overhead. Set explicit acceptance marks after exploratory measurements and before acceptance tests; no tests performed or dependencies/code changed by this document.

Next: P12.8 technical review — Front Page interface ([Doc 28](28-p12-8-front-page-interface.md)).
