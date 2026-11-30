# P12.4 — Layered standing and sponsorship

**Status:** Scoped design agreed in maintainer discussion, 2026-11-29. Documentation only; not an accepted ADR, implemented protocol or authorization to start simulations now. Parent: [Doc 20](20-p12-organic-communities-working-design.md). [P12.2](22-p12-2-community-identity-and-founding-agreement.md) defines initial standing; [P12.3](23-p12-3-subscriptions-synchronization-and-hosting.md) supplies subscriptions and verified work. Finish the P12 design before community implementation/testing. During development, exploratory simulations size thresholds; specify acceptance marks before validation runs. Record any later changed marks and rerun transparently.

**Important revision:** supersedes the earlier P12 proposal for two-thirds moderator preapproval of every thread. Receiving nodes independently verify publishing eligibility; moderators respond to violations after publication. P12.5 specifies placement/replies and P12.7 sanctions/appeals. Collective permanent community removal and collective governance remain. Do not silently change accepted ADRs or author ownership.

**Technical dependency:** [Doc 34](34-p12-technical-subscriptions-sync-and-hosting.md) records the agreed community-scoped first-hand useful-work and synchronization authorization foundations. P12.4 must define independently verifiable standing without exporting detailed work histories.

**Technical review:** [Doc 35](35-p12-technical-standing-and-sponsorship.md) records decisions 21–30, including automatic restoration of Writer recognition after temporary lapse (not voluntary withdrawal), historical issuer proof and separate reputation, authority and discipline. Exact schemas, proof/time semantics and measured gates remain open.

## P12.4A — Community reputation and evidence

Machine, social and community standing are distinct. Existing OSP relationships can help a participant find opportunities, not automatically confer membership or transport privileges. Community evidence is scoped to the permanent community ID. Recognize both technical and social contributions; no single popularity score.

| Evidence | Use |
| --- | --- |
| Requested, received and verified community media | Technical work |
| Providing missing signed threads, replies or authorized sync records | Technical work, including text-only communities |
| Restoring unavailable content from a retained verified copy | Technical work |
| Original contributions, meaningful replies, reshares and independent recognition by other members | Social participation |
| Successful accountable sponsorship | Social participation and candidate evidence |
| Likes and viewing | Personal interest only; views remain private |
| Uptime, mere storage, duplicate exchanges of records already held, unverified claims | No qualifying work |

Technical participation alone may qualify and maintain Reader membership; meaningful social participation supports progression to Writer and leadership. No mandatory recurring app use. Use [ADR 0023](decisions/0023-followers-keep-working-together.md)'s per-swarm directional checked work records, subject to its implementation/validation status; [ADR 0011](decisions/0011-measuring-peers.md) private measurement; [ADR 0018](decisions/0018-earned-direct-connections.md) existing machine trust; [ADR 0029](decisions/0029-vouchers-within-six-steps.md) scoped signed recognition as inspiration, not interchangeable vouchers; [ADR 0038](decisions/0038-likes-and-activity.md) like restrictions. Only work received and checked by the prospective issuer counts for that issuer, not work the issuer served. Extend useful-work recognition for communities without changing machine-standing requirements. Check eligibility, provenance, novelty, scope and meaningfulness before counting; exact minimum useful work/anti-padding criteria remain open. Never export detailed work records, private views, follows, conversations or machine-to-person mappings. Social evidence must be legitimately visible within its scope. Do not generate artificial demand to maintain standing.

**Gate:** verified missing content counts in text and media communities; duplicated, unrequested, invalid or fabricated work does not; privacy and ordinary network reputation remain unchanged.

## P12.4B — Membership vouchers and Reader qualification

Subscriber earns Reader automatically when at least two distinct established member identities issue valid community-specific vouchers for independently checked useful work. No founder/moderator approval required. A member may hold more than two valid vouchers; one counted voucher per issuer/subject/community, no additional voting power from extra vouchers, roles or hardware. A recognized Reader and higher roles have one general vote; visitors/subscribers do not.

