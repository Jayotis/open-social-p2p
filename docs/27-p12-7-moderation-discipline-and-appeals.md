# P12.7 — Moderation, discipline and appeals

**Status:** A–I scoped design agreed in maintainer discussion, 2026-11-29. Approved for building 2026-11-29, in the order of [Doc 42](42-p12-build-plan.md); not yet implemented. Numerical limits are working starting values to evaluate, not measured production limits. Parent [Doc 20](20-p12-organic-communities-working-design.md); dependencies [Doc 23](23-p12-3-subscriptions-synchronization-and-hosting.md) synchronization, [Doc 24](24-p12-4-layered-standing-and-sponsorship.md) standing and sponsorship, [Doc 25](25-p12-5-thread-admission-and-nested-replies.md) placements/replies, [Doc 26](26-p12-6-electoral-ledger-and-governance.md) elections. P12.8 supplies Front Page UX, P12.9 recovery and P12.10 integrated validation.

**Technical dependency:** [Doc 37](37-p12-technical-electoral-ledger-and-governance.md) records the anonymous electoral ledger, target-specific confidence-register and mandatory election initiation direction. Reuse these for membership accountability and exceptional electoral pathways; exact exclusion/appeal policy and report-threshold privacy remain open.

**Technical follow-up:** [Doc 38](38-p12-technical-moderation-discipline-and-appeals.md) records agreed decisions 51–60, including the combined 72-hour maximum hide from initial incident, two-thirds moderator approval to propose exclusion and certified two-thirds membership decision to exclude, and membership-only reversal of exclusion after impartial review. Anonymous reporting proofs use Semaphore V4 through OSP's own wrapper (trial 1a passed that way, 2026-11-30; Doc 42 stage 10.0). Exact thresholds, denominators, proof contracts and remaining policy gates are identified there.

## Objective

Communities protect their discussions and regulate participation under their established rules, while authors retain ownership and moderators remain accountable to the membership. Reactive moderation, not collective publication preapproval. Community actions never become network-wide deletion, global reputation sanctions or project-wide bans merely because the community has issued them. Preserve existing ordinary OSP author controls, signed deletion, privacy, safety and protocol-level abuse protections. Distinguish community decisions from private local block/mute and automatic rejection of malformed records or resource-abusive traffic.

## P12.7A — Moderator authority and limitations

Founders inherit Moderator responsibilities but, when moderating, are subject to exactly the same limits and appeal procedures as other moderators. Authority exists to enforce established community rules, not personal preferences. Criticism of leadership is not by itself misconduct. Address an actual rule violation, not disagreement. No independent rule changes, deletion of another author's original OSP post, erasure of earned work or unilateral disenfranchisement.

A formal action is an accountable signed record identifying the community, affected contribution/participant, applicable rule and version, reason, deciding moderator(s), action, effective time and duration/expiry as applicable. Verify authority and restrictions at the appropriate decision time; distinguish missing evidence from invalid authority. A report or detection flag is not a finding of misconduct. Review authority, applicable policy version and handling of later rule amendments require exact technical treatment.

**Gate:** a founder cannot bypass ordinary moderator limits; unauthorized/out-of-scope actions do not take effect; formal decisions are reviewable and supported by the applicable rule.

## P12.7B — Reports, detection and member-triggered protection

Subscribers and recognized members may report a thread or reply, referencing the exact contribution, suspected rule and optional explanation. Reports identify the reporter to authorized moderators, not to ordinary viewers. Group duplicates and share moderation workload rather than require every moderator to investigate the same report. Malicious repeated reporting can itself be misconduct; mistaken or good-faith reports do not automatically justify discipline.

Moderators may configure local scripts for suspected repetitive advertisements, flooding, prohibited language, suspicious links or irrelevant content. Scripts flag for human review; no mandatory AI or centralized detection service. Automated detection alone cannot trigger a community-wide hide, removal or disciplinary action. Existing protocol-level automatic protections remain independent.

**Exception to human-only immediate moderation, agreed in discussion:** sufficient independent recognized-member reports automatically trigger a temporary community hide pending human review, including when every moderator is offline. Subscribers' reports and automated flags enter the queue but do not count toward the automatic threshold. Count each eligible recognized identity at most once per contribution; repeated reports, multiple devices and inherited roles do not add votes. An automatic hide is precautionary, not guilt, discipline, reputation loss or permanent removal.

