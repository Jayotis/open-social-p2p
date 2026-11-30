# P12 trial 1b: Malachite

**Status:** run on 2026-11-30 ([Doc 42](../42-p12-build-plan.md), stage 1). The trial code is on a branch that is never merged. Only this report is. **It met all three Go conditions:**
- It builds with no networking stack of its own.
- A different roster at each height works.
- The decision, crash-and-restart and 60/40-split runs all behaved as Doc 42 asks.

Two things the core leaves to OSP surfaced during the trial:
- **Catching up on revisions decided while a node was down.** Without it, a crash at the wrong moment stalled one run for good.
- **Checking each proposal.** One payload mode skips the check entirely.

Both are listed below, with how the trial handled them. **The maintainer gave the go the same day** ([below](#decision-2026-11-30)).

## What was tested

[Malachite](https://github.com/circlefin/malachite) implements Tendermint, the agreement method Doc 33 prefers. Its consensus core is a set of plain Rust crates. The host feeds it *inputs*: votes, proposals, timeouts. The core answers with *effects*: "sign this vote", "verify this signature", "set this timer", "append to the log", "decided". The host carries out each effect. So OSP owns the network, the keys, the clock and the disk, and Malachite owns the voting rules.

- **Crates:** `arc-malachitebft-core-consensus` and `arc-malachitebft-core-types` 0.8.2, which bring in the driver, state machine and vote keeper. The repository is [circlefin/malachite](https://github.com/circlefin/malachite), tag `v0.8.2`, revision `a453b321` (2026-10-19), Apache-2.0. The `default` features are off because they pull in a Prometheus metrics crate; only `std` is on.
- **OSP's side** (a 307-line context plus about 320 lines of host code, kept only in the scratch repository, commit `7b98ad5`):
  - The height is a community revision number.
  - The value is a proposal's 32-byte object ID (BLAKE3 of the proposed revision record).
  - An address is an Ed25519 public key, with one weight per identity.
  - Votes and proposals carry real Ed25519 signatures over domain-separated bytes. The host checks commit, polka and round certificates itself.
  - It runs on `ed25519-dalek` and `blake3`, which OSP already uses.
- **The simulator:** every validator runs in one process, on a virtual clock that drives all timers, with 5–50 ms of random delay per message. It can crash a node, restart it from its write-ahead log, and split the network.
- **Observers check four things:**
  - **Agreement:** no two nodes decide different values for the same revision.
  - **No equivocation:** no node signs two different votes of the same type in the same round, before or after a restart.
  - **No invalid value is decided.**
  - **Every node reaches the last revision.**
- **Each scenario** ran with 5 seeds. Every run finished with every node deciding every revision. Disagreements, equivocations and invalid decisions were 0 in all 30 runs.

## Results

| Scenario | What happens | Result |
|---|---|---|
| **decide-4** | 4 validators from a pool of 6, a different roster at each of 6 revisions; the round-0 proposer at revision 3 proposes a value the others find invalid | All 6 nodes, including the 2 off the roster, decide every revision, each in 0.06–0.10 s. Revision 3 refuses the invalid value and decides in round 1 (+1.2 s). |
| **decide-20** | 20 validators from a pool of 24, a different roster at each of 6 revisions, an invalid proposal at revision 2 | All 24 nodes decide every revision; 1.7 s of virtual time for all six. |
| **crash-4** | 2 of 4 crash right after prevoting at revision 2, and restart 20 s later from their logs | No decision while they're down, since the 2 left can't make two-thirds. After restart, the next decision comes in 0.05 s. In 2 of 5 seeds the other 2 had already decided revision 2 with the crashed nodes' precommits. Those runs needed catch-up (below), then went on. |
| **crash-20** | 7 of 20 (more than a third) crash after prevoting at revision 2, and restart 20 s later | No decision while they're down. All 20 decide 0.05 s after the restart. |
| **split-20** | A 60/40 split (12/8) for 60 s from the start of revision 2 | **Neither side decides** for the whole 60 s. The first decision comes 2.2 s after the split heals, in round 1. |
| **split-4** | A 2/2 split for 60 s | Neither side decides. Decided 0.04–2.2 s after healing. |

**Cost.** With every validator in one process, the desktop took 0.3 s of CPU for decide-20: 24 nodes times 6 revisions. The Pixel 3 XL (an arm64 stand-in until the SBC arrives) took 1.4 s. That's about **2 ms per node per revision on x86_64 and 10 ms on the phone**, mostly signature checks: about 57 per node per revision with 20 validators. A 20-validator revision sent about 1,200 messages in all, about 50 per node.

## What OSP must supply

1. **Use `ProposalAndParts`, not `ProposalOnly`.** In `ProposalOnly` mode the core marks every received value valid. There's a `TODO` at the spot where the host should be asked (`handle/proposal.rs`). In `ProposalAndParts` mode the host fetches and checks the proposed revision record, then reports `Valid` or `Invalid`. The trial used this mode, and the invalid proposals were never decided.
2. **Catch-up for decided revisions.** The core doesn't fetch revisions decided while a node was away; Malachite's separate sync crate does, over its own network layer. In crash-4 with seed 4, nodes 2 and 3 decided revision 2 with the precommits nodes 0 and 1 sent just before crashing. Nodes 0 and 1 came back still at revision 2, and revision 3 needed 3 of 4 votes. Without catch-up, that stalled until the 600 s limit.

   The trial added catch-up: every 2 s, a node behind a connected peer receives that peer's commit certificate and value as `SyncValueResponse`. The core verifies the certificate through the host and decides. In OSP this is the certified revision record arriving through ordinary community sync ([Doc 42](../42-p12-build-plan.md), stage 2.4), so no new protocol is needed.
3. **A durable write-ahead log.** The core asks for each entry through an effect. OSP must write it to disk before answering, and replay it on restart, exactly as the trial did in memory. The entries can be encoded with Malachite's optional `borsh` feature, or with OSP's own codec. Doc 33 asks for durable voting state; this is where it lives.
4. **No target time.** `StartHeight` takes an optional target time for finishing a height. That is the only place the core reads the real clock (`Instant::now`). Without one, every timer comes from the host, so the test clock drives everything.
5. **Certificate checks.** The core hands commit, polka and round certificates to the host to verify. That's about 40 lines in the trial: rebuild each vote's bytes, check the signature against that revision's roster, add up the weight.

## Dependencies, licenses, advisories

- **Crates:** 122 in the lock file, 105 in the normal build, counting the harness's own `ed25519-dalek` and `blake3`.
- **No networking stack.** `multiaddr` brings in `libp2p-identity` for its types only, and `tokio` comes in with no features, so there's no runtime. The engine, network and sync crates aren't used.
- **Licenses:** Malachite is Apache-2.0. Everything else is MIT, Apache-2.0, BSD, Zlib, CC0, Unlicense or Unicode-3.0, all compatible with AGPL-3.0.
- **Advisories:** none. `cargo audit` reports only a yanked `sha2` 0.11.2, which comes from `ed25519-dalek` 3.0.0, the version OSP already uses, not from Malachite.
- **Minimum Rust version:** 1.88 for Malachite and the highest in its tree, below the workspace's 1.91.
- **Build:** about 11 s for a release build from clean on the desktop. The trial binary is 1.6 MB.

**Smaller notes:**
- The threshold check uses `expect` on multiplication overflow. With one weight per identity it can't overflow.
- `tokio` is declared but unused in the core's source.

## Against the Go conditions

| Condition | Result |
|---|---|
| Builds with no networking stack of its own | **met** (core crates only; `default` features off) |
| Per-height rosters work | **met** (a different roster at every revision; nodes off the roster still follow) |
| Decision, crash and restart, 60/40 split behave as described | **met**, with OSP supplying catch-up through community sync (item 2) |

## Options for the maintainer

1. **Go (leaning).** Use the Malachite core in stage 7, with the five items above as part of that stage's spec. The core is about 120 crates of permissive code with no network or runtime of its own. OSP keeps its own transport, keys, clock and storage.
2. **No-go: OSP's own implementation of the published Tendermint algorithm,** with tests modeled on its proofs. Doc 42 already notes this is a larger job, and the trial found no reason for it.

## Decision, 2026-11-30

**Go.** Stage 7 uses the Malachite core crates, pinned to 0.8.2, and its spec takes the five items under [What OSP must supply](#what-osp-must-supply).