| Starting parameter | Value |
| --- | --- |
| Minimum independent member vouchers | 2 |
| Qualifying work with each issuer | At least 3 separate days |
| Rolling work window | 30 days |
| Voucher validity | 30 days |
| Renewal | Around day 20 |
| Local work reputation half-life | 14 days |

New subscribers cannot qualify each other in a circle. Issuers must be recognized at issuance/renewal, with historically valid qualification rooted in founding or already recognized membership. Distinct identities do not prove distinct humans; assess actual work and independent established relationships. Use P12.2's consent-based founding evidence to bootstrap without fictitious pre-genesis vouchers. Existing reputation is not discarded; transition initial standing to normal bounded renewal. Do not require a moderator voucher for Reader. Exact local work thresholds and independence verification, key rotation and initial evidence transition need technical specification.

**Gate:** independent evidence from two qualified members yields Reader, duplicates or circular new-account attestations do not; more than two vouchers do not grant extra authority.

## P12.4C — Renewal, expiry and continuing standing

Nodes automatically issue/renew vouchers based on continuing eligible first-hand work. Renew around day 20 of 30-day validity; spread work/renewal scheduling where appropriate. Old work alone does not sustain indefinite membership. More than two independent vouchers provide resilience, allowing Alice to renew and Sam to replace Bob when Bob is offline. An honestly issued voucher remains valid until its original expiry even if its issuer later loses membership; an ineligible issuer cannot renew. Forgery, compromise and invalid-at-issuance records are separate integrity cases. Define revocation/dispute procedures, time reference, renewal ordering and fading thresholds.

If a participant falls below the minimum valid evidence, recognized membership lapses to Subscriber unless other valid qualification applies. Preserve unexpired local evidence; restore Reader qualification automatically when requirements are met again. Distinguish voluntary withdrawal, ordinary outages and disciplinary restrictions. Membership expiry and formal removal from elected/appointed office are separate: suspend exercise of leadership authority during loss of qualifying standing, not immediate removal or forced election. Define restoration, prolonged suspension, available authority/quorum and vacancy/recovery under P12.6/P12.9. Do not silently alter frozen electorates. Writer recognition is retained while membership continues, without a 30-day social activity renewal; clarify reactivation of prior recognition after membership lapse and distinguish from sanctions or formal removal. No compulsory posting. [Doc 29](29-p12-9-community-division-dormancy-and-recovery.md) defines the narrow dormant-community exception when no recognized issuers remain: former recognized members may qualify a recovery electorate with original identity control, explicit consent, verified historical membership and resumed useful participation. Expired vouchers are not generally valid; exact bootstrap, work and proof requirements remain open.

**Gate:** automatic renewal, expiry, replacement and requalification; ordinary issuer loss does not cascade into immediate revocation; suspension prevents unauthorized acts without automatically vacating elected positions.

## P12.4D — Writer recognition, publishing and sponsorship

Writer may independently start threads and sponsor others; moderator and founder inherit Writer privileges. Subscriber/Reader may publish a specific starter with a valid Writer sponsorship or moderator authorization. Visitor cannot start a thread in the community. Distinguish signed author-owned ordinary posts from community placements. No blanket delegated Writer role.

A sponsor reviews the proposed thread and signs a narrowly scoped authorization bound to the exact contribution, community and author. Receiving nodes independently verify author signature, placement, sponsor's valid Writer privileges (or moderator authorization), applicable standing and restrictions. Treat sponsored eligibility as the sponsor's publishing privilege for that thread; no extra manual or collective moderator approval simply because the author is a newcomer. Valid eligible threads propagate without collecting moderator signatures or mandatory mirroring by moderators first. Node verification is not editorial endorsement. P12.5 defines exact record, replay, edits, time/version/cutoff and reply eligibility; P12.7 handles later removal and sanctions.