Illustrative scaling values, not a selected formula:

| Recognized members | Distinct recognized-member reports for automatic hide |
| ---: | ---: |
| 5 | 3 |
| 20 | 3 |
| 100 | 5 |
| 500 | 10 |
| 1,000 | 15 |
| 5,000 | 25 |

During development establish a deterministic scaling rule, behavior for very small communities, eligibility/reference time, applicable reporting window, independence evidence, proof availability and withdrawal. Test coordinated established-member abuse as well as disposable accounts. Nodes must verify that a threshold has actually been reached without publishing reporter identities to wider audiences; this is an unresolved privacy/authorization design requirement, not an assumed capability. Do not require an online moderator to issue the threshold proof. Define deduplication, bounded queues and requests, dismissed-report suppression, and safeguards against reports being reused to rehide content. Do not treat an unverified count claimed by one peer as authority.

**Gate:** legitimate threshold reports produce a temporary hide despite moderator outages; automation/Subscriber-only reports cannot manufacture that authority; false/repeated/unauthorized claims fail; reporter privacy and resource bounds hold.

## P12.7C — Temporary hides, restoration and permanent removal

Two routes to a temporary hide: verified member report threshold or one eligible moderator acting under a specific rule. Notify the author of the action, rule/reason, expiry and review route without exposing private reporter identities. Pending review is not a permanent finding.

| Action | Working authority | Working maximum duration |
| --- | --- | --- |
| Member-triggered precautionary hide | Verified independent report threshold | 24 hours |
| Moderator-authorized temporary hide | One moderator | 72 hours |
| Permanent community removal | Two distinct authorized moderators agreeing | No automatic expiry; subject to review/appeal |

A moderator may dismiss reports and restore content, or issue an independently justified moderation action. Temporary hides expire automatically; repeated reports or repeated actions must not continually restart deadlines. A report hide can lead to a formal moderator hide, but define the combined deadline and escalation rule so that cycling between types cannot create indefinite suppression. Do not repeatedly rehide a dismissed contribution with the same allegations; handling genuinely new evidence needs a defined procedure. If permanent removal cannot be authorized, a temporary hide must not silently become permanent.

**Agreed:** two moderators, including the original deciding moderator if still eligible, suffice for permanent content removal; no two-thirds of the entire moderator roster required for every post. They must agree on the same contribution, grounds and removal decision; one identity cannot count twice as Founder and Moderator. Removal applies to the selected community placement/reply only, not the original OSP post, other communities or the author's other contributions. Distinguish removal from thread closure (Doc 25), author deletion and local filtering. Closure authorization/cutoff and treatment of independently authored descendants require detailed design; do not infer power to delete descendants from authority over a parent. Preserve independent authorship and appropriate placeholders. An appeal can reverse the removal.

Define effective times, expiry, combined hide/escalation limits, notice delivery to offline authors, historical verification, conflicts, dismissal/reopening, and precedence versus valid author Delete or appeal records. Restoration cannot resurrect an author-deleted object; lack of an available retained copy is not an authorization to fabricate it. Exact hide durations remain working values to validate.

**Gate:** temporary actions expire without human reversal; repeated reports cannot indefinitely hide; one moderator cannot permanently remove; two distinct valid approvals are independently verifiable; other placements remain unaffected; valid restoration propagates.

## P12.7D — Proportionate discipline and membership exclusion

Content removal is separate from discipline of the author/sponsor. Address actual misconduct; do not automatically restrict every privilege. Warnings are available but not a mandatory prerequisite for serious cases. Sponsorship accountability is scoped to the sponsored contribution (Doc 24). Ordinary discipline preserves reading, useful hosting/distribution, technical standing, recognized membership, voting and appeals. Restrict only specified publishing/replying/sponsorship privileges. No erasure of legitimately earned community, social or machine work. Integrity failures (forged work, compromised keys) remain separate.

