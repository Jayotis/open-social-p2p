# ADR 0050: Governance revisions and certification

**Status:** Accepted (2026-12-04). The maintainer took the seven leanings in [Choices](#choices-for-the-maintainer), with additions, and raised four issues ([the review](#the-maintainers-review-2026-12-04)); decided choice 8 and raised three more points in a second review; then took choice 9 and asked for two last details ([acceptance](#acceptance-2026-12-04)). Stage 7's final acceptance waits on stage 5's real membership ([Order of building](#order-of-building)). The spec for stage 7 of the [P12 build plan](../42-p12-build-plan.md#stage-7--governance-history-and-certification-docs-32-33-adr-0050). It carries out decisions 3–5 of [Doc 32](../32-p12-technical-identity-and-governance-history.md) and 6–8 of [Doc 33](../33-p12-technical-consensus-and-recovery.md), with the Malachite core chosen in [trial 1b](../testing/p12-trial-consensus.md) and that report's five items, on [ADR 0045](0045-community-records-and-sync.md)'s records and sync. Recovery and planned dormancy (Doc 33, decisions 9 and 10) stay with stage 12. Code follows in parts 7.1–7.5, one PR each. **Amended 2026-12-24, as the maintainer decided:** accepting an office is also consent to have one's profile passed on in that community while it's held, and the candidate is told so first ([7.1](#71-revisions), [7.4](#74-first-use-promoting-a-moderator)).

## Context

A community's rules, founders and moderators change over its life, and every node has to agree on what they are now. If Alice's node thinks Kim is a moderator and Bob's node doesn't, Kim's hides count on one node and not the other, and the community has two histories. Stage 7 gives each community one history: a chain of **governance revisions**, each linked to the one before and back to the founding record, each **certified** by the community's members' nodes before it counts. Stage 8's elections, stage 9's founding and stage 10's moderation all write into this chain, and stage 7's own first use is promoting a moderator.

Two kinds of agreement are involved, and they're kept apart:

- **Political approval** is people deciding: two-thirds of the founders approve Kim as a moderator. It's a named act, signed by each founder.
- **Technical certification** is the members' nodes checking that a decision was properly made and agreeing on where it goes in the history. It isn't another vote. A node certifies a valid decision whatever its owner thinks of it, and refuses an invalid one whatever its owner thinks of it.

Certification uses Tendermint, through the Malachite core crates (trial 1b). A fixed set of nodes, the **roster**, votes in rounds on one proposed revision at a time; a revision is certified when more than two-thirds of the roster sign for it in the same round. As long as fewer than a third of the roster's identities are dishonest, two different revisions can never both be certified at the same point in the history. That's the guarantee a plain two-thirds set of signatures doesn't give (Doc 32, §5).

### What stage 7 must establish

Stage 3's kept evidence followed its rules and still lost what it was for ([3.4's results](../testing/p12-discovery.md)), so stage 7's rules are judged by these aims, and the measured run (7.5) tests each one:

1. **One history.** Under the fault assumption (fewer than a third of a roster's identities dishonest), no two different revisions are ever certified at the same height, through crashes, restarts, restores, splits and churn. The count is zero, not "rare".
2. **Certifying grants no authority.** A revision carries only decisions made by the people entitled to make them. A node can't add, drop or change a decision by certifying, and no officeholder has a technical veto. One identity is one vote, whatever its roles or hardware.
3. **Unreachable isn't gone.** Nobody leaves the roster because their node didn't answer, and the threshold is never lowered to get past silence. When certification can't progress, governance waits and everything else (reading, posting, replies, hosting, moderation already authorized) goes on.
4. **Anyone can check the history, and gets the same answer.** A node that joins ten years later verifies every revision from the founding record forward from records alone, without trusting today's officeholders or reaching the original founders, and reaches the same verdict as the nodes that certified it. Everything a revision rested on is bound into it and kept.
5. **Quiet costs little.** No rounds run while nothing changes. Roster upkeep is batched, at most one revision a day. A change costs a bounded number of messages per roster node, and a small community isn't asked for more than its few nodes can give.
6. **A node never contradicts its own votes.** Not after a crash, a key rotation, a move to new hardware or a restore. Two copies of the same home running at once can, until they're detected; they're then stopped, and count until then as one dishonest identity, inside the fault assumption.

### What the code has today

Checked on main at 2e2ab86:

- **Community records** (`osp-proto/src/community.rs`): one `Community` payload with inner kinds: `delete`, `participation`, `withdrawal`, and the fixture kinds behind `community-fixtures`. `fixture_founding` lists the members allowed to write `fixture_note`s. Nothing names founders, moderators or a roster.
- **Sync** (`osp-node/src/community.rs`): pulls every 3 minutes (`PULL_EVERY`), administration scope first. Far too slow for votes, which need seconds, but right for certified revisions, which a node can catch up on at any time.
- **Keys** (ADR 0010, `keys.rs`): each identity has one current signing key, certified by the identity key. "Several current keys at once" is listed in ADR 0010 as a reason to revisit, not built. A profile can list up to 8 media endpoints (`MAX_PROFILE_NODES`), each with a signed binding (`types.rs:281`). One current key doesn't mean one machine: a copied home directory runs the same key twice.
- **Restore** (ADR 0009): `osp init --restore` makes a new node key and a new home. The backup file holds the profile, posts and follows, not the database's community tables, so a restored node has no record of its past votes.
- **Database:** SQLite in WAL mode with the default `synchronous`, which is `FULL`: a committed transaction is on disk when the commit returns.
- **The clock:** `osp_proto::clock`, which tests and `osp-sim` move forward (ADR 0045, 2.1).
- **Consensus:** none. Malachite isn't in `Cargo.lock`. The trial's code is on a scratch branch, never merged (commit `7b98ad5`).
- **Membership:** none yet. Vouchers, Readers, Writers and Moderators are stage 5 (ADR 0048, not written). See [Order of building](#order-of-building).

## Decision

### Words used below

- **Height:** a revision's place in the chain. The founding record is height 0; the first revision is height 1.
- **Roster at height h:** the identities whose nodes certify revision h. It's fixed before height h starts: the founding roster for height 1, and after that whatever revision h−1 left it as.
- **Quorum:** more than two-thirds of a roster, `floor(2n/3) + 1` of `n`, one weight per identity (Doc 33): 3 of 4, 5 of 7, 14 of 20, 67 of 100.
- **Round:** one try at deciding a height. A proposer offers a revision; the roster prevotes, then precommits. If a round fails (the proposer is offline, the proposal is invalid, votes don't arrive in time), the next round has the next proposer.
- **Certificate:** the quorum's precommits for one revision in one round. It's what proves the revision was certified.
- **Certified state at h:** the founding record plus certified revisions 1 to h, read in order: founders, moderators, the roster and each roster member's certified membership.

### 7.1 Revisions

**New kinds**, added to the ADR 0045 table. All are open to read (choice 6): formal named acts, needed as evidence by certifiers and by anyone checking later. Anonymous elections (stage 8) are separate and unaffected.

| Kind | Scope | Depends on | Who may write | Who may read from a node | Relayed by |
| --- | --- | --- | --- | --- | --- |
| `revision` | administration | the previous revision (or the founding record) and every record it binds | a roster member at its height | anyone | anyone carrying the community |
| `certificate` | administration | its revision | a roster member at its height | anyone | anyone carrying the community |
| `proposal` | administration | its base revision | depends on the change (7.4: a founder) | anyone | anyone carrying the community |
| `approval` | administration | its proposal | depends on the change (7.4: a founder) | anyone | anyone carrying the community |
| `acceptance` | administration | its proposal | the person the change names (7.4: the candidate) | anyone | anyone carrying the community |
| `withdrawal_of_consent` | administration | the approval or acceptance it withdraws | that record's author | anyone | anyone carrying the community |
| `resignation` | administration | the revision that made the appointment | the moderator it appointed | anyone | anyone carrying the community |

**A proposal** says what should change and against which revision:

```text
proposal {
    base,       // the revision this was written against (height and ID)
    changes,    // one or more changes, each typed (7.4's: promote_moderator { candidate })
}
```

**An approval** names one proposal ID and an `until` date: Bob, a founder, approves exactly the bytes Alice proposed (Doc 42, change 1), until that date. The proposal names its community and base, so an approval can't be replayed in another community or for another proposal.

**An acceptance** is the consent of the person a change names, with an `until` date too: Kim signs that she accepts the moderator role she's proposed for (Doc 24: candidates accept voluntarily). Without it the change isn't ready.

**Accepting a public office is also consent to have one's profile passed on in that community** (the maintainer, 2026-12-24; [ADR 0047's amendment](0047-community-subscriptions-and-hosting.md#amendment-2026-12-24-holding-a-public-office-is-consent-to-have-ones-profile-passed-on-there)). The profile names Kim's node, and goes to the community's participating nodes and to nobody else. The office requires it, so she's told before she signs the acceptance, on the phone and at the command line alike. It covers what the office lets her do, recognizing Writers included. It lasts as long as she holds the office, and ends when that does, by resignation, removal or expiry. If she has posted there, that consent stands by itself. How a node reads from the records that an officeholder accepted on these terms, and that the office has ended, is for 7.4's build to settle and show the maintainer.

**Consent runs out, and can be withdrawn** (choice 8, as the maintainer decided it). Deleting evidence and withdrawing consent are different things:

- **Consent is time-limited.** An approval or acceptance counts only in a revision whose `as_of` is on or before its `until`, which is at most 14 days after it's signed (choice 9). Validity reads only the revision's `as_of`, so every node judges it the same way. If Kim accepts and changes her mind, her acceptance runs out after at most 14 days, and she's never appointed on consent she gave long ago. A founder's approval works the same way.

  **A locked revision still completes after consent expires.** Consent is judged at the revision's `as_of`, never at the time it's decided. Suppose a quorum locks on a revision whose `as_of` is within every `until`, and a split then lasts past them. The revision is exactly as valid after the split as before, and it's decided when the split heals. A node judging it again after `until` has passed must reach the same verdict, or a locked quorum could never finish (the [locked-value rule](#72-consensus)). What expiry prevents is a **fresh** revision binding old consent: its `as_of` must be near the proposer's clock, so past `until`.
- **Withdrawing sooner** is a new signed record, `withdrawal_of_consent`, naming the approval or acceptance. It never deletes anything, and it isn't a validity rule, since a node may not have heard of it yet. It tells honest proposers to leave the change out, which they're always free to do, and it shows in the app. So Kim's withdrawal usually stops her appointment at once. If it doesn't reach the proposer in time, the next point applies.
- **A moderator can always resign** (7.4). If Kim is appointed anyway, her resignation takes effect at the next height, with no one's approval.
- **Once certified, nothing is deleted.** ADR 0045's `delete` is refused for approvals, acceptances and withdrawals. A certified withdrawal mechanism, where a withdrawal is itself bound and certified, comes with the general conflict procedure below.

**A revision** is what the roster certifies, and it **binds every record it rests on by ID**:

```text
revision {
    height,
    previous,   // ID of revision h−1, or of the founding record at height 1
    as_of,      // the time this revision is judged at (7.2, 7.3)
    changes: [
        {
            proposal,      // its ID
            approvals,     // the IDs of exactly the approvals counted
            acceptance,    // the ID of the candidate's acceptance, where the change needs one
            evidence,      // the IDs of any further records the change's rule reads
                           //  (7.4: the candidate's Writer recognition)
        }, …
    ],
    roster,     // only if it changes: joins, refreshes and leaves with their evidence (7.3),
                // and the set commitment of the resulting roster (ADR 0045, osp-set-v0:roster)
}
```

At most 64 KiB, like a founding record. At most 200 roster entries a revision, so a large batch spans several. Bound IDs are 32 bytes each; a full revision of 200 roster entries with two vouchers each comes to about 30 KiB.

**A certificate** carries the height, round, revision ID and the quorum's precommits: which roster members signed, as a bitmap over the roster sorted by key, and for each signer its signature and the ID of its key certificate (ADR 0010). It's a separate record because a record can't contain its own proof (Doc 32, §1). Several nodes may assemble a certificate for the same revision from different sets of precommits; any valid one proves it. A node keeps and serves the first valid one it gets for each revision, so sync carries one, not one per assembler.

**Governance evidence is kept for good.** A certified revision, its certificate, and every record the revision binds (proposals, approvals, acceptances, vouchers, Writer recognitions, withdrawals), plus the key certificates its signers used, are **governance evidence**. On every node that carries the community:

- **They count against the owner's budget, which is never exceeded.** Within it they're dropped last: after every other record and file of the community. Stage 12's retention rules must keep them too. If a node's budget can't hold a community's whole history, it keeps the chain of revisions and certificates and drops the oldest heights' bound records first. It then tells its owner ("this node keeps only recent governance history of this community; raise the budget to keep all of it") and answers `latest` as a **partial history carrier**, so nobody counts on it for old evidence. It never drops anything silently, and it can still certify, since that reads the certified state, not old evidence.
- **Full history depends on carriers that choose to keep it.** No one is required to. At a few megabytes a year for a 100-member community (7.5 measures it) against a 10 GiB default budget, most carriers will. A history is checkable from its founding for as long as one full carrier is reachable.
- A `delete` never hides them. An author can delete their own post; they can't take back a voucher that a certified revision bound, or the voucher stops being evidence for anyone. A delete of bound evidence is stored and ignored.
- Revocation keeps them (ADR 0045's rule for certified governance).

So Jimmy, joining ten years from now, asks any full carrier for the chain and gets each revision with its certificate and everything it names. Each is a signed record he checks himself. If something bound is missing everywhere he asks, he can't verify past it, and says so: a history he can't check isn't one he takes as true.

**Certified, not stored, is what counts.** A revision without a valid certificate is a candidate and changes nothing. A node applies revision h once it holds revision h, its certificate, all bound records, and every revision below it. An uncertified proposal or approval confers nothing (Doc 32, §4).

**The derived view** gives the community's certified state: height, latest revision, roster with each member's certified `valid_until`, founders and moderators (later rules and seats). It's kept in its own tables and rebuilt from certified revisions alone, as every view is in ADR 0045 (2.3).

**Compatible changes go together.** Each change has a **slot**, what it changes: a moderator promotion's slot is "moderator role of Kim"; a later rule change's is that rule. A revision carries at most one change per slot.

**Stale, duplicate and contradictory proposals** (choice 8, as the maintainer decided it):

- A proposal is checked when it's included, against the certified state at h−1, not against its base. Its approvers must hold the authority **then**: a founder who has left since approving no longer counts.
- If any revision after its base changed the same slot, the proposal is stale and needs a new proposal against the newer base. A changed agreement never inherits approval for different content (Doc 32, §4).
- **Compatible proposals** (different slots) go ahead normally, together or apart.
- **Duplicates** aren't a conflict: two proposals with the same outcome in the same slot, such as two proposals to promote Kim. Either may go in; the other is then already satisfied and is never applied twice.
- **Contradictory proposals need political resolution, never the technical proposer's pick.** Five founders, two proposals to change the same rule, each with legitimate approval: neither has precedence, and whoever happens to be the round's proposer, perhaps an ordinary Reader, mustn't decide which rule the community adopts (Doc 32, §4). That needs a deterministic, certified procedure, holding only that one governance item, not the community.

  **Stage 7 doesn't build it,** because nothing in stage 7 can contradict: promotion only has duplicates. Instead, **every change kind declares how it conflicts** in code: `Duplicate` (same slot, same outcome merges) or `Contradicts`. A kind that can contradict another can't be enabled until the procedure exists; a test fails if one is. The stage that first adds such a kind (rule changes, removals: stages 10 and 11) specifies the procedure.

  **The likely shape, for that stage:** nodes can only agree on which proposals compete if their existence is certified, since a node can't know about a proposal it hasn't received. So the procedure probably starts with a certified record opening the item, which holds that slot; proposals attach to it, every node sees the same set, and the political rule decides among them. That's the per-item hold, and the certified withdrawal of consent fits the same record.

### 7.2 Consensus

**The core.** The Malachite crates `arc-malachitebft-core-consensus` and `arc-malachitebft-core-types`, pinned at `=0.8.2`, the version trial 1b tested, default features off and `std` on, in a new crate, **`osp-certify`** (choice 1). It holds the context, the revision and certificate checks, and an in-process test network on the test clock, with no networking or database of its own; `osp-node` wires it to `osp/certify/0`, the database and the clock. OSP's host code supplies what the core leaves out, as the trial did:

| Trial item | What the host does |
| --- | --- |
| 1. `ProposalAndParts` | The proposal's one part is the revision record's exact bytes. Each roster node checks the revision (below) and answers `Valid` or `Invalid`. `ProposalOnly`, where the core takes every value as valid, is never used. |
| 2. Catch-up | Certified revisions and certificates travel by community sync (administration scope, pulled first). A node that holds a valid certificate for its current height or higher hands it to the core as a decided value and moves on. A roster node can also ask a peer directly (`latest`, below) when it sees votes for a higher height. |
| 3. Durable log | Each log entry the core asks for is written to a `certify_log` table, keyed by identity and community, in its own transaction, on disk when the commit returns, before the core gets its answer. On restart, the node replays the log of each open height. A height's entries are deleted once it's certified; the highest height and round this identity voted in is kept per community. |
| 4. No target time | `StartHeight` is always given no target time, so every timer comes from the host and the test clock drives all of them. |
| 5. Certificate checks | Commit, polka and round certificates are checked by the host: rebuild each vote's bytes, check its signature and key certificate (below, [Old keys](#old-keys)), check the signer is on that height's roster, count each identity once, compare against the quorum. |

**Values and addresses.** A height is a revision height; a value is the revision's 32-byte object ID; an address is an identity's public key, with weight 1.

**Votes are signed by the member's certified signing key** (choice 4), the key their posts are signed with (ADR 0010). Every vote and proposal signs domain-separated bytes, `osp-certify-v0:` and the message type, community ID, height, round and value (or nil), so a vote can't pass for anything else in OSP or in another community. A message carries its signer's key certificate, so anyone can check it back to the identity. One key doesn't mean one machine; [A node never contradicts its own votes](#a-node-never-contradicts-its-own-votes) covers copies and restores.

**When a revision is valid.** A roster node prevotes for a revision at height h only if all of these hold, and they read **nothing but the certified state at h−1, the records the revision binds, and the revision's own `as_of`**:

1. `previous` is certified revision h−1. A node behind catches up first.
2. Every bound record is present (fetched from the proposer with `get` on `osp/community/0` if missing), is signed correctly, and is in this community.
3. Each change meets its rule against the certified state at h−1, using exactly the bound approvals, acceptance and evidence (7.4 for promotion). No two changes share a slot; none is stale.
4. Each roster entry meets 7.3's rule at `as_of`.
5. `as_of` is no earlier than revision h−1's.

So two honest nodes holding the same certified history reach the same verdict on the same revision, whatever else each has heard of, and Jimmy checking it in ten years reaches it too. A node can hold a renewal or an approval the proposer didn't bind; that doesn't make the proposal invalid, only something a later revision can use.

**One check reads the live clock, and only live certifiers make it:** `as_of` must be within 2 minutes ahead of and 10 minutes behind the node's own clock. It stops a proposer from judging the roster at a time of its choosing, such as a week ahead so that members not yet expired count as expired. A node whose clock is off may refuse a fair revision; that costs a round, not a wrong history. A historical verifier skips it, since a certificate shows a quorum made it then.

**The clock check must never strand a locked value.** In Tendermint, a node that has precommitted a value v is *locked* on it: it won't prevote a different value unless that value comes with proof that a quorum prevoted it in a later round. Suppose most of a 20-member roster locks on v, and a split then lasts two hours. When it heals, v's `as_of` is two hours old. If the clock window made v invalid, the locked nodes would refuse v and every other value, and the height could never be decided. So:

- The window applies only to a value proposed **fresh** (no earlier round in which a quorum prevoted it). A value proposed again with such proof, Tendermint's "valid round", is checked against every rule except the window.
- A node's verdict on a value is fixed, for that height, the first time it gives one. It doesn't change because time has passed.

A test locks a quorum on a value, holds a split for longer than the window, heals it, and checks the value is decided (7.2 tests).

Valid means valid by these rules, and nothing else. There's no setting by which an owner makes their node refuse a decision they dislike (aim 2).

**One instance per community and height, and only when there's a change.** A roster node starts height h when it holds a change ready to include (an approved, accepted proposal, or roster upkeep due under 7.3), or when a roster member of height h sends it a validly signed proposal or vote for h. Until then nothing runs: no rounds, no messages, no timers. A node woken by votes that sees no valid proposal and has no change of its own leaves the height after 3 rounds, keeping its log, and starts it again on the next proposal or vote with a higher round. A roster member's votes can wake a node that ends up seeing no valid proposal at most once an hour; further empty wake-ups from that member are ignored. A valid proposal always wakes a node.

**The proposer** of round r at height h is the roster member at position `(s + r) mod n` in the roster sorted by key, where `s` is the first 8 bytes of revision h−1's ID, big-endian, mod n. Every node computes the same one, and the order shifts at each height. The proposer builds the revision from the ready changes it holds; if it holds none, it proposes nothing and the round times out.

**Messages travel directly.** A new request protocol, `osp/certify/0`, on the media endpoint, relay-only like `osp/community/0`:

- **`message`**: a signed proposal (with its part) or vote. Each roster node sends its own messages to every other roster member of that height. Answered with an empty acknowledgement; a receiver drops anything not signed by a roster member of a height it's at or near.
- **`latest { community }`**: the answering node's latest certified revision and certificate, and the highest height and round at which it has seen a vote from the asker's identity.

A roster member's media endpoint comes from the signed bindings in their profile, fetched like any profile. (**Open:** a profile is passed on only for somebody who posted in the community and, once offices are built, for its officeholders. An ordinary member who never posted is on the roster too, and how their node is found is settled before consensus is built: [Doc 42](../42-p12-build-plan.md#stage-7--governance-history-and-certification-docs-32-33-adr-0050), 7.2.) Votes aren't records and never enter `community_records` or community sync; certified revisions and certificates do. A node not on the roster learns of certified revisions by sync alone.

**Timeouts** (choice 3), on the test clock, growing each round so a slow network catches up instead of failing forever:

| Step | Round 0 | Added each round | At most |
| --- | --- | --- | --- |
| Propose | 30 s | 15 s | 10 min |
| Prevote, precommit | 10 s | 5 s | 10 min |
| Resend own latest messages | every 60 s while the height is open | | |

OSP certifies governance, not payments: reliability and low use of an SBC's resources come before speed. These are starting values; 7.5 measures how long certification actually takes, and they change if the measurements say so.

**The smallest roster is 4** (choice 2): the smallest that can certify with one member away, 3 of 4. It's a floor, not a target. Communities form from groups of qualifying participants (Doc 22), which should usually give a founding roster well above it.

- A founding roster (stage 9) or a fixture with fewer than 4 can't start the chain. Stage 9 keeps founding pending until it has 4.
- If leaves take a roster below 4, the community is in **limited governance**: only revisions that add members are certified, and nothing else until the roster is 4 or more. Posts, replies, hosting and authorized moderation go on (Doc 33, decision 8).

**When the roster can't certify** (a split, too many nodes off), governance waits. Proposals stay pending and nothing is decided by timeout. The threshold is never lowered and nobody is removed for not answering (aim 3).

**If two certified revisions are ever seen at the same height,** a node keeps both with their certificates, applies neither or anything above them, and shows the community's governance as disputed. Ordinary activity goes on. Two certificates for different revisions at one height are proof in themselves: they name the identities who signed both. What happens next is recovery, stage 12 (Doc 33, decision 9). Stage 7 detects it, keeps the proof and stops.

**Equivocation** (one identity signing two different votes in one round) is kept as proof, in its own table, and logged. Consequences for the identity are stage 10's.

### A node never contradicts its own votes

The durable log covers a crash. It doesn't cover the rest (choice 4, as the maintainer added):

| Case | What happens to the log |
| --- | --- |
| Crash and restart | The log is on disk; replayed. |
| Key rotation on the same node | The log is keyed by identity, not by key, so it carries on. |
| Moving to new hardware, or `osp init --restore` | The new home has no log. The old one may have voted at a height still open. |
| Restoring an older copy of the home directory | The log is older than the votes the identity has sent since. |
| Two copies of the same home running at once | Two logs, each unaware of the other's votes. |

**The start-up check.** The log records the machine and home directory it was written on (the machine ID and the home's path). Before a node votes in a community after any start, it asks roster members `latest`:

- **After a move or a restore** (the log is empty while the identity is on the roster, or its machine or home directory has changed), the node waits for answers from a quorum of the roster **not counting itself**, and is **fenced**: it follows heights without voting until certified height passes the highest height any answer reports this identity voting at, plus one. Then it votes again.
- **After an ordinary restart** (same machine, same directory, a log), it votes once it has answers that, with itself, make a quorum. If any answer reports a vote from this identity beyond its own log, it's fenced the same way.

Why the first is enough under the fault assumption: the copy that's gone could only have voted at a height whose previous revision was certified, so at most one past the last certified height while it ran. A quorum certified that height. Any quorum of the other members shares at least one honest member with it, besides this identity, who reports a vote at that height. So the fence covers every height the old copy could have voted at. A moved node that can't hear from a quorum of the others doesn't vote; in a 4-member roster that means all three others.

What the lighter check after an ordinary restart leaves open: an older copy of the database put back over the same directory on the same machine looks like a restart. It's caught if any member reports a vote from beyond its log. Every honest member that received one does, and votes go to every roster member, so it's missed only if the votes it lost reached no honest member, or none of those answered. If it's missed, the node can sign a vote contradicting one it already sent: **accidental equivocation by an honest owner**, not only deliberate dishonesty. Safety counts it the same way: that identity is one of the faulty third, and together with dishonest members it uses up the margin the fault assumption gives. So restoring is done with `osp init --restore`, which starts a new home and gets the strict check, the runbook says not to copy a home back over itself, and 7.5 tests the in-place restore and reports how often it's caught. The cost of the strict check on every start would be a small roster stopping whenever one node restarts while another is away.

**Copies running at once.** A node that receives a vote signed by its own identity that isn't in its own log stops certifying in that community and tells its owner, in `osp status` and the app: "another node is certifying as you". It doesn't resume until the owner runs `osp certify resume` (from the node's own terminal) after stopping the other copy, and then the start-up check runs again. Both copies may stop; that's one absent member, not a wrong history. Votes the two already sent are one identity's equivocation, which the core counts once and the fault assumption covers.

### Old keys

Certificates signed before a key's revocation stay valid (ADR 0045). But a signature doesn't show when it was made, and someone who steals or later finds an old key can sign as if it were earlier (Doc 33 left this open). Stage 7 adds no new key scheme. It states its assumptions and narrows what an old key can do:

- **A vote counts only within its key's lifetime.** A vote's key certificate must be dated no later than the revision's `as_of`, and the key must not have been revoked before `as_of` (ADR 0010's dated revocation). A key stolen after it was retired can sign only for revisions dated inside the window it was current.
- **Certified heights are fixed.** Once a node holds certified revision h and what it binds, nothing signed later changes them: a backdated approval can't be added to a revision that's already certified, because the revision binds the exact IDs.
- **Forging history takes a quorum of an old roster.** To make a second chain from height k, Mallory needs the signing keys of more than two-thirds of roster k, all current at the same `as_of`. One stolen key forges one member's votes, never a certificate.
- **The assumption:** fewer than a third of any roster's identities are faulty at once, counting dishonest members, identities whose home was restored over itself and equivocated by accident (above), and keys of that roster later in one dishonest hand. If more are, Mallory can build a second chain from that height. A node that holds the real one sees two certified revisions at one height and marks the community disputed (above). A node joining later that's offered only the forged chain can be misled, until it meets the real chain from any other carrier, and then it too sees the dispute. Fork proof names the keys involved, so it's evidence of the theft.

Witness timestamps (Doc 36, decision 33) or keys that change by time period would close this further. They aren't needed to start: departed members' old keys are the likely weak point, and a forgery needs many of them from the same window.

### 7.3 Rosters

**The founding roster** is fixed by the founding record. For a real community that's stage 9's founding electorate (Doc 32, §5: prospective founders can't certify their own appointment alone). For a test-only community, `fixture_founding` gains `founders` and `writers` lists, and its `members` are the founding roster.

**After that, the roster is all recognized members** (Doc 33, decision 6), one weight each: not founders only, and not whoever is reachable.

**Each roster entry carries certified membership:** the identity, the IDs of the counted vouchers that make them a recognized member (stage 5), and `valid_until`, when that membership ends unless renewed. So the certified state knows, without anything else, until when each member is a member.

**Changes, each with evidence bound in the revision:**

- **Join:** the vouchers that make the identity a recognized member at `as_of`. Each voucher's issuer must be on the certified roster with `valid_until` after the voucher's issue date. That stops the check at certified history instead of following vouchers back without end. (Stage 5 decides the voucher's own fields and its proof that the issuer qualified, which the revision binds with it.)
- **Refresh:** a member's renewal vouchers, giving a later `valid_until`.
- **Leave, by withdrawal:** the member's own withdrawal record.
- **Leave, by expiry:** valid only if the member's certified `valid_until` is at or before `as_of`. Nothing about absence has to be shown: the certified state already says when the membership ends.

Leaving the roster removes no vote, role or membership: the roster isn't the electorate, and stage 8 freezes electorates separately. Renewals themselves still don't go through the chain (Doc 32, §3): a renewed voucher works for posting and standing the moment it arrives. A refresh only brings the roster's copy up to date, so that leaving by expiry is something every node can decide the same way.

**Unreachable isn't leaving.** No roster change is ever made from a node not answering (aim 3).

**A roster change takes effect at the next height:** revision h, certified by roster h, sets roster h+1. There's one roster per height and never two successors.

**Upkeep, ahead of need** (choice 5). Each roster node checks once a day, and at each certified `valid_until` it knows of:

- **Refreshes come early.** A member whose `valid_until` is within 10 days and whose renewal the node holds is due a refresh. Vouchers renew around day 20 of 30 (stage 5), so refreshes ride in batches, while the member and the quorum are both there.
- **Joins** are due as soon as the node holds the evidence.
- **Leaves by expiry** are due at `valid_until`; leaves by withdrawal at once. A member who withdraws stops voting at once, even before the leave is certified (Doc 33, decision 7).
- **At most one upkeep revision a day**, except for withdrawals, up to 200 entries each.
- **A warning before quorum is at risk.** If the members whose `valid_until` falls in the next 7 days, with no renewal in sight, would take the rest below quorum, every roster node shows it to its owner and the community's members see "governance needs renewals". It tells people while there's time; it doesn't change anyone's standing.

A member removed by expiry whose renewal simply arrived late rejoins at the next upkeep, with the renewal as evidence.

**Investigated: future-dated roster changes** (the maintainer's addition to choice 5). The idea was to certify, while the quorum is still there, a removal that takes effect later, at Jimmy's expiry. It doesn't escape the problem: each height's roster is fixed before the height starts, from a revision already certified. A removal dated T can only apply at the first height after a revision certified after T, and that revision is certified by a roster that still includes Jimmy. One certification after T is unavoidable. Removing members before T would be premature, and making a height's roster depend on the time it starts would let honest nodes disagree about who votes. What does reduce the risk is what's above: refreshes early, so only real expiries are ever pending; leaves certified at each expiry, one batch at a time, while the rest are there; and the warning. The case they don't cover is many members leaving at once and their nodes going quiet: a community winding down. That's Doc 33's planned transition to a smaller roster of willing custodians (decision 10), which uses this same certified roster change and is stage 12's. Stage 5 should avoid making it common: founding evidence converted on one day would expire on one day, so stage 5's spec should stagger first expiries. 7.5 runs a mass-expiry case to show what happens.

### 7.4 First use: promoting a moderator

Alice, a founder, proposes Kim as a moderator. Kim accepts. Bob, another founder, approves. With three founders, Alice's and Bob's approvals are two-thirds. A roster node includes the proposal, binding the two approvals, Kim's acceptance and her Writer recognition; the roster certifies it; from that height on every node treats Kim as a moderator.

- **The change:** `promote_moderator { candidate }`. Slot: the candidate's moderator role.
- **The proposer** of the proposal is a founder at its base. Proposing isn't approving: Alice also signs an approval, so every counted founder has an approval record.
- **The candidate**, at h−1, holds a Writer recognition (stage 5, bound as evidence) and isn't already a moderator, has a roster entry with `valid_until` after `as_of`, and has signed an acceptance whose `until` is on or after `as_of`. Every counted approval's `until` is too.
- **What the candidate is told before accepting** (the maintainer, 2026-12-24): that her profile, which names her node, will be passed on to the community's participating nodes while she holds the office, and that the office requires it ([7.1](#71-revisions)).
- **Resignation.** A moderator can always resign: Kim signs a `resignation { appointment }`, naming the certified revision that appointed her. It's valid only while that appointment is her current one, so it can't be replayed against a later appointment: if she resigns, is promoted again a year later and accepts, her old resignation names the old revision and does nothing. It's a ready change at once, like a roster withdrawal, with no approvals and no conflict. Her node stops acting as a moderator as soon as she signs. The certified view drops her role at the next height. It's never refused, and nothing can make her a moderator again except a new promotion she accepts.
- **The approval threshold** (Doc 24: two-thirds of founders; Doc 26: rounding up): bound approvals from at least `ceil(2F/3)` founders, where F is the number of founder seats filled at h−1 (choice 7). A founder whose standing has lapsed (no roster entry valid at `as_of`) fills their seat but can't approve, so a lapse never shrinks F into a smaller majority (Doc 26). With 3 founders that's 2; with 5, 4; with 7, 5. Each founder counts once, whatever their other roles.
- **The founders at h−1** come from the founding record and certified revisions. Stage 7 has no founder changes (stage 8's elections); test communities list founders in the fixture.

Kim's moderator role is part of the derived view from the certified height. Lapse of her standing suspends it, as Doc 24 says; that's stage 5's standing, read by stage 10's moderation.

### 7.5 The measured run

Marks are set in `docs/testing/p12-certification.md` before the run, against the aims. Two parts:

**Acceptance, with real nodes on the simulated network where it's networked:** rosters of 4, 7, 20 and 100 (Doc 42 lists 3; with choice 2 the run checks that a roster of 3 is refused, and one that drops to 3 is in limited governance), a 60/40 split that heals, crash and restart between prevote and precommit, a node restored from an older home copy, two copies of one home running at once, key rotation and revocation, and churn: members joining, refreshing, expiring and withdrawing through many heights, including a mass expiry.

- Aim 1: conflicting certified revisions at one height: 0.
- Aim 2: revisions certified with an invalid change (one approval short, a stale base, no acceptance, a lapsed founder counted): 0.
- Aim 3: members removed while their certified membership was valid: 0. During the split neither side certifies; after it heals certification resumes, with the time to the first certified revision reported. Deadlines count only nodes that were online.
- Aim 4: a node joining after the last height verifies every revision from the founding record from sync alone, and reaches the same verdict as the certifiers on every one, including after the keys that signed early heights were rotated and revoked. A forged second chain built from revoked keys is shown as disputed, not taken.
- Aim 5: zero messages while nothing changes; upkeep revisions per member per month; the hourly wake bound holds against a roster member sending empty votes.
- Aim 6: equivocations across every restart, key rotation, move and `osp init --restore`: 0. Two copies at once: both stopped, with the votes they sent before that and the time to detect reported. An older database restored over the same directory: how often the start-up check catches it, and any accidental equivocation it causes, reported as a fault, not hidden in a total. Fenced heights reported.
- Governance evidence: bytes per community per year, and a node at its budget becoming a partial history carrier without exceeding it.
- **Latency:** time from a change being ready to its certification, by roster size, with these timeouts. It's what the timeouts are judged by.
- **Cost on the hardware:** CPU per node per revision on the ODROID M1S once it arrives (week of 2026-12-07), and the Pixel 3 XL stand-in until then.

**Exploratory, on `osp-certify`'s in-process network:** rosters of 500 and 1,000. Every roster member sends to every other, so messages grow with the square of the roster: at 1,000, about 3,000 messages in and out per node per round, by the trial's numbers. Measured, not assumed: messages and bytes per node per revision, signature checks, certificate size, roster storage, peak memory, and time to certify. **The certificate's size** is the one known limit: at about 140 bytes per signer, a 1,000-member roster's 667 signers make about 91 KiB, under the 128 KiB object limit, which a roster of about 1,400 would pass. The architecture doesn't change before these numbers are in; if they show a limit, the options (certificates in parts, smaller certification committees, which Doc 32 left for when scale calls for them) come back to the maintainer.

Report: `docs/testing/p12-certification.md`.

## Order of building

Doc 42 puts stage 5 (standing) before stage 7, because rosters come from membership vouchers and promotion needs Writers. This spec comes first, at the maintainer's request (elections need stage 7), so the parts are built in this order:

- **7.1 and 7.2** on test-only communities: the fixture's members as the roster with a fixed `valid_until`, its founders and writers as listed. Nothing here needs stage 5.
- **7.4** the same way, with fixture writers, and again on real standing once stage 5 is built.
- **7.3** reads stage 5's vouchers. Joins, refreshes and leaves can be built and tested with fixture evidence, but the real evidence waits for stage 5's code.
- **7.5** runs once 7.3 reads real vouchers, so churn is real expiry and renewal. The exploratory large rosters can run earlier, on fixtures.

**Paused after 7.1a (2026-12-04).** The maintainer put stage 5 back ahead of the rest of stage 7, as Doc 42 orders it. 7.1b and the parts after it resume once stage 5 is built ([ADR 0048, Order of building](0048-community-standing-and-sponsorship.md#order-of-building)).

## Tests

- **7.1:** round trip of each kind; size limits; a revision missing a bound record isn't applied; a delete of bound evidence is ignored, and of an approval refused; at a full budget, other community records go first, then the oldest bound records, the budget is never exceeded and the node reports itself a partial history carrier; a stale proposal refused; two changes in one slot refused, a duplicate applied once; every change kind declares its conflict rule and none is `Contradicts`; an approval or acceptance past its `until` not counted; an honest proposer leaves out a change whose consent it holds a withdrawal for; an approval by a founder who has since left not counted; the derived view rebuilt from certified revisions equals the incremental one and survives a restart.
- **7.2, `osp-certify` on its own** (the in-process network on the test clock, as in trial 1b): an invalid revision never decided; two nodes holding different unbound records reach the same verdict on the same revision; a historical check of every height agrees with the live one; the log replayed after a crash at each step, with no equivocation; catch-up from a certificate; a quorum locked on a value through a split longer than the clock window decides that value after it heals; a verdict on a value doesn't change with time; a quorum locked on a revision through a split that outlasts its consent's `until` decides it after the split, and a fresh revision binding that consent is refused; votes with the wrong domain, community, height or signer refused; certificate checks, including duplicate signers and one identity under two keys; the wake bound; nothing runs with nothing to do.
- **Votes after restarts:** the start-up check fences a node with an empty log, a moved one, and an older copy on another machine or directory, until the right height, waiting for a quorum of the others; an ordinary restart with a log isn't fenced unless a member reports a later vote; an older database restored over the same directory is fenced when a member reports a later vote; a key rotation on the same node isn't fenced; a second copy is detected and both stop; `osp certify resume` runs the check again.
- **Old keys:** a vote with a key certified after `as_of`, or revoked before it, refused; verification of old heights after rotation and revocation; a second chain signed with revoked keys shown as disputed.
- **7.2 on the simulated network, with real nodes:** a 4-node roster certifies a revision through `osp/certify/0`; a node restarted mid-height rejoins; a node off the roster gets the revision by sync.
- **7.3:** join, refresh and both leaves from bound evidence; a leave by expiry refused before `valid_until`; no leave from silence; an `as_of` too far ahead refused by a live node, not by a historical check; changes take effect at the next height; the quorum warning; limited governance below 4.
- **7.4:** promotion with 2 of 3 founders; refused with 1; refused without acceptance or Writer recognition; a lapsed founder fills a seat but can't approve; Kim's withdrawn acceptance keeps an honest proposer from including her, and her resignation after an appointment she didn't stop drops the role at the next height; a resignation naming an earlier appointment does nothing to a later one.

**Exit (from Doc 42):** under the stated fault assumption, no two conflicting revisions are ever certified, and certification resumes after the split heals.

## Choices for the maintainer

The first seven taken as leaned, 2026-12-04, with the additions noted. Choice 8 decided by the maintainer the same day, not as leaned. Choice 9 taken as leaned.

1. **The library and where it lives.** Taken: **Malachite pinned at `=0.8.2`, the version trial 1b tested, in a new crate, `osp-certify`.** ARM64 cost is measured on the ODROID M1S when it arrives (7.5).
2. **The smallest roster.** Taken: **4**, as a floor, not a target. Founding from larger groups should usually give more.
3. **Timeouts.** Taken: **as in the table.** Reliability and low resource use before speed; 7.5 measures actual latency rather than assuming these are right.
4. **Which key signs votes.** Taken: **the member's certified signing key.** Added: one key isn't one machine, so the log must hold up through rotation, migration, restore from older backups and copies running at once. [A node never contradicts its own votes](#a-node-never-contradicts-its-own-votes) does that with a start-up check and a fence.
5. **When roster changes are made.** Taken: **daily, at each expiry, withdrawals at once**, plus a check before upcoming expiries threaten quorum. Future-dated changes were investigated; they can't avoid one certification after the expiry ([findings](#73-rosters)). Early refreshes and the quorum warning are what this version does instead.
6. **Who may read proposals, approvals and acceptances.** Taken: **anyone.** Formal acts, not private conversations; anonymous elections are unaffected.
7. **The founder count for two-thirds.** Taken: **every filled founder seat, lapsed founders included,** who can't approve while lapsed.
8. **Contradictory proposals, and withdrawing consent.** The leaning was that the proposer includes one of two contradictory proposals, and approvals can't be withdrawn. **Decided otherwise:** the proposer, perhaps an ordinary Reader, must never decide which rule a community adopts, and nobody is held to consent they've changed their mind about. So: compatible proposals go ahead; duplicates aren't a conflict; contradictory ones need a deterministic certified procedure that holds only that item, deferred to the first stage with a kind that can contradict, and until then no such kind can be enabled. Approvals and acceptances are time-limited, a signed withdrawal is honoured by honest proposers, a moderator can always resign, and certified evidence is never deleted ([7.1](#71-revisions), [7.4](#74-first-use-promoting-a-moderator)).
9. **How long consent lasts.** Taken: **at most 14 days from signing**, the signer free to choose a shorter period. Two weeks covers founders on different schedules approving one at a time, and a certification stalled longer than that should be approved again rather than carried through on old consent. Shorter, such as 3 days, frees Kim sooner but makes founders re-approve whenever a quorum is slow; longer, such as 30 days, matches voucher lifetimes but holds Kim's consent for a month.

## The maintainer's review (2026-12-04)

Beyond the seven choices, four issues affecting long-term survival and independent checking. Each changed this version:

- **A. Historical evidence must be preserved.** A revision named proposals but not the approvals counted, and approvals could be deleted. Now a revision binds the exact approvals, acceptance and standing evidence by ID; all of it is governance evidence, dropped last within the budget (second review) and never hidden by a delete ([7.1](#71-revisions)).
- **B. Nodes must agree on what makes a revision valid.** "No contradictory ready proposal is known", a renewal one node held and another didn't, and approval withdrawals all made validity depend on what a node had heard. Now validity reads only the certified state, the bound records and `as_of`; roster entries carry certified `valid_until`, so a leave by expiry needs no negative evidence; the one live-clock check is for live certifiers only ([7.2](#72-consensus), [7.3](#73-rosters), choice 8).
- **C. Historical signing-key compromise.** Assumptions stated, votes limited to their key's lifetime, and tests of verification after rotation and revocation ([Old keys](#old-keys)).
- **D. Large communities.** Exploratory in-process runs at 500 and 1,000 members, measuring certificate size, roster storage, bandwidth and peak memory, with no change to the architecture before the numbers ([7.5](#75-the-measured-run)).

### The second review (2026-12-04)

The maintainer agreed with the revised version (permanent evidence subject to storage limits and carrier responsibilities, deterministic validity, certified expiry, early renewal and the quorum warning, staggered first expiries, 500 and 1,000 members), accepted the old-key assumptions for this stage and the restore safeguards with their limits, decided choice 8 ([above](#choices-for-the-maintainer)), and raised three points:

- **Storage budgets.** "Never evicted" and "dropped last" were different guarantees, and an owner's budget can't be silently exceeded. Now evidence counts against the budget and goes last; a node that can't hold the whole history says so and answers as a partial history carrier ([7.1](#71-revisions)).
- **The consensus clock.** The window on `as_of` mustn't stop a quorum finishing a value it locked on before a long split. Now the window applies only to fresh values, verdicts are fixed per height, and a test covers it ([7.2](#72-consensus)).
- **Restore limitations.** An older database restored over the same directory can equivocate by accident, not only through dishonesty. Now the fault assumption counts it, and 7.5 tests and reports it ([A node never contradicts its own votes](#a-node-never-contradicts-its-own-votes)).

### Acceptance (2026-12-04)

Choice 9 taken, and accepted with two details, both now in the text:

- **Consensus safety when a locked revision completes after consent expires:** consent is judged at the revision's `as_of`, so a locked revision stays valid and completes; only fresh revisions can't bind expired consent ([7.1](#71-revisions)), with a test.
- **Resignations name the appointment** they end, so one can't be replayed against a later appointment ([7.4](#74-first-use-promoting-a-moderator)), with a test.

## Decided while building

Code is built from this ADR, so details settled while writing it are recorded here.

- **7.1 comes in two PRs.** 7.1a puts the kinds and the revision check in `osp-proto` (`governance.rs`), as plain functions both the node and `osp-certify` call, so there's one implementation of what makes a revision valid. 7.1b adds the certificate's format and checks, the node's intake, the evidence rules and the derived view. Until 7.1b a node refuses governance records on intake, as it does any kind it can't check.
- **A revision's entries:** an included proposal binds its approvals, acceptance and evidence; a resignation is an entry of its own, with no approvals. At most 64 entries a revision and 64 approvals an entry. `evidence` must be empty until stage 5 defines a kind of evidence.
- **A promotion is a proposal of its own,** one change, so its single acceptance is never in doubt.
- **A duplicate never applies twice:** written before the promotion it duplicates, it's stale; written after, the candidate is already a moderator. Both are refused.
- **Founders at a proposal's base are today's founders.** None change until stage 8's elections, which must keep the founders at each height.
- **Times are RFC 3339 strings,** like `published`: `as_of` and `until`. Consent's 14 days are checked against the record's own `published`; the signer can only shorten their own consent by backdating it.

## Consequences

- Each community gets one certified history, checked by anyone from the founding record with the same verdict as its certifiers, and stages 8–12 write their decisions into it rather than each building their own.
- About 105 crates join the build through `osp-certify`, all permissive, with no networking or runtime of their own (trial 1b).
- Every recognized member's node is on its community's roster and does certification work for each governance change and each upkeep revision: tens to hundreds of messages, a few milliseconds of signature checks. A steady community certifies upkeep every few days, batched; nothing runs between.
- Governance evidence grows for good: every voucher a roster entry rests on, every approval. Stage 12's retention must keep it, and the budget drops it last. A 100-member community refreshes each member about 18 times a year, each with its two vouchers: roughly 1,800 refreshes and a few megabytes a year, mostly the vouchers themselves. 7.5 measures it.
- A node that's restored, moved or copied sits out a height or two before it certifies again, and an owner running two copies at once is told and has to stop one. An older database put back over the same directory is caught only by a member reporting a later vote; if it isn't, its owner's node can equivocate by accident and counts as faulty (above).
- No contradictory governance change exists until a stage builds its resolution procedure. Stages 10 and 11 can't add rule changes or removals without it.
- **What the fault assumption doesn't cover.** Someone controlling a third or more of a roster's identities can stop certification, and with more than a third can certify two conflicting histories. They'd need that many recognized memberships: two vouchers each from established members, backed by checked work on three days in 30 (stage 5). In a 4-member community that's 2 identities; in a 100-member one, 34. A fork is detected the moment both certificates meet, names the identities that signed both, and stops governance there; it isn't prevented. The same holds for a quorum of an old roster's keys, collected later. Small communities are the cheapest to attack; how cheaply identities can be made is the P15 Sybil review's question ([roadmap](../06-roadmap.md)), and stage 7 adds no new identity mechanism for it.
- A community whose roster can't reach quorum, through a split or too many nodes gone, keeps its last certified governance indefinitely. Recovery from a permanently lost quorum is stage 12's, and not every community will survive it (Doc 33, decision 9).