The sponsor puts their own name and publishing privileges on the line. The author remains the author; the sponsor is visibly accountable for that contribution. Successful sponsorship gives both participants appropriate social recognition; spam or community violations can lead to proportionate disciplinary action against the author and sponsor. Sponsorship does not extend liability to unrelated future posts. Repeated poor sponsorship may restrict sponsorship privileges through the authorized disciplinary process, not erase legitimate earned work. Credit outcomes, not raw signatures; specify how success/violations are determined, evidence and appeal. No arbitrary reciprocal signature farming.

Writer promotion: any recognized member may nominate a participant; moderator nodes also identify potential candidates from meaningful replies, original/sponsored threads, reshares, independent relationships, sustained checked work and nominations. Candidate suggestions bring people to a moderator's attention, not popularity contests or automatic promotion. One eligible moderator recognizes a qualifying Reader as Writer; require voluntary acceptance of responsibilities. Separate per-thread permission from continuing Writer recognition. Writer recognition remains while recognized membership continues, subject to lawful community disciplinary restrictions; no monthly social posting quota. Exact qualification and evidence criteria remain to be specified.

Reactive moderation replaces per-thread collective preapproval. See [Doc 27](27-p12-7-moderation-discipline-and-appeals.md): local scripts flag for human review; a verified threshold of independent recognized-member reports or one moderator may trigger a temporary hide. Two distinct authorized moderators must agree on permanent community removal. Appeals go to three impartial moderators, then impartial founders, with exceptional membership fallback. Ordinary discipline cannot erase legitimate work or revoke membership/votes; only a certified membership election may authorize disciplinary exclusion. Moderator accountability includes founder removal and membership confidence review. Preserve author ownership and ordinary OSP distribution. Exact thresholds, proof, deadlines and review protocol remain technical gates.

**Gate:** eligible and sponsored threads propagate without moderator quorum or extra gate; invalid/scope-mismatched/replayed sponsorship rejected; sponsor accountability scoped to specific contribution; suggestions/nominations do not confer rights; inactive-but-qualified Writers retain privileges.

## P12.4E — Leadership promotions and capacity

| Progression | Authority |
| --- | --- |
| Reader to Writer | One eligible moderator |
| Writer to Moderator | Two-thirds of founders |
| Moderator to Founder | General membership election |

Candidates voluntarily accept responsibilities. Member nominations and automatic node candidate suggestions are available across levels. Consider meaningful sustained social contribution, independent relationships, checked work, sponsorship outcomes, ability to maintain necessary records and relevant moderation/governance experience. No extra votes for inherited roles. Founders inherit moderator/writer/reader/subscriber responsibilities. [Doc 29](29-p12-9-community-division-dormancy-and-recovery.md) permits qualified Writers, then qualified Readers, as exceptional founder recovery candidates when higher-tier candidates are insufficient; no automatic promotion or relaxation of ordinary appointment rules. Threshold denominators, conflicts, candidate consent records, election certification and odd roster changes require P12.6/P12.9; no automatic leadership appointment.

Nodes should also identify leadership needs: unresolved reports, appeal delays, availability of moderation/governance records, workload, founder vacancies, actual active writers/readers. Recommend extra leadership when needed rather than rigid audience ratios. Recommendations use scoped available data and preserve private moderation/appeal information. People decide. Exact thresholds, hysteresis, notification bounds and temporary authority remain open.

**Gate:** nomination and suggestions never grant privileges; valid approvals and elections do; invalid candidates or unauthorized promotions rejected; growth recommendations respond to actual workload, not raw popularity.

## P12.4F — Self-maintaining membership ledger

Derive membership and roles from signed synchronized evidence, not a founder allowlist. Record membership vouchers and renewals, founding evidence, writer recognition, collective moderator promotions, certified founder election results, voluntary departures, role suspension/expiry and distinct disciplinary restrictions as applicable. Candidate voucher fields: community ID, issuer, subject, kind, issue/expiry time, renewal reference, policy version and signature; final schemas not chosen.

