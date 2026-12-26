# ADR 0045: Community records, store and sync

**Status:** Accepted (2026-11-30), the maintainer took every leaning in [Choices](#choices-for-the-maintainer). The spec for stage 2 of the [P12 build plan](../42-p12-build-plan.md#stage-2--community-records-and-sync-docs-32-34-adr-0045). It builds on [ADR 0041](0041-public-communities-and-stewards.md) and carries out decisions 1–3 of [Doc 32](../32-p12-technical-identity-and-governance-history.md) and 11–13 and 19 of [Doc 34](../34-p12-technical-subscriptions-sync-and-hosting.md), as changed by Doc 42's change 1 (no canonical JSON) and change 2 (test-only communities behind a cargo feature). Code follows in parts 2.1–2.5, one PR each.

## Context

Every later P12 stage adds records to a community: subscriptions, membership vouchers, placements, replies, governance revisions, ballots, reports. They all need the same four things first: a way to say which community a record belongs to, a place to keep records that have been checked, a way for a record to wait when something it depends on hasn't arrived yet, and a way for records to travel between the nodes carrying a community. Stage 2 builds those four, and a clock that tests can move forward, and nothing else. No real community can be founded until stage 9, so stage 2 also adds test-only communities that exist only in test and development builds.

What the code has today, checked on main at 35dcf57:

- **Signed objects** (`osp-proto/src/object.rs`): the payload's exact bytes are signed and stored, the ID is BLAKE3 of those bytes, at most 128 KiB. `Payload` (`types.rs`) is a tagged enum of nine types. Adding a type is fine before a public release.
- **Wire framing** (`framing.rs`): length-prefixed JSON frames. Request protocols each have their own ALPN, the name a connection gives for what it wants to speak, such as `osp/replies/0`.
- **Follower sync** (`sync.rs`): one cursor per followed author over that author's outbox. Its 1,000 / 20-minute limits are for media prefetches and for holding a post out of the feed until its video arrives. **Nothing in the code holds a record until its prerequisites arrive.** That table is new.
- **The clock:** `db::now_ms()` has 174 callers in 29 files of `osp-node`. Another eight production callers read `SystemTime::now` directly: `node.rs` (profile date), `keys.rs` (certificate date), `hops.rs` (`unix_now`), three in `machine.rs`, and `osp_proto::now_rfc3339` (the `published` date). Timers run on tokio, which can already be paused and moved forward in single-threaded tests (`hops.rs` does this).

## Decision

### 2.1 A clock tests can move

- A new module `osp_proto::clock` with `now_ms()`, `now()` and `now_rfc3339()`. `db::now_ms()`, `osp_proto::now_rfc3339()` and the eight direct callers go through it. In a release build it reads the system clock and nothing else, so production behavior doesn't change.
- With the `test-clock` feature, which `osp-node`'s `sim` feature and its tests turn on, the clock has an offset: `clock::advance(d)` moves it forward and `clock::reset()` puts it back. Moving it forward is the only change allowed, because nothing in OSP expects time to go back.
- **One clock per process** (choice 4). All the nodes in one test or one `osp-sim` run see the same time, which is what an accelerated run needs: when 30 days pass, they pass for everyone. A test that moves the clock goes in its own test file (its own process), so it doesn't move time under other tests running at the same time.
- Community code never sleeps until a deadline. It compares deadlines to `clock::now_ms()` on each pass of a periodic check, and tests can call that check directly after moving the clock. That's how expiries in later stages (vouchers after 30 days, pending records after 20 minutes) are tested in seconds.
- `osp-carrier`'s clock (circuit expiry) stays as it is. It doesn't depend on `osp-proto`, and communities don't use it.

### 2.2 Record types

**One new payload type, `Community`, with inner kinds** (choice 1):

```text
Payload::Community(CommunityRecord {
    actor,        // the author's identity, as on every payload
    published,    // RFC 3339, as on every payload
    community,    // the community ID; absent only on a founding record
    body,         // tagged by "kind"
})
```

- **The community ID** is the object ID of its founding record. A founding record has no `community` field, which is what keeps its own ID out of its bytes.
- **Each kind has exactly one scope,** fixed in code, not written in the record: discovery, content, membership, moderation or administration. A record can't claim the wrong scope, because it doesn't claim one. (Doc 42 says each record "names" its scope; this is the same thing with nothing to mislabel.)
- **Each kind says what it depends on,** from its own fields: a reply depends on its parent, a delete on what it deletes, everything except a founding record on its community's founding record. There's no separate list a record could leave things out of.
- **Each kind has its own size limit,** under the 128 KiB object limit: 16 KiB unless the kind says otherwise. A founding record gets 64 KiB, for its rules.
- **A thread ID** is `BLAKE3("osp-thread-v0" ‖ community ID ‖ post ID)`, as Doc 42 sets out.
- **A set commitment** is `BLAKE3(domain ‖ count as 4 bytes big-endian ‖ the 32-byte IDs sorted)`. A domain names what the set is (`osp-set-v0:electorate`, `osp-set-v0:roster`) so a roster's hash can never pass for an electorate's. A set with the same ID twice is an error, not quietly deduplicated, because a duplicate means the code building it is wrong.
- **An unknown kind is refused,** not stored or passed on. A node can't check what it doesn't understand, and passing on unchecked records is how a node ends up serving something it shouldn't. This is fine before a public release. Afterwards, a new kind comes with a protocol version.

Stage 2 defines only the kinds the plumbing needs. Each later stage adds its own:

| Kind | Scope | Depends on | Who may write | Who may read from a node | Relayed by |
| --- | --- | --- | --- | --- | --- |
| `delete` | the target's | the target | the target's author | as the target | as the target |
| `fixture_founding` | administration | nothing | anyone, in a build with `community-fixtures` | anyone | anyone carrying the community |
| `fixture_note` | content | the founding record | the members the fixture lists | anyone | anyone carrying the community |

"Who may read from a node" is who a node hands the record to when asked. "Relayed by" is which nodes may hand over a record written by someone else. The rights for later kinds follow this pattern (choice 2):

- **Discovery and content:** anyone may read. Public reading stays possible without showing who you are, through the private viewing endpoint (stage 6). Any node carrying the community relays.
- **Founding records and certified governance revisions** (administration): anyone may read. Anyone checking a community has to be able to follow its history back to its founding without being a member (Doc 34, decision 19).
- **Membership, moderation, and the rest of administration:** closed, refused on intake and served to nobody, until the stage that specifies each kind and who may see it.

The `fixture_*` kinds exist only when the code is compiled with `community-fixtures`. A release node can't parse them, so it can't accept, store or pass on a test community.

### 2.3 The community store

New SQLite tables in the node's database, added by the usual migration:

- **`community_records`**: every checked record: ID, community, kind, scope, author, `published`, when it arrived, the exact signed bytes, and `seq`, this node's own order of arrival. `seq` is what peers' cursors count along.
- **`community_pending`**: records that passed their own checks but are missing something they depend on. Each row keeps the bytes, what's missing, when it arrived and the peer it came from. A second table maps each missing ID to the records waiting for it, so a record's arrival wakes exactly those.
- **`community_cursors`**: per peer, community and scope, the last `seq` read from that peer and that peer's epoch (see 2.4).
- **`community_carried`**: which communities this node carries. In stage 2 only the fixture command and tests write it. Stage 4's subscriptions replace it.
- **Derived views** (in stage 2, a community's founding fields and its live, undeleted records), kept in their own tables and rebuilt from `community_records` alone.

**One checking path,** the same whether a record came from a peer, from the node's own owner or out of the pending table:

1. **Signature:** `SignedObject::verify_with_key`, with the certified key and its revocation checked, as for any object.
2. **The kind's own rules:** fields, size limit, and that the kind is known and open in this build.
3. **What it depends on:** each must already be in `community_records`. If one isn't, the record goes to `community_pending` and the node asks the peer that sent it for the missing IDs first.
4. **Eligibility against the community's state,** such as whether the author is one of the fixture's members. A delete is checked against its target's author.

**Pending limits** (choice 3): at most 1,000 records waiting on the node and 200 per community, each for at most 20 minutes. When the table is full, a new record that would wait is dropped, not an old one, so a burst of records with missing parents can't push out records that have been waiting. A dropped or expired record isn't lost. It's offered again on the next sync with that peer or another.

**Deletes win.** A delete that arrives before its target is kept as a checked record (its target is the one thing it may lack). When the target arrives later, it's stored but never shown or served as live. That's how Kim never shows Alice's post even when Alice's delete reached her first.

**Views come from checked records only, and come out the same after a restart.** The view tables are rebuilt from `community_records` on a migration that changes them, and a test rebuilds them from scratch and compares the result with the incrementally kept version.

### 2.4 Sync: `osp/community/0`

A new request protocol, served on the node's **media endpoint** (choice 5). That endpoint is relay-only, so it never shows the node's home address. It already serves media files to followers (the follower swarm), "who hosts this" and replies. A node carrying a community isn't hidden: the participation declaration in stage 4 is signed by its owner. What stays hidden is the address.

Requests, each in its own frame:

- **`ids { community, scope, after, epoch }`**: the IDs of the records this node holds in that community and scope, in `seq` order after `after`. At most 1,000 a page. The answer gives `(seq, id, kind)` for each and the node's `epoch`.
- **`get { community, ids }`**: up to 100 records by ID, as their exact signed bytes, at most 256 KiB a page, the same bound as a thread page. A record this node holds but may not serve is left out, not refused with a reason.

How Kim pulls from Bob:

1. For each community Kim carries, scopes in this order: administration, moderation, membership, content, discovery. Governance comes first because it's needed to check everything else, and moderation before content because a removal should land before the thing it removes is shown (Doc 34, decision 13). In stage 2 only administration and content have kinds.
2. Kim asks Bob for `ids` after her cursor. She compares them with what she has (the have/want comparison) and asks `get` only for the ones she lacks: deletes first, then the rest oldest first. A duplicate costs 32 bytes, not a record.
3. Each record goes through the checking path. Kim's cursor for Bob moves past a `seq` only once every record up to it is stored or pending. It's written in the same database transaction as the records.
4. At most 10 pages a sync per community and peer, then the next community gets its turn, so a busy community can't take all of the node's sync time.

**The epoch** is a random value Bob's node picks when its community tables are first made and picks again if they are ever rebuilt. If Kim sees a new epoch, she starts from `after = 0`. The have/want comparison means she downloads only what she lacks.

**Removing records picks no new epoch** (amended 2026-12-25 by [ADR 0049](0049-community-threads-and-replies.md#60f-sync-for-discussion), change 3; this section said "rebuilt or trimmed", and every removal picked one). `seq` comes from one counter for the whole node that only goes up. A record removed leaves a gap behind Kim's cursor. One Bob's node takes back gets a new, later `seq`, and so does a record it may only serve from now: a delete whose target has come, and a membership voucher its walk has found valid. So Kim's cursor is still right after a removal, and a new epoch would only have her list every community of Bob's node from the start.

**Sync for discussion** (amended 2026-12-25 by [ADR 0049](0049-community-threads-and-replies.md#changes-5-to-7-sync-for-discussion-2026-12-25), changes 5 to 7). A sixth scope, discussion, is pulled after content and before discovery. Its `ids` takes a date to list from and gives each entry's author and date as hints, and for a delete the record it deletes. `get` can send a deleted structure record's delete beside it. Two requests list the records above one in its thread (`path`) and one thread's records (`thread`). Kim's cursor also moves past a record she didn't fetch because it's outside her horizon, has no room, is a delete of a discussion record she doesn't hold, or waited out its 20 minutes for something Bob didn't bring; none of these marks the community behind. An early delete from someone who is neither founder nor member waits for its record, within the pending table's limits, in place of being refused: the third item of "Decided while building" below now reads that way. Step 3 above is otherwise as written. No kind sits in the new scope before stage 6.2. **To resolve before the discovery scope gains records:** a node built before this change ends the connection on a request for discussion, so a pull from it never reaches discovery, which comes last ([Doc 43](../43-p12-community-distribution-as-built.md#discovery-isnt-read-from-a-node-built-before-discussion-2026-12-25-to-resolve-before-the-discovery-scope-gains-records)).

**Who Kim pulls from** in stage 2: the nodes listed for the community in `community_carried`, which tests and the fixture command fill in. Stage 4's community partners replace that.

**Only pulls, no pushes.** Bob never sends Kim a record she didn't ask for. If Alice writes a record, it reaches Kim when Bob, or Alice's own node, is next asked. A pull every few minutes is enough for stage 2. Stage 4 measures the cadence.

### 2.5 Test-only communities

- **A cargo feature, `community-fixtures`,** in `osp-proto`, `osp-node` and `osp-cli`. It adds the `fixture_*` kinds and a development command: `osp community fixture --name <name> --member <identity>…` makes and stores a `fixture_founding` record signed by the node's identity and prints the community ID.
- **Release builds are compiled without it, and CI checks that:**
  - `ci.yml`: `cargo tree -p osp-cli -e normal,build -f '{p} {f}'`, the release build's dependencies with each package's features, must not mention `community-fixtures`. It builds nothing, so it adds seconds, not minutes.
  - `release.yml`: after the existing release build, `osp community fixture` must fail as an unknown command.
- A node built with the feature says so in `osp status`, so a development node is never mistaken for a real one.

## Tests

- **2.1:** `now_ms`, `now` and `now_rfc3339` agree. `advance` moves all three and nothing goes back. A release build has no `advance` (a compile check). Every former direct caller reads through the clock (a grep in CI for `SystemTime::now` outside `clock.rs` and tests).
- **2.2:** round trip of each kind. The founding record has no `community`. Each kind's scope and dependencies. Every size limit, one byte over and at the limit. Thread ID and set commitment against fixed test vectors. A set with a duplicate is refused, and two domains give different hashes. Unknown kinds are refused.
- **2.3:** every step of the checking path refuses what it should. A record waits for its dependency and is checked when it arrives. Limits: the 1,001st and the 201st in one community are dropped, and one waits no longer than 20 minutes of test clock. A delete arriving before its target. Views rebuilt from scratch equal views kept incrementally, and survive a restart.
- **2.4 on the simulated network, with real nodes:** a record from Alice reaches Kim through Bob, delivered out of order, duplicated, and across Bob's and Kim's restarts, and all three derive the same view. A new epoch on Bob. A 1,000-record community crossing page bounds. Bob doesn't serve a closed kind. Kim's cursor doesn't move past a record that's still pending.
- **2.5:** a release-profile `osp` refuses `community fixture`. A fixture community syncs between nodes built with the feature.

**Exit (from Doc 42):** a record from Alice reaches Kim through Bob, out of order, duplicated and across a restart, and all three derive the same view. A release build refuses to make a community.

Stage 2 has no measured run. Its sync is a mechanism, and stage 4 measures it with subscriptions and real hosting.

## Choices for the maintainer

All five accepted as leaned, 2026-11-30.

1. **One payload type with inner kinds, or one per kind.** Leaning: **one**, `Community`, so the community code is the only code that reads community records and the rest of OSP passes them by. One per kind would put dozens of community variants in the enum every other part of the node matches on.
2. **Read, write and relay rights per kind.** Leaning: **as in the table above**. Discovery, content and certified governance are open to read. Every other kind is closed until its stage says otherwise.
3. **Pending limits.** Leaning: **1,000 on the node, 200 per community, 20 minutes.** The numbers are borrowed from sync.rs's prefetch limits, because there's no existing pending table. Stage 4's measured run checks them.
4. **The test clock: one per process, or one per node.** Leaning: **one per process**. It covers all 174 `now_ms()` callers with a change inside one function. One per node would carry a clock through every node and database call: a much larger change, needed only if a test wants two nodes with different times. Tests that move time get a file of their own.
5. **Where `osp/community/0` is served.** Leaning: **the media endpoint**, which is relay-only and already serves the follower swarm's files and replies. The other choice is the machine endpoint (ADR 0015), which would put community work under the machine name. But carrying a community is the person's declared choice (stage 4), not something the machine does on its own.

## Decided while building

Code is built from this ADR, so details settled while writing 2.3–2.5 are recorded here.

- **A delete whose target hasn't arrived has no scope yet, and isn't served.** A delete's scope is its target's scope, and until the target comes Kim's node doesn't know it. `ids` answers by scope, so such a delete can't be listed, and Kim passes it on only once she can place it.
- **When the target comes, only its author's early deletes get a scope,** each with a new `seq`, so a peer whose cursor in that scope had already passed the delete's old `seq` still sees it. An early delete by anyone else counts for nothing. It's kept but never served and never hides the target: Mallory can't remove Alice's post by deleting it first.
- **Only the founder or a member may send a delete whose target hasn't arrived.** Without this, anyone could store any number of them under fresh keys, which cost nothing. Once the target is here, the author check alone applies, so someone who has left can still take back their own post.
- **Deletes of targets never seen are kept, with no limit in stage 2.** Filling the store this way costs Mallory a member's key. The membership rules of later stages should limit them, for example by dropping a member's deletes along with the member.
- **A delete travels the way its target did.** Bob serves a delete only once he can place it, which takes the target. A deleted record isn't served, so if Alice's delete reaches Bob before her post does, he never gets the post and never passes the delete on. That's enough: anyone holding the post got it from a node that holds it too, and that node serves the delete. It relies on nodes going on pulling from where they got a record, which stage 4's subscriptions should keep true.
- **Kim's cursor stops before a record still waiting, not just one dropped.** Otherwise one that waits out its 20 minutes would never be offered again by the same peer (2.3). In stage 2 a pulled record can't wait anyway: its only dependency, the founding record, is in administration, which comes first. So a unit test covers the rule, not the sim network.
- **The cursor is written right after its page's records, not in the same transaction.** Each record has its own transaction in the checking path. A crash between the two costs listing the page again, and the have/want comparison fetches nothing twice.
- **Pulls run every 3 minutes,** the first 3 minutes after the node starts. `osp/community/0` is also served where the media endpoint is reached through a carrier circuit (ADR 0043), like the rest of what it answers.
- **Revoking a key stops its further use. It doesn't remove community history** (maintainer, 2026-11-30). Community records can carry the authority behind later collective decisions. If Jimmy was one of three founders who approved a moderator, and two years later revokes his key because it was stolen, dropping his approval would undo the appointment and everything that rested on it. Ordinary posts keep `drop_revoked`, where the owner's node signs them again with the new key. That doesn't fit community records: Jimmy may be gone, and signing again is his word today, not evidence from the time. Whether a record stays goes by its validity:

  | Record or circumstance | What the node does |
  | --- | --- |
  | Ordinary posts | `drop_revoked`, as now |
  | Community records whose validity before the revocation is independently established | Keep |
  | Certified governance decisions | Keep the certified history |
  | New records signed with a revoked key | Refuse |
  | Older records whose validity can't be established | Quarantine until verified |
  | Records shown to be fraudulent | Invalidate |

  A signed date alone establishes nothing, since whoever stole a key can backdate (Doc 36, decision 32). Evidence comes from Doc 36's witness receipts (decision 33) and Doc 32's certified governance history (§3). A moderator appointment also needs the other founders' approvals, so one stolen key can't appoint anyone alone. Quarantine is its own table, kept until evidence settles it, not the 20-minute pending table. If records really are removed, the store is trimmed and the node picks a new epoch (2.4).

  **Stage 2 keeps what 2.3 built** and is short of the table in one way. Records a node stored before it learned of the revocation stay. Records by the revoked key that arrive afterwards are refused, legitimate history included, so a node that joins later can disagree with older ones about that history. Stage 2 communities are test-only, and there's no evidence to release a record from quarantine yet. Quarantine, invalidation and the evidence are built with the receipts.

- **The tree check prints each package with its features** (2.5). `cargo tree -e features` folds a package it has already shown into `(*)`, and its features with it, so it didn't show `community-fixtures` even when it was on.
- **`osp community carry <community> --from <media endpoint>` comes with the fixture command,** behind the same feature, so a second node can carry a test community and pull it. It fills `community_carried` as tests do, until stage 4's subscriptions. Both commands come only from the node's own `osp`, not a paired phone.
- **The `community` reply isn't behind the feature.** In a test build of the whole workspace, Cargo turns the feature on in `osp-proto` and `osp-node` but not in `osp-cli`, and `osp` must still read every reply. Only a node built with the feature sends it.

## Consequences

- Every later stage adds its kinds to one enum, with a row in the rights table, and gets checking, waiting, storing and sync for free.
- Nothing in ordinary OSP changes: follower sync, posts, replies and their IDs are untouched. The clock change is invisible outside tests.
- A release build can't make, accept or pass on a test community.
- The pending table is a new place an attacker could try to fill. The limits are per node and per community, and new records are the ones dropped, so filling it costs Mallory a steady stream of fresh signed records and keeps out only other records with missing dependencies, for at most 20 minutes.