| Action | Working authority | Working duration |
| --- | --- | --- |
| Formal warning | One moderator | Recorded, with bounded retention |
| Temporary thread-start/reply/sponsorship restriction | Two distinct moderators | Up to 7 days |
| Extended participation restriction | Two-thirds of moderators | Up to 30 days |
| Permanent revocation of Writer privileges | Two-thirds of moderators | Until formally reinstated |
| Permanent exclusion from membership | Certified general membership election | Permanent, subject to appeal |

Two-thirds means at least ceiling(2D/3) of the agreed applicable roster denominator D, counted once per identity. Exact roster/cutoff, conflicted decision-makers, minimum distinct approvals, reinstatement procedure, escalation/repeat restrictions and 7/30-day combined limits remain technical/policy gates. Permanent Writer revocation removes the corresponding publishing/sponsorship authority, not earned reputation or general voting rights. Define impact on inherited roles and ensure no per-thread sponsorship/moderator authorization bypasses a valid targeted restriction. Ordinary posting restrictions cannot silently become membership or voting exclusion. Keep existing P12.4 membership renewal/standing requirements distinct.

Permanent exclusion is exceptional. Moderators present a justified case to recognized membership; only a certified election under Doc 26 can authorize loss of membership and voting rights on disciplinary grounds. No founder/moderator unilateral exclusion, no manipulation of an already frozen electorate, no blanket wider-network ban. Public visitor reading remains available; independent OSP relationships/work/reputation remain. Decision threshold, turnout, protected electorate, evidence access, reinstatement/appeal of a membership-certified exclusion, re-entry safeguards and practical handling of excluded hosting/subscription permissions remain unresolved. Do not assume ordinary appeal panels can simply override a certified membership decision; define that relationship before implementation. Provide an effective right to challenge exclusion, including access to relevant evidence, without requiring retained membership to exercise that right.

**Gate:** targeted restrictions do not erase other rights or reputation, expiry is respected, no ordinary moderator action disenfranchises, membership exclusion requires independently verifiable certified decision and an effective appeal route.

## P12.7E — Independent moderator appeals

Every affected participant may challenge a formal moderation or disciplinary decision; support challenges to precautionary hides as part of review. Appeal references the decision and objection. Nodes select three eligible available impartial moderators; neither appellant nor original decision-makers choose the panel. Exclude anyone who made the original decision and anyone with a conflict; conflicted members withdraw. Founders acting as moderators are subject to the same exclusion rules. The appellant can review and respond to relevant adverse evidence, subject to privacy-preserving redaction/handling of unrelated personal information; no secret unchallengeable basis for a decision.

At least two of the three must agree on the same outcome: uphold, modify or overturn. Issue signed written reasons referencing applicable rules and evidence. A modification must not bypass the authority required for a more severe sanction. Further appeal to founders is available. Appealing a decision is not misconduct.

If three impartial moderators cannot be assembled, proceed directly to impartial founders (F), not an undersized or conflicted panel. Define selection/availability evidence, panel agreement, recusal, replacement, notice, filing/review deadlines, urgent relief, access to original evidence including author deletion constraints, and handling of competing appeals. Do not require the original decision-makers to cooperate for appeal initiation. Temporary restrictions continue to expire under their original deadlines while appeal pending; do not extend by delay. No automatic stay of every decision agreed.

**Gate:** original/conflicted decision-makers cannot decide appeal; two of three agree on exact disposition; affected person can respond; small community fallback and reversal operate; no punishment merely for appeal.

## P12.7F — Founder escalation and membership fallback

Founders are the final ordinary internal appeal level. Grounds include incorrect rule interpretation, relevant evidence overlooked, disproportionate discipline, procedural failure or conflict of interest. Review original decision and moderator appeal where one exists. Exclude anyone involved in either earlier decision and all other conflicted founders. Require two-thirds of eligible impartial founders, minimum two agreeing on the exact outcome. Possible outcomes: uphold, modify, overturn or return for a new impartial review. No modification that bypasses required authority.

When insufficient impartial founders are available to constitute a valid collective review, use the general membership through Doc 26 anonymous election as an exceptional final fallback, not routine third appeal. A community with three founders, two of whom issued a removal, cannot make the remaining founder the sole appeal authority. Define how nodes establish inability to assemble an impartial panel without letting delay or bad-faith recusals deny review; exact membership-fallback electorate, choices, decision threshold, turnout, initiation authority, privacy-safe evidence summary, deadlines and unresolved outcome procedures remain open. Integrate with mandatory election pathway; no reliance on discretion of the challenged leadership. Ordinary electoral validation requirements still apply.