Verify historical issuer eligibility and authorized record versions, deduplicate and reconcile missing evidence. Replicas with identical valid records, rules and reference time derive identical standing. A node missing a voucher should seek evidence, not accuse its subject of dishonesty. Define deterministic ordering, clock skew, cutoff, replacement/equivocation, revocation, replay, snapshots, history retention/compaction and scoped fetch. Avoid circular justification or self-issued evidence. Keep sufficient verifiable historical records for prior authority and decisions, not detailed downloads, conversations, views, machine records or private relationships. No global blockchain or community vote on routine admission/renewal.

Elections use a fixed agreed electorate snapshot before entitlement issuance, not continuously changing local membership. Subsequent admission, expiry, promotion or withdrawal does not silently alter that election; emergency compromise, proof retention and conflicting snapshots are P12.6 issues. No claim of global finality from ordinary eventual consistency.

**Gate:** same evidence and time yield same standing across delivery order/restart; missing proof is incomplete rather than fraud; historical decisions independently verifiable; no private activity export; fixed electoral snapshot unaffected by ordinary later changes.

## P12.4G — Abuse resistance, simulation and validation

Do not start community simulations during this design session. After P12 scope is settled, use exploratory models during development to estimate thresholds, cost and opportunities; set numerical validation gates before the corresponding acceptance runs. Existing ADR 0023/0026 implementation/testing can continue independently. Use existing simulation and real-node lab, and label fixture-based integration versus completed later-step tests.

| Scenario | Required behavior |
| --- | --- |
| Technical-only participation with two established members; text-only community | Reader qualification through real checked work |
| New identities vouch in a circle; repeat same issuer | No admission from circular evidence; one voucher counted per issuer |
| Extra vouchers; issuer loses standing | Resilience, no extra votes; honest voucher survives to expiry |
| Renewal, lapse, outage, leave/rejoin | Correct expiry and requalification, no arbitrary reset |
| Temporary founder standing loss | Suspend authority, no immediate formal removal |
| Sponsored newcomer; moderator nodes offline | Eligible starter propagates without collective preapproval |
| Spam sponsorship; unrelated later violation | Scoped accountability, not blanket liability |
| Writer pauses posting | Recognition persists during qualifying membership |
| Nominations, automatic promotion and workload suggestions | Human authorized decision still required |
| Out-of-order or missing records, conflicting histories | Deterministic evaluation on same valid evidence, bounded recovery |
| Membership changes during election | Frozen electorate retained |
| Fake identities, dishonest established sponsors, artificial sync, coordinated voting bloc | Measure attack cost and influence, reject invalid evidence and test defenses |
| Quiet community, scale, churn and privacy | Useful work opportunities, bounded resource cost, no leaked private records |

Measure time to membership, renewal stability, legitimate contribution opportunities, false suggestions, sponsor abuse, costs/independent relationships needed to acquire voting influence, concentration, workload and resource usage. Include small and high-value communities and adversarial established members; do not claim two vouchers prove unique humans or automatically defeat collusion. Start with earned work and existing rules rather than arbitrary quotas or intrusive identity checks; strengthen after measured weaknesses. Predetermine fixtures, seeds, workload, baselines and pass/fail criteria for validation. If exploratory outcomes change parameters, document reasons and new marks before rerun. No external tester prerequisite.

## Definition of done

A–G implementation and verified gates: distinct community standing, automatically earned and renewed Reader membership, scoped accountable sponsorship and eligible publishing without moderator preapproval, authorized promotions, self-maintaining signed ledger and privacy/abuse tests. Production integration needs P12.5 placement/reply rules, P12.6 electoral proof, P12.7 discipline and P12.9 recovery. The design scope is documented; no simulations or code changes made by this specification. Next design session: P12.5 — thread admission and nested replies (eligibility verification and reactive moderation, not collective preapproval).
