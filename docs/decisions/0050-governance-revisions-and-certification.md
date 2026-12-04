# ADR 0050: Governance revisions and certification

**Status:** Proposed (2026-12-04), for the maintainer's choices in [Choices](#choices-for-the-maintainer). The spec for stage 7 of the [P12 build plan](../42-p12-build-plan.md#stage-7--governance-history-and-certification-docs-32-33-adr-0050). It carries out decisions 3–5 of [Doc 32](../32-p12-technical-identity-and-governance-history.md) and 6–8 of [Doc 33](../33-p12-technical-consensus-and-recovery.md), with the Malachite core chosen in [trial 1b](../testing/p12-trial-consensus.md) and that report's five items, on [ADR 0045](0045-community-records-and-sync.md)'s records and sync. Recovery and planned dormancy (Doc 33, decisions 9 and 10) stay with stage 12. Code follows in parts 7.1–7.5, one PR each.

## Context

A community's rules, founders and moderators change over its life, and every node has to agree on what they are now. If Alice's node thinks Kim is a moderator and Bob's node doesn't, Kim's hides count on one node and not the other, and the community has two histories. Stage 7 gives each community one history: a chain of **governance revisions**, each linked to the one before and back to the founding record, each **certified** by the community's members' nodes before it counts. Stage 8's elections, stage 9's founding and stage 10's moderation all write into this chain, and stage 7's own first use is promoting a moderator.

Two kinds of agreement are involved, and they're kept apart:

- **Political approval** is people deciding: two-thirds of the founders approve Kim as a moderator. It's a named act, signed by each founder.
- **Technical certification** is the members' nodes checking that a decision was properly made and agreeing on where it goes in the history. It isn't another vote. A node certifies a valid decision whatever its owner thinks of it, and refuses an invalid one whatever its owner thinks of it.

Certification uses Tendermint, through the Malachite core crates (trial 1b). A fixed set of nodes, the **roster**, votes in rounds on one proposed revision at a time; a revision is certified when more than two-thirds of the roster sign for it in the same round. As long as fewer than a third of the roster's identities are dishonest, two different revisions can never both be certified at the same point in the history. That's the guarantee a plain two-thirds set of signatures doesn't give (Doc 32, §5).

### What stage 7 must establish

Stage 3's kept evidence followed its rules and still lost what it was for ([3.4's results](../testing/p12-discovery.md)), so stage 7's rules are judged by these aims, and the measured run (7.5) tests each one:

1. **One history.** Under the fault assumption (fewer than a third of a roster's identities dishonest), no two different revisions are ever certified at the same height, through crashes, restarts, splits and churn. The count is zero, not "rare".
2. **Certifying grants no authority.** A revision carries only decisions that were made by the people entitled to make them. A node can't add, drop or change a decision by certifying, and no officeholder has a technical veto. One identity is one vote, whatever its roles or hardware.
3. **Unreachable isn't gone.** Nobody leaves the roster because their node didn't answer, and the threshold is never lowered to get past silence. When certification can't progress, governance waits and everything else (reading, posting, replies, hosting, moderation already authorized) goes on.
4. **Anyone can check the history.** A node that joins years later verifies every revision from the founding record forward, from records alone, without trusting today's officeholders or reaching the original founders.
5. **Quiet costs nothing.** No rounds run when there's nothing to change. A change costs a bounded number of messages per roster node, and a small community isn't asked for more than its few nodes can give.
6. **A restart never makes a node lie.** A node that crashes and restarts never signs two different votes for the same round.

### What the code has today

Checked on main at 2e2ab86:

- **Community records** (`osp-proto/src/community.rs`): one `Community` payload with inner kinds: `delete`, `participation`, `withdrawal`, and the fixture kinds behind `community-fixtures`. `fixture_founding` lists the members allowed to write `fixture_note`s. Nothing names founders, moderators or a roster.
- **Sync** (`osp-node/src/community.rs`): pulls every 3 minutes (`PULL_EVERY`), administration scope first. Far too slow for votes, which need seconds, but right for certified revisions, which a node can catch up on at any time.
- **Keys** (ADR 0010, `keys.rs`): each identity has one current signing key, certified by the identity key, on the node that holds it. "Several current keys at once" is listed in ADR 0010 as a reason to revisit, not built. A profile can list up to 8 media endpoints (`MAX_PROFILE_NODES`), each with a signed binding (`types.rs:281`), but only the node holding the signing key can sign.
- **Database:** SQLite in WAL mode with the default `synchronous`, which is `FULL`: a committed transaction is on disk when the commit returns.
- **The clock:** `osp_proto::clock`, which tests and `osp-sim` move forward (ADR 0045, 2.1).
- **Consensus:** none. Malachite isn't in `Cargo.lock`. The trial's code is on a scratch branch, never merged (commit `7b98ad5`, 307 lines of context plus about 320 of host).
- **Membership:** none yet. Vouchers, Readers, Writers and Moderators are stage 5 (ADR 0048, not written). See [Order of building](#order-of-building).

## Decision

### Words used below

- **Height:** a revision's place in the chain. The founding record is height 0; the first revision is height 1.
- **Roster at height h:** the identities whose nodes certify revision h. It's fixed before height h starts: the founding roster for height 1, and after that whatever revision h−1 left it as.
- **Quorum:** more than two-thirds of a roster, `floor(2n/3) + 1` of `n`, one weight per identity (Doc 33): 3 of 4, 5 of 7, 14 of 20, 67 of 100.
- **Round:** one try at deciding a height. A proposer offers a revision; the roster prevotes, then precommits. If a round fails (the proposer is offline, the proposal is invalid, votes don't arrive in time), the next round has the next proposer.
- **Certificate:** the quorum's precommits for one revision in one round. It's what proves the revision was certified.

### 7.1 Revisions

**New kinds**, added to the ADR 0045 table:

| Kind | Scope | Depends on | Who may write | Who may read from a node | Relayed by |
| --- | --- | --- | --- | --- | --- |
| `revision` | administration | the previous revision (or the founding record) and each change's records | a roster member at its height | anyone | anyone carrying the community |
| `certificate` | administration | its revision | a roster member at its height | anyone | anyone carrying the community |
| `proposal` | administration | its base revision | depends on the change (7.4: a founder) | choice 6 | anyone carrying the community |
| `approval` | administration | its proposal | depends on the change (7.4: a founder) | choice 6 | anyone carrying the community |
| `acceptance` | administration | its proposal | the person the change names (7.4: the candidate) | choice 6 | anyone carrying the community |

**A proposal** says what should change and against which revision:

```text
proposal {
    base,       // the revision this was written against (height and ID)
    changes,    // one or more changes, each typed (7.4's: promote_moderator { candidate })
}
```

**An approval** names one proposal ID and nothing else: Bob, a founder, approves exactly the bytes Alice proposed (Doc 42, change 1). It's scoped by what it names: the proposal names its community and base, so an approval can't be replayed in another community or for another proposal. An approver takes it back with ADR 0045's `delete`, which works until a certified revision includes the proposal and changes nothing after.

**An acceptance** is the consent of the person a change names: Kim signs that she accepts the moderator role she's proposed for (Doc 24: candidates accept voluntarily). Without it the change isn't ready.

**A revision** is what the roster certifies:

```text
revision {
    height,
    previous,   // ID of revision height−1, or of the founding record at height 1
    as_of,      // time the membership evidence is read at (7.3)
    changes,    // the included proposals, by ID, in the order applied
    roster,     // only if the roster changes: who joins and leaves, with evidence (7.3),
                // and the set commitment of the resulting roster (ADR 0045, osp-set-v0:roster)
}
```

At most 64 KiB, like a founding record. The roster changes in one revision are limited to 200, so a large batch spans several revisions.

**A certificate** carries the height, round, revision ID and the quorum's precommit signatures, each with its signer's key certificate. It's a separate record because a record can't contain its own proof (Doc 32, §1). Several nodes may assemble a certificate for the same revision from different sets of precommits; any valid one proves it. A node keeps and serves the first valid certificate it gets for each revision, so sync carries one, not one per assembler.

**Certified, not stored, is what counts.** A revision without a valid certificate is a candidate and changes nothing. A node applies revision h once it holds revision h, its certificate, and every revision below it. An uncertified proposal or approval confers nothing (Doc 32, §4: pending changes don't confer authority).

**The derived view** gives the community's current state: height, latest revision, roster, founders, moderators, and later rules and seats. It's kept in its own tables and rebuilt from certified revisions alone, as every view is in ADR 0045 (2.3).

**Compatible changes go together.** Each change has a **slot**: what it changes. A moderator promotion's slot is "moderator role of Kim"; a later rule change's is that rule. A revision may carry many changes, at most one per slot.

**Stale and contradictory proposals.** A proposal written against base b is checked against the latest revision when it's included, not against b:

- Its approvers must hold the authority **now** (at height h−1). A founder who has left since approving no longer counts.
- If any revision after b changed the same slot, the proposal is stale and needs a new proposal against the newer base. A changed agreement never inherits approval for different content (Doc 32, §4).
- If two proposals for the same slot are both ready (approved, accepted) against the same base, **neither goes in** until one is withdrawn or loses an approval. Which one wins is the approvers' decision, not whichever the proposer saw first. Stage 7's only change, promotion, can't contradict itself (promoting Kim twice is one slot, one outcome), so this first matters in stages 10 and 11, which can revisit it.

### 7.2 Consensus

**The core.** The Malachite crates `arc-malachitebft-core-consensus` and `arc-malachitebft-core-types`, pinned at `=0.8.2`, default features off and `std` on, as trial 1b ran them (choice 1). The core decides; OSP's host code supplies everything else, as the trial did:

| Trial item | What the host does |
| --- | --- |
| 1. `ProposalAndParts` | The proposal's one part is the revision record's exact bytes. Each roster node checks the revision (below) and answers `Valid` or `Invalid`. `ProposalOnly`, where the core takes every value as valid, is never used. |
| 2. Catch-up | Certified revisions and certificates travel by community sync (administration scope, pulled first). A node that holds a valid certificate for its current height or higher hands it to the core as a decided value and moves on. A roster node can also ask a peer for its latest certificate directly (`latest`, below) when it sees votes for a higher height. |
| 3. Durable log | Each log entry the core asks for is written to a `certify_log` table in its own transaction, which is on disk when the commit returns, before the core gets its answer. On restart, the node replays the log of each open height. A height's entries are deleted once it's certified. |
| 4. No target time | `StartHeight` is always given no target time, so every timer comes from the host and the test clock drives all of them. |
| 5. Certificate checks | Commit, polka and round certificates are checked by the host: rebuild each vote's bytes, check its signature and key certificate, check the signer is on that height's roster, count each identity once, compare against the quorum. |

**Values and addresses.** A height is a revision height; a value is the revision's 32-byte object ID; an address is an identity's public key, with weight 1.

**Votes are signed by the member's certified signing key, on their own node** (choice 4): the key their posts are signed with (ADR 0010). Every vote and proposal signs domain-separated bytes, `osp-certify-v0:` and the message type, community ID, height, round and value (or nil), so a vote can't pass for anything else in OSP or in another community. A message carries its signer's key certificate, so anyone can check it back to the identity. Because an identity has one current signing key, it has one node voting for it: two nodes of the same identity can't both vote. A key rotated mid-height keeps voting from the same node, which keeps the log, so rotation can't make it vote twice. Revoking a key stops its future votes; certificates signed before stay valid, as ADR 0045 decided for certified governance.

**What a node checks before prevoting for a revision at height h:**

1. `previous` is the certified revision h−1 this node holds. A node behind catches up first.
2. Every change's proposal, approvals and acceptance are present (fetched from the proposer with `get` on `osp/community/0` if missing) and meet the change's rule against the state at h−1 (7.4 for promotion).
3. No two changes share a slot; none is stale; no contradictory ready proposal is known (7.1).
4. Each roster change is backed by its evidence at `as_of` (7.3).
5. `as_of` is no earlier than revision h−1's, and no later than this node's clock plus 2 minutes.

Valid means valid by these rules, and nothing else. There's no setting by which an owner makes their node refuse a decision they dislike (aim 2).

**One instance per community and height, and only when there's a change.** A roster node starts height h when it holds a change ready to include (an approved, accepted proposal, or due roster maintenance), or when a roster member of height h sends it a validly signed proposal or vote for h. Until then nothing runs: no rounds, no messages, no timers (aim 5). A node woken by votes that sees no valid proposal and has no change of its own leaves the height after 3 rounds, keeping its log, and starts it again on the next proposal or vote with a higher round. A roster member's votes can wake a node that ends up seeing no valid proposal at most once an hour; further empty wake-ups from that member are ignored. A valid proposal always wakes a node. That keeps a dishonest roster member from making the rest run empty rounds without end.

**The proposer** of round r at height h is the roster member at position `(s + r) mod n` in the roster sorted by key, where `s` is the first 8 bytes of revision h−1's ID, big-endian, mod n. Every node computes the same one, and the order shifts at each height so the same member isn't always first. The proposer builds the revision from the ready changes it holds. If it holds none, it proposes nothing and the round times out.

**Messages travel directly.** A new request protocol, `osp/certify/0`, on the media endpoint, relay-only like `osp/community/0`:

- **`message`**: a signed proposal (with its part) or vote. Each roster node sends its own messages to every other roster member of that height. Answered with an empty acknowledgement; a receiver drops anything not signed by a roster member of a height it's at or near.
- **`latest { community }`**: the sender's latest certified revision and certificate, for catch-up.

A roster member's media endpoint comes from the signed bindings in their profile (ADR 0032), fetched like any profile. Votes aren't records and never enter `community_records` or community sync; certified revisions and certificates do. A node not on the roster learns of certified revisions by sync alone.

**Cost.** In trial 1b a 20-member roster sent about 50 messages per node per revision and checked about 57 signatures per node (2 ms on x86_64, 10 ms on the Pixel stand-in). Messages grow with the roster: a 100-member roster is about 250 sends and 300 checks per node per revision. 7.5 measures it.

**Timeouts** (choice 3), on the test clock, growing each round so a slow network catches up instead of failing forever:

| Step | Round 0 | Added each round | At most |
| --- | --- | --- | --- |
| Propose | 30 s | 15 s | 10 min |
| Prevote, precommit | 10 s | 5 s | 10 min |
| Resend own latest messages | every 60 s while the height is open | | |

Governance isn't urgent: a certification that takes a minute instead of a second costs nothing, and a short timeout on a relay path to an SBC costs a wasted round.

**The smallest roster is 4** (choice 2). Four is the smallest roster that can still certify with one member away: 3 of 4. A roster of 3 needs all three, so one SBC rebooting stops governance.

- A founding roster (stage 9) or a fixture with fewer than 4 can't start the chain. Stage 9 keeps founding pending until it has 4.
- If removals take a roster below 4, the community is in **limited governance**: only revisions that add members back are certified, and nothing else until the roster is 4 or more. Its posts, replies, hosting and authorized moderation go on (Doc 33, decision 8).

**When the roster can't certify** (a split, too many nodes off), governance waits. Proposals stay pending and nothing is decided by timeout. The threshold is never lowered and nobody is removed for not answering (aim 3).

**If two certified revisions are ever seen at the same height,** which takes a third of the roster's identities being dishonest, a node keeps both with their certificates, applies neither or anything above them, and shows the community's governance as disputed. Ordinary activity goes on. Two certificates for different revisions at one height are proof in themselves: they name the identities who signed both. What happens next is recovery, stage 12 (Doc 33, decision 9). Stage 7 only detects it, keeps the proof and stops.

**Equivocation** (one identity signing two different votes in one round) is kept as proof, in its own table, and logged. Consequences for the identity are stage 10's.

### 7.3 Rosters

**The founding roster** is fixed by the founding record. For a real community that's stage 9's founding electorate (Doc 32, §5: prospective founders can't certify their own appointment alone). For a test-only community, `fixture_founding` gains `founders` and `writers` lists, and its `members` are the founding roster.

**After that, the roster is all recognized members** (Doc 33, decision 6): every identity with recognized membership (Reader and up) at `as_of`, one weight each. Not founders only, and not whoever is reachable.

**Who joins and leaves is certified, from evidence,** in roster changes inside a revision. Each change names an identity and its evidence:

- **Joining:** the counted membership vouchers that make the identity a recognized member at `as_of` (stage 5).
- **Leaving:** either the identity's own withdrawal record, or that its membership expired: no counted voucher is valid at `as_of`. Expiry is a claim about what's missing, so every roster node checks it against its own evidence: Kim's node refuses a revision removing Jimmy if it holds a renewal of Jimmy's that's valid at `as_of`. A renewal nobody on the roster has seen yet can't save him; he rejoins at the next roster change once it arrives. Leaving the roster removes no vote, role or membership: the roster isn't the electorate, and stage 8 freezes electorates separately.

**Unreachable isn't leaving.** No roster change is ever made from a node not answering (aim 3).

**A roster change takes effect at the next height:** revision h, certified by roster h, sets roster h+1. There's one roster per height and never two successors.

**Certified ahead of need, and batched** (choice 5). Each roster node checks once a day, and at each expiry it knows of in its community, whether the roster differs from the recognized members. If it does, that's a ready change: joiners and expiries go into the next revision together, up to 200. A withdrawal is ready at once. A member who withdraws stops voting at once, even before the removal is certified (Doc 33, decision 7); until then, their place counts as an absent one.

### 7.4 First use: promoting a moderator

Alice, a founder, proposes Kim as a moderator. Kim accepts. Bob, another founder, approves. With three founders, Alice's and Bob's approvals are two-thirds. A roster node includes the proposal in the next revision, the roster certifies it, and from that height on every node treats Kim as a moderator.

- **The change:** `promote_moderator { candidate }`. Slot: the candidate's moderator role.
- **The proposer** of the proposal is a founder at the base. Proposing isn't approving: Alice also signs an approval, so every counted founder has an approval record.
- **The candidate** is a Writer, and not already a moderator, at height h−1, and has signed an acceptance.
- **The approval threshold** (Doc 24: two-thirds of founders; Doc 26: rounding up): approvals from at least `ceil(2F/3)` founders, where F is the number of founder seats filled at h−1 (choice 7). A founder whose standing has lapsed fills their seat but can't approve, so a lapse never shrinks F to make a majority easier (Doc 26: vacancies can't manufacture majorities). With 3 founders that's 2; with 5, 4; with 7, 5. Each founder counts once, whatever their other roles.
- **The founders at h−1** come from the founding record and certified revisions. Stage 7 has no founder changes (those are stage 8's elections); test communities list founders in the fixture.

Kim's moderator role is part of the derived view from the certified height. Lapse of her standing suspends it, as Doc 24 says; that's stage 5's standing, read by stage 10's moderation.

### 7.5 The measured run

Rosters of 4, 7, 20 and 100 (Doc 42 lists 3; with choice 2 the run checks that a roster of 3 is refused and a roster that drops to 3 is in limited governance), a 60/40 split that heals, crash and restart of roster nodes between prevote and precommit, and churn: members joining, expiring and withdrawing through many heights. Marks, set in `docs/testing/p12-certification.md` before the run, against the aims:

- Aim 1: conflicting certified revisions at one height: 0. Equivocations by honest nodes, across every restart: 0.
- Aim 2: revisions certified with an invalid change (one approval short, a stale base, a candidate who hasn't accepted): 0.
- Aim 3: members removed while their membership was valid: 0. During the split, neither side certifies; after it heals, certification resumes, with the time to the first certified revision reported. Deadlines count only nodes that were online.
- Aim 4: a node joining after the last height verifies every revision from the founding record, from sync alone.
- Aim 5: messages and signature checks per node per revision, for each roster size; zero messages while nothing changes; the hourly wake bound holds against a roster member sending empty votes.
- Aim 6: covered by aim 1's equivocation count, with the log replayed on each restart.

Report: `docs/testing/p12-certification.md`.

## Order of building

Doc 42 puts stage 5 (standing) before stage 7, because rosters come from membership vouchers and promotion needs Writers. This spec comes first, at the maintainer's request (elections need stage 7), so the parts are built in this order:

- **7.1 and 7.2** on test-only communities: the fixture's members as the roster, its founders and writers as listed. Nothing here needs stage 5.
- **7.4** the same way, with fixture writers, and again on real standing once stage 5 is built.
- **7.3** reads stage 5's vouchers. Its roster changes can be built and tested with fixture evidence, but the real evidence waits for stage 5's code.
- **7.5** runs once 7.3 reads real vouchers, so churn is real expiry and renewal.

## Tests

- **7.1:** round trip of each kind; size limits; a proposal against a stale base refused; two changes in one slot refused; contradictory ready proposals both left out; approval by a founder who has since left not counted; derived view rebuilt from certified revisions equals the incremental one and survives a restart.
- **7.2, the host on its own** (an in-process network on the test clock, as in trial 1b): an invalid revision never decided; the log replayed after a crash at each step, with no equivocation; catch-up from a certificate; votes with wrong domain, community, height or signer refused; certificate checks, including duplicate signers and an identity counted twice through two keys; the wake bound; no timers or messages with nothing to do.
- **7.2 on the simulated network, with real nodes:** a 4-node roster certifies a revision through `osp/certify/0`; a node restarted mid-height rejoins; a node off the roster gets the revision by sync.
- **7.3:** joining and leaving from evidence; an expiry refused by a node holding a renewal; no removal from silence; roster changes take effect at the next height; limited governance below 4.
- **7.4:** promotion with 2 of 3 founders; refused with 1; refused without acceptance; a lapsed founder fills a seat but can't approve; an approval deleted before inclusion no longer counts.

**Exit (from Doc 42):** under the stated fault assumption, no two conflicting revisions are ever certified, and certification resumes after the split heals.

## Choices for the maintainer

1. **The library and where it lives.** Trial 1b decided Malachite at 0.8.2. Leaning: **pin `=0.8.2`, in a new crate, `osp-certify`**, holding the context, the revision checks, the certificate checks and the in-process test network, with no networking or database of its own. `osp-node` wires it to `osp/certify/0`, the database and the clock. Malachite's 105 crates then build only where certification is used, and 7.5's large rosters can run on the in-process network as the trial did. The other choice is a module inside `osp-node`, which is simpler but puts the in-process network and its tests in the node crate.
2. **The smallest roster.** Leaning: **4**, the smallest that certifies with one member away. The other choice is **3**, which matches the smallest founding (three founders) but needs all three for every revision, so one node rebooting stops governance. With 4, a community founded with exactly three people and no one else can't start its chain until a fourth member joins.
3. **Timeouts.** Leaning: **as in the table** (30 s to propose, 10 s each to vote, growing each round, capped at 10 minutes). Governance isn't urgent, and longer timeouts suit relay paths and SBCs. The other choice is the trial's short timeouts (about 1 s), which decide faster on a good network and waste rounds on a slow one. 7.5 reports the time to certify either way.
4. **Which key signs votes.** Leaning: **the member's certified signing key, on their own node** (Doc 42's leaning), with domain-separated bytes. It's the key ADR 0010 already certifies, rotates and revokes, and it gives one voting node per identity. The other choice is a separate certification key per community, certified by the identity key. It would let a member certify from a different node than the one that signs their posts, at the cost of a new key type to issue, rotate and revoke. A stolen node key is the same harm either way: the thief votes as that one member until the key is revoked, one vote among the roster.
5. **When roster changes are made.** Leaning: **a daily check plus a check at each known expiry, withdrawals at once, at most 200 changes a revision.** A new Reader joins the roster within a day, and an expired member leaves within minutes of expiring. The other choice is roster changes only when a governance change is certified anyway, which is cheaper but lets expired members pile up on a quiet community's roster until it can't reach quorum (Doc 33, decision 8 asks for changes ahead of need).
6. **Who may read proposals, approvals and acceptances before they're certified.** Leaning: **anyone**, like the revisions they lead to. They're formal named acts, not deliberation, and roster nodes and later readers need them as evidence. Open reading also needs no check of who is asking, which `osp/community/0` doesn't do today. The other choice is serving them only to the community's roster and founders until certified, which keeps a contested proposal out of public view but needs a way to tell who is asking.
7. **The founder count for two-thirds.** Leaning: **every filled founder seat, including founders whose standing has lapsed**, who can't approve while lapsed. With five founders and two lapsed, a promotion needs 4 approvals and only 3 founders can give them, so promotions wait until a lapsed founder renews or their seat is filled again (stage 8). The other choice is counting only active founders: the same five-seat case needs 2 of the 3 active, so two founders decide for a board of five, which is the majority-by-vacancy Doc 26 warns against. With three founders and one lapsed, both choices need the two active founders.

## Consequences

- Each community gets one certified history, checked by anyone from the founding record, and stages 8–12 write their decisions into it rather than each building their own.
- About 105 crates join the build through `osp-certify` (choice 1), all permissive, with no networking or runtime of their own (trial 1b).
- Every recognized member's node is on its community's roster and does certification work for each governance change: tens to hundreds of messages, a few milliseconds of signature checks on an SBC. Quiet communities cost nothing.
- **What the fault assumption doesn't cover.** Someone controlling a third or more of a roster's identities can stop certification, and with more than a third can certify two conflicting histories. They'd need that many recognized memberships: two vouchers each from established members, backed by checked work on three days in 30 (stage 5). In a 4-member community that's 2 identities; in a 100-member one, 34. A fork is detected the moment both certificates meet, names the identities that signed both, and stops governance there; it isn't prevented. Small communities are the cheapest to attack this way; how cheaply identities can be made is the P15 Sybil review's question ([roadmap](../06-roadmap.md)), and stage 7 adds no new identity mechanism for it.
- A community whose roster can't reach quorum, through a split or too many nodes gone, keeps its last certified governance indefinitely. Recovery from a permanently lost quorum is stage 12's, and not every community will survive it (Doc 33, decision 9).