Temporary actions expire on schedule regardless of unresolved appeal. Appeal resolution is itself verifiable and effective without the original decision-maker's assent. Consider outcomes that preserve authorship and privacy and distinguish an overturned decision from erased evidence. A membership-authorized exclusion's own appeal process is an explicit remaining gate (D).

**Gate:** two-thirds of impartial founders, at least two, is verified; prior participants excluded; small/conflicted community can access membership fallback; expired sanctions cannot be prolonged by pending appeals.

## P12.7G — Leadership accountability

All appointed/elected leadership ultimately accountable to membership. Grounds for reviewing a moderator include repeated unjustified actions, undisclosed conflicts, deliberate disregard of rules, abuse of reporting/discipline, refusal to implement valid appeals and sustained failure to perform responsibilities. A good-faith mistake or overturned decision alone is not automatically misconduct.

| Route | Working authority |
| --- | --- |
| Administrative moderator removal | Two-thirds of founders |
| Membership-triggered moderator confidence review | Doc 26 mechanism: 10% disapproval rounded up, minimum two; certified simple-majority retention election |
| Resignation | Moderator voluntarily relinquishes role |
| Loss of qualifying standing | Authority suspended, not automatically formal removal |

Member confidence pathway prevents founders from indefinitely protecting an abusive appointed moderator. Apply the Doc 26 challenge lifecycle and electorate requirements; resolve exact annual scheduling, retry/notice and administrative removal procedure. A removed Moderator returns to Writer status unless separately subject to valid restriction, retaining membership, voting, earned reputation and author-owned contributions. Founder office removal follows P12.6, not an administrative moderator-removal shortcut; specify effects of disciplinary restrictions on inherited duties and restoration. No automatic deletion or demotion from a report or a single overturned decision.

Nodes enforce certified removals and properly authorized administrative changes; former officeholders cannot issue new decisions under the revoked authority. Maintain historical decision verification and distinguish valid earlier actions from subsequently unauthorized actions. Define quorum/vacancy/recovery when offices or standing lapse (P12.9).

**Gate:** leadership remains accountable even when founders protect a moderator; authorized removal takes effect without former officeholder's assent; historical standing/content remain intact; distinguish temporary suspension and formal removal.

## P12.7H — Moderation records, visibility and synchronization

Transparent decisions, private investigations. Do not create a permanent public disciplinary dossier. Use P12.3 logical scopes and record-specific read/write/relay rights; same node participating in several scopes must not leak private records to broader audiences.

| Record | Intended visibility |
| --- | --- |
| Reports, reporter identities, detection flags | Authorized moderators |
| Investigation evidence/private deliberations | Authorized reviewers; affected participant gets relevant adverse evidence and opportunity to respond |
| Formal warnings | Authorized moderators and affected participant |
| Active temporary hides, removals and restoration | Community nodes needing enforcement; safe visible explanation |
| Active participation restrictions | Nodes verifying participation eligibility; affected participant |
| Appeal evidence | Authorized appeal reviewers and relevant evidence available to appellant |
| Final appeal decisions | Appropriate community scope, with independently verifiable authority and privacy-safe explanation |
| Leadership removal and necessary electoral evidence | Recognized membership, per Doc 26 |

Member-triggered hide authorization must be independently verifiable without exposing private reports or reporter identities to ordinary users; design a narrowly scoped proof and offline moderator path (B). Membership fallback needs a sufficient privacy-safe case presentation; do not publish raw sensitive investigations to everyone merely because an election is required. Preserve evidence access for affected participants even if no longer subscribed/recognized. Define data minimization, confidentiality, appropriate redaction, access revocation and evidence retention; do not assume cryptographic privacy already solved.

Show a neutral placeholder such as "Contribution removed — Community rule 2: Commercial advertising" in the community discussion when appropriate, without displaying removed content, reporter identity or entire discipline history. Independently authored replies retain their own moderation status (Doc 25). UI details in P12.8.

Signed records identify scope, exact target, rule/version, accountable authority, decision, effective time, expiry, and authorization/review references. These are candidate fields, not final wire schema. Independently verify and incrementally synchronize applicable actions, expiry, reversal and appeal outcomes with priority alongside author deletions. Verify historical authority, reject replay, define canonical conflict precedence and late evidence, cutoff/reference time, renewal limits, idempotency and stale/offline catch-up. Do not treat absence of a record as proof of restoration; valid expiry/overturn proof must be recognized. Never resurrect author-deleted content. Do not require every node to receive raw investigation evidence to verify an action.

Retention: active restrictions retained as long as enforceable, including sufficient expiry/reversal evidence for stale replicas; historical discipline restricted and bounded; governance/leadership lineage higher-priority under Doc 26; dismissed reports limited to legitimate abuse detection, not permanent records against the reported person. Exact retention/compaction, deletion/evidence conflicts, resource budgets and recovery in P12.9 remain open. Evidence may be unavailable after authorized retention expires; do not imply indefinite retention or availability.

**Gate:** independent enforcement, expiry/reversal and stale recovery; no privacy leak through wider sync, explanations or appeal fallback; bounded storage, evidence access and history; no author-deleted object resurrection.

## P12.7I — Simulation and validation

After all ten P12 design scopes are agreed, use exploratory development simulations to size thresholds, then define numerical validation marks before acceptance tests. Record revisions to gates rather than silently tune after failure. No simulations or code changes requested now.

| Scenario | Expected outcome |
| --- | --- |
| Sufficient recognized-member reports with moderators offline | Temporary hide based on verified threshold |
| Disposable accounts, repeated reports, dishonest established-member coordination | No fabricated authority; measure coordinated abuse and safeguards |
| Automation flags, only Subscriber reports | Human queue; cannot count toward automatic hide |
| Hide expires; repeated reports or actions try to extend it | Restore if no valid superseding action; no indefinite reset |
| One moderator or one dual-role founder attempts permanent removal | Rejected |
| Two distinct authorized moderators agree | Scope-specific permanent removal |
| Same post in multiple communities; nested replies; author deletion | Independent placement and authorship preserved |
| Targeted restriction; attempted ordinary disenfranchisement | Only authorized privileges restricted; legitimate standing/votes preserved |
| Expiry during appeal; overturn; stale nodes | Enforce deadline/reversal, catch up without resurrection |
| Original decision-maker or conflicted reviewer seeks appeal role | Excluded |
| Fewer than three impartial moderators; insufficient impartial founders | Founder escalation then membership fallback under defined rules |
| Unauthorized exclusion; certified membership exclusion | Reject unilateral exclusion; only valid election changes membership |
| Leadership protected by founders, removal followed by new actions | Membership accountability pathway; reject post-removal unauthorized decisions |
| Conflicting actions, delays, offline nodes and partition | Defined safe precedence, scope, expiry and recovery; no claim of immediate convergence |
| Unauthorized investigation/evidence request | No disclosure; affected participant's legitimate access remains |
| Thousands of reports, overlapping communities and ongoing media transfers | Bounded CPU, memory, storage, network queues and ordinary OSP impact |

Test very small communities with overlapping founder/moderator roles, large communities, quiet periods, staff outages, collusion, genuine and malicious reports, conflicting decisions, unavailability of evidence, and membership change during review. Measure false hides, time to review/restore, report amplification, backlog, appeal delay, privacy/access failures and resource costs. Define datasets/seeds, roster/reference times, fault assumptions, threshold formula and limits before acceptance. Fixtures for P12.6/P12.9 dependencies must be explicitly labeled; no bypass in production.

## Definition of done

A–I implemented and validated only after resolving report threshold/proof and time rules, temporary hide and restriction deadlines/escalation, exclusion election/appeal/re-entry, impartial panel selection and deadlines, leadership accountability procedure, record authorization/precedence/retention/privacy and measured gates. Principles: enforce established rules, allow collective precautionary protection, ensure effective review/appeal, preserve earned reputation, hold leadership accountable. P12.8 UI and P12.9 recovery depend on these boundaries; P12.10 integrated validation. Next scoped design: P12.8 — Front Page interface.
